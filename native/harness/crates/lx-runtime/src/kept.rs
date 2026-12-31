//! Songs of the platforms that were played stay on this device when the user wants that, so that they start at once the
//! next time. Those not heard for the longest time go first. Songs that are files already are never copied.
use crate::{library::Song, transfer::Place, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

#[derive(Default)]
struct Room {
    dir: PathBuf,
    /// In bytes, 0 for none.
    limit: u64,
}
static ROOM: Mutex<Option<Room>> = Mutex::new(None);
/// Bytes and songs, as last counted.
static USED: Mutex<(u64, usize)> = Mutex::new((0, 0));

fn room() -> Option<(PathBuf, u64)> {
    ROOM.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|r| (r.dir.clone(), r.limit))
}
/// Where the songs are and how many bytes they may take, 0 for none: then nothing is used or added.
pub fn set(dir: &Path, limit: u64) {
    let mut now = ROOM.lock().unwrap_or_else(|e| e.into_inner());
    if now.as_ref().is_some_and(|r| r.dir == dir && r.limit == limit) {
        return;
    }
    let less = now.as_ref().is_none_or(|r| r.dir != dir || limit < r.limit);
    *now = Some(Room { dir: dir.into(), limit });
    drop(now);
    if less {
        let dir = dir.to_owned();
        std::thread::spawn(move || {
            // What was being copied when the program ended.
            for part in ours(&dir).filter(|p| p.extension().is_some_and(|e| e == "part")) {
                let new = fs::metadata(&part).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d.as_secs() < 600));
                if !new {
                    let _ = fs::remove_file(part);
                }
            }
            let mut used = USED.lock().unwrap_or_else(|e| e.into_inner());
            // As much as is allowed by now. A plugin that is off leaves all of it.
            let limit = room().filter(|r| r.0 == dir).map_or(limit, |r| r.1);
            *used = trim(&dir, if limit == 0 { u64::MAX } else { limit });
        });
    }
}
/// How many bytes and songs are kept.
pub fn used() -> (u64, usize) {
    *USED.lock().unwrap_or_else(|e| e.into_inner())
}
/// Keeps nothing any more and takes all of them away, also one that is being copied right now.
pub fn stop() {
    if let Some(room) = ROOM.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        room.limit = 0;
    }
    clear();
}
/// Takes all of them away. One that plays goes on.
pub fn clear() {
    let mut used = USED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((dir, _)) = room() {
        for file in ours(&dir) {
            let _ = fs::remove_file(file);
        }
        *used = trim(&dir, u64::MAX);
    }
}
/// Nothing but what was put there by this file.
fn ours(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let end = p.extension().and_then(|s| s.to_str()).unwrap_or_default();
        stem.len() == 40 && stem.bytes().all(|b| b.is_ascii_hexdigit()) && ["audio", "json", "part"].contains(&end)
    })
}
/// Whoever calls holds `USED`: two at a time would count wrong. Tells what is left.
fn trim(dir: &Path, limit: u64) -> (u64, usize) {
    let mut all: Vec<(SystemTime, u64, PathBuf)> = ours(dir)
        .filter(|p| p.extension().is_some_and(|e| e == "audio"))
        .filter_map(|p| fs::metadata(&p).ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), p)))
        .collect();
    all.sort();
    let mut total: u64 = all.iter().map(|f| f.1).sum();
    let mut left = all.len();
    for (_, size, path) in &all {
        if total <= limit {
            break;
        }
        if fs::remove_file(path).is_ok() {
            let _ = fs::remove_file(path.with_extension("json"));
            total -= size;
            left -= 1;
        }
    }
    (total, left)
}
/// Songs of a platform only. Links and the folders of the user may change or are near anyway.
fn name(song: &Song, wanted: &str) -> Option<String> {
    let info = song.info().ok().filter(|_| !song.is_local())?;
    let source = info["source"].as_str().filter(|s| !["", "local", "https", "git"].contains(s))?;
    if info["meta"]["webdav"] == true {
        return None;
    }
    let sum = Sha256::digest(format!("{source}\n{}\n{wanted}", song.key()));
    Some(sum.iter().take(20).map(|b| format!("{b:02x}")).collect())
}
/// What was written down about a song that is here completely.
fn note(path: &Path, size: u64) -> Option<Value> {
    let note: Value = serde_json::from_slice(&fs::read(path.with_extension("json")).ok()?).ok()?;
    (note["size"].as_u64() == Some(size)).then_some(note)
}
/// The song in the quality that is wanted now, if it is here.
pub(crate) fn find(song: &Song, wanted: &str) -> Option<(PathBuf, u64, Place)> {
    let (dir, _) = room().filter(|r| r.1 > 0)?;
    let path = dir.join(name(song, wanted)?).with_extension("audio");
    let size = fs::metadata(&path).ok()?.len();
    let note = note(&path, size)?;
    crate::transfer::kind(&path)?;
    // Heard just now, so it goes last.
    let _ = OpenOptions::new().write(true).open(&path).and_then(|f| f.set_modified(SystemTime::now()));
    Some((path, size, Place { quality: note["quality"].as_str().unwrap_or_default().into(), ..Default::default() }))
}
/// Copies a song that has arrived completely.
pub(crate) fn keep(song: &Song, wanted: &str, from: &Path, place: &Place) -> Result<bool> {
    let Some((dir, limit)) = room().filter(|r| r.1 > 0) else { return Ok(false) };
    let Some(name) = name(song, wanted) else { return Ok(false) };
    let size = fs::metadata(from)?.len();
    // Something else than what was asked for would stand in the way of the right one later.
    if size == 0 || size > limit || place.other.is_some() || !place.quality.is_empty() && place.quality != wanted || !whole(song, from) || place.quality.is_empty() && less(song, from, wanted) {
        return Ok(false);
    }
    fs::create_dir_all(&dir)?;
    let path = dir.join(name).with_extension("audio");
    if fs::metadata(&path).is_ok_and(|m| m.len() == size) && note(&path, size).is_some() {
        return Ok(true);
    }
    let part = path.with_extension("part");
    let copied = fs::copy(from, &part).and_then(|n| if n == size { Ok(()) } else { Err(std::io::ErrorKind::UnexpectedEof.into()) });
    // The user may have changed their mind meanwhile.
    let mut used = USED.lock().unwrap_or_else(|e| e.into_inner());
    let limit = room().filter(|r| r.0 == dir).map_or(0, |r| r.1);
    let done = copied.and_then(|_| {
        if size > limit {
            fs::remove_file(&part)?;
            return Ok(false);
        }
        // First what is known of it: without that nobody would find it.
        fs::write(path.with_extension("json"), json!({ "size": size, "quality": place.quality }).to_string())?;
        fs::rename(&part, &path)?;
        // The age of the copy, not of the first one.
        let _ = File::options().write(true).open(&path).and_then(|f| f.set_modified(SystemTime::now()));
        Ok(true)
    });
    match done {
        Ok(true) => *used = trim(&dir, limit),
        Ok(false) => {}
        Err(_) => _ = fs::remove_file(&part),
    }
    Ok(done?)
}
/// Whether nobody knows the quality, or the file itself shows that it is less than what was asked for.
fn less(song: &Song, path: &Path, wanted: &str) -> bool {
    let spec = File::open(path).ok().and_then(|f| f.metadata().ok().map(|m| (f, m.len()))).and_then(|(f, size)| crate::quality::of_file(f, size));
    spec.is_none_or(|spec| !spec.known() || spec.against(wanted, crate::catalog::seconds(&song.length)).1)
}
/// Whether it is the song and not a page about an error or a part to try.
fn whole(song: &Song, path: &Path) -> bool {
    if crate::transfer::kind(path).is_none() {
        return false;
    }
    let wanted = song.length.split(':').fold(0, |sum, part| sum * 60 + part.trim().parse::<u64>().unwrap_or(0));
    let file = File::open(path).ok().map(std::io::BufReader::new).and_then(|f| lofty::probe::Probe::new(f).guess_file_type().ok()?.read().ok());
    let got = file.map_or(0, |f| lofty::file::AudioFile::properties(&f).duration().as_secs());
    got > 0 && got * 10 >= wanted * 9
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn songs_stay_until_there_are_too_many() {
        let root = std::env::temp_dir().join(format!("lx-kept-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let dir = root.join("songs");
        let wave = root.join("a.wav");
        // One second.
        let bytes = crate::transfer::tests::wave();
        fs::write(&wave, &bytes).unwrap();
        let song = |id: u32, length: &str, source: &str| Song::from_info(json!({ "id": format!("{source}_{id}"), "name": "歌", "singer": "", "interval": length, "source": source, "meta": {} })).unwrap();
        let place = |quality: &str| Place { url: "https://a.example/a".into(), quality: quality.into(), ..Default::default() };
        let size = bytes.len() as u64;
        let one = song(1, "00:01", "wy");
        assert!(!keep(&one, "320k", &wave, &place("320k")).unwrap(), "nobody asked for it");
        set(&dir, size * 2 + 10);
        assert!(find(&one, "320k").is_none());
        assert!(keep(&one, "320k", &wave, &place("320k")).unwrap());
        let (path, n, was) = find(&one, "320k").unwrap();
        assert_eq!((fs::read(path).unwrap() == bytes, n, was.quality.as_str(), used()), (true, size, "320k", (size, 1)));
        assert!(find(&one, "flac").is_none(), "another quality is another file");
        // Not the right one: a lower quality, a part to try, another song in its place, a link, a page.
        assert!(!keep(&one, "flac", &wave, &place("128k")).unwrap());
        assert!(!keep(&song(2, "04:00", "wy"), "320k", &wave, &place("320k")).unwrap());
        assert!(!keep(&song(2, "00:01", "wy"), "320k", &wave, &Place { other: Some(one.clone()), ..place("") }).unwrap());
        assert!(!keep(&song(2, "00:01", "https"), "320k", &wave, &place("")).unwrap());
        fs::write(root.join("page"), "<html>404 not found").unwrap();
        assert!(!keep(&song(2, "", "wy"), "320k", &root.join("page"), &place("")).unwrap());
        // The one not heard for longest goes.
        let old = |s: &Song, ago: u64| File::options().write(true).open(find(s, "320k").unwrap().0).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(ago)).unwrap();
        let (two, three) = (song(2, "00:01", "tx"), song(3, "00:01", "kg"));
        assert!(keep(&two, "320k", &wave, &place("")).unwrap());
        old(&one, 50);
        old(&two, 100);
        assert!(find(&one, "320k").is_some());
        assert!(keep(&three, "320k", &wave, &place("")).unwrap());
        assert!(find(&two, "320k").is_none() && find(&one, "320k").is_some() && find(&three, "320k").is_some());
        // One that was cut short is not used.
        let path = find(&three, "320k").unwrap().0;
        File::options().write(true).open(path).unwrap().set_len(100).unwrap();
        assert!(find(&three, "320k").is_none());
        // Nobody said how good it is, so the file has to show it.
        let four = song(4, "00:01", "wy");
        assert!(!keep(&four, "master", &wave, &place("")).unwrap(), "16 bits are not that");
        // Known by nothing any more, it is written again.
        let path = find(&one, "320k").unwrap().0;
        fs::remove_file(path.with_extension("json")).unwrap();
        assert!(find(&one, "320k").is_none() && keep(&one, "320k", &wave, &place("320k")).unwrap() && find(&one, "320k").is_some());
        // Files of others stay.
        fs::write(dir.join("mine.audio"), "x").unwrap();
        clear();
        assert_eq!((used(), find(&one, "320k").is_none(), fs::read_dir(&dir).unwrap().count()), ((0, 0), true, 1));
        assert!(keep(&one, "320k", &wave, &place("320k")).unwrap());
        stop();
        assert_eq!((used(), fs::read_dir(&dir).unwrap().count()), ((0, 0), 1));
        assert!(!keep(&one, "320k", &wave, &place("320k")).unwrap());
        fs::remove_dir_all(root).unwrap();
    }
}
