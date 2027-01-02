//! File systems, especially disconnected network volumes, must never be
//! walked while a caller holds the player lock. Only one search runs at a time.
use super::*;
use lx_runtime::{library::RelocationPaths, missing};
use std::collections::HashMap;

type Moves = Vec<(String, Song)>;

pub(super) struct Found {
    who: String,
    previously_used: String,
    result: Result<(String, Moves), String>,
}

fn path(song: &Song) -> &Path {
    match &song.source {
        SongSource::File(path) => path,
        _ => unreachable!("filtered local songs"),
    }
}

fn filename(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if cfg!(windows) { name.to_lowercase() } else { name.into_owned() }
}

fn same_folder(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    if !cfg!(windows) || a == b {
        return a == b;
    }
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn rank(old: &Song, candidate: &Song) -> (usize, usize) {
    let folders = path(old).iter().rev().skip(1).zip(path(candidate).iter().rev().skip(1))
        .take_while(|(a, b)| same_folder(a, b))
        .count();
    let tags = [(&old.artist, &candidate.artist), (&old.album, &candidate.album),
        (&old.length, &candidate.length), (&old.name, &candidate.name)];
    (folders, tags.iter().filter(|(a, b)| !a.is_empty() && a == b).count())
}

/// On both sides of a filename collision the best match must be unique.
/// In particular one file in a flat directory cannot repair two lost songs.
fn in_folder(lost: &[Song], files: Vec<PathBuf>) -> Result<Moves, String> {
    let mut sources: HashMap<String, Vec<&Song>> = HashMap::new();
    for song in lost {
        sources.entry(filename(path(song))).or_default().push(song);
    }
    let mut targets: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for file in files {
        let name = filename(&file);
        if sources.contains_key(&name) {
            targets.entry(name).or_default().push(file);
        }
    }
    let mut moves = Vec::new();
    let moved = |song: &Song, file: PathBuf| (song.key(), Song { source: SongSource::File(file), ..song.clone() });
    for (name, candidates) in targets {
        let songs = &sources[&name];
        if let ([song], [file]) = (&songs[..], &candidates[..]) {
            moves.push(moved(song, file.clone()));
            continue;
        }
        let ambiguous = || format!("有多个同名文件「{name}」，请直接选择要使用的文件");
        let candidates: Vec<_> = candidates.into_iter().map(lx_runtime::media::tags).collect();
        let mut owners = HashSet::new();
        for song in songs {
            let (at, candidate) = candidates.iter().enumerate().max_by_key(|(_, c)| rank(song, c)).unwrap();
            let best = rank(song, candidate);
            if candidates.iter().enumerate().any(|(i,c)| i != at && rank(song, c) == best) ||
                songs.iter().any(|other| !std::ptr::eq(*song, *other) && rank(other, candidate) >= best) ||
                !owners.insert(at) {
                return Err(ambiguous());
            }
            moves.push(moved(song, path(candidate).to_owned()));
        }
    }
    Ok(moves)
}

fn search(db_path: &Path, id: &str, target: &Path) -> Result<(String, Moves), String> {
    let db = Store::open(db_path).map_err(|e| e.to_string())?;
    let mut songs = db.of_this_computer().map_err(|e| e.to_string())?;
    songs.retain(|song| matches!(song.source, SongSource::File(_)));
    let selected = songs.iter().find(|song| song.key() == id).ok_or("歌曲已不在本地音乐中，请重新选择")?;
    let old = path(selected);
    let mut paths = RelocationPaths::default();
    if paths.is_file(old) {
        missing::note(old, false);
        return Ok(("文件还在原来的位置".into(), vec![]));
    }
    let mut all = vec![];
    collect_audio_files(target, &mut all);
    let directory = target.is_dir();
    let moves = if directory {
        songs.retain(|song| !paths.is_file(path(song)));
        let moves = in_folder(&songs, all)?;
        if !moves.iter().any(|(from, _)| from == id) {
            return Err("这个文件夹里没有同名的文件".into());
        }
        moves
    } else {
        let new = all.pop().ok_or("找不到这个音频文件")?;
        let lost: Vec<_> = songs.iter().map(path).filter(|p| *p != old && !paths.is_file(p)).map(Path::to_owned).collect();
        let mut others: HashMap<_, _> = missing::moved_along(old, &new, &lost).into_iter().collect();
        others.insert(old.to_owned(), new);
        // Keep both source IDs for the batch check if distinct saved strings
        // (e.g. with and without "./") compare equal as Rust paths.
        songs.iter().filter_map(|song| Some((song.key(), Song {
            source: SongSource::File(others.get(path(song))?.clone()), ..song.clone()
        }))).collect()
    };
    db.moved_files_with_paths(&moves, paths).map_err(|e| e.to_string())?;
    for (from, to) in &moves {
        if let Some(old) = from.strip_prefix("path:") {
            missing::note(Path::new(old), false);
        }
        missing::note(path(to), false);
    }
    let message = if moves.len() == 1 { "已重新定位".into() } else { format!("已重新定位，另外找到了 {} 首", moves.len() - 1) };
    Ok((message, moves))
}

impl OfficialRuntime {
    pub(super) fn relocate(&mut self, id: &str, target: &Path) -> Result<Option<String>, String> {
        if self.relocating {
            return Err("正在查找文件，请稍后再试".into());
        }
        if !id.starts_with("path:") || !target.is_absolute() {
            return Err("请选择本地歌曲和新的文件位置".into());
        }
        let db = self.store_path.clone().ok_or("原生曲库未就绪")?;
        let (id, target) = (id.to_owned(), target.to_owned());
        let (who, previously_used) = (self.screens.now.clone(), self.screens.used.clone());
        let tx = self.bg_tx.clone();
        let (reply, receipt) = mpsc::channel();
        std::thread::Builder::new().name("find moved songs".into()).spawn(move || {
            let result = search(&db, &id, &target);
            let answer = result.as_ref().map(|(msg, _)| msg.clone()).map_err(Clone::clone);
            let _ = tx.send(BgResult::Relocated(relocate::Found { who, previously_used, result }));
            let _ = reply.send(answer);
            lx_runtime::pulse::wake();
        }).map_err(|_| "无法开始查找文件")?;
        self.relocating = true;
        self.relocation = Some(receipt);
        Ok(Some("正在查找文件…".into()))
    }

    pub(super) fn relocated(&mut self, found: Found) {
        self.relocating = false;
        match found.result {
            Err(error) => self.status_message = Some(error),
            Ok((message, changes)) => {
                if self.screens.used == found.previously_used && self.known_screens().contains(&found.who) {
                    self.screens.used = found.who;
                }
                if let Some(now) = self.current_song.as_mut() {
                    if let Some((_, song)) = changes.iter().find(|p| p.0 == now.key()) {
                        *now = song.clone();
                        self.cards.plays();
                    }
                }
                if !changes.is_empty() {
                    self.cards.relocated(&changes);
                    self.relocate_playing_queue(&changes);
                }
                self.refresh_favorites_cache();
                self.status_message = Some(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn album_names_follow_windows_case_when_matching_lost_files() {
        let old = ["FIRST/01.wav", "SECOND/01.wav"].map(|name| Song::from_file(Path::new("old").join(name)));
        let found = in_folder(&old, vec!["new/second/01.wav".into(), "new/first/01.wav".into()]).unwrap();
        assert_eq!(path(&found[0].1), Path::new("new/first/01.wav"));
        assert_eq!(path(&found[1].1), Path::new("new/second/01.wav"));
    }

    #[test]
    fn two_albums_do_not_collapse_into_a_single_file() {
        let old = ["first/01.wav", "second/01.wav"].map(|name| Song::from_file(Path::new("old").join(name)));
        assert!(in_folder(&old, vec!["new/01.wav".into()]).unwrap_err().contains("同名"));
        let mut found = in_folder(&old, vec!["new/second/01.wav".into(), "new/first/01.wav".into()]).unwrap();
        found.sort_by_key(|(key, _)| key.clone());
        assert_eq!(path(&found[0].1), Path::new("new/first/01.wav"));
        assert_eq!(path(&found[1].1), Path::new("new/second/01.wav"));
    }
}
