//! The download list: several songs at once, kept across restarts, with cover, lyrics and tags
//! written into the file and an optional conversion at the end.
mod files;
mod lrc;
pub use files::example;
pub use lrc::Kinds;

use crate::{
    convert::{self, Format},
    dav::Access,
    library::{Song, Source},
    lx_source, media,
    store::{self, Store},
    transfer, Result,
};
use lofty::{config::WriteOptions, picture::*, prelude::*, tag::Tag};
use rusqlite::{params, OptionalExtension};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Settings {
    /// `None`: the usual folder.
    pub folder: Option<PathBuf>,
    /// One folder for each list.
    pub by_list: bool,
    /// Made of 歌名 and 歌手.
    pub name: String,
    /// Songs at the same time.
    pub parallel: usize,
    pub skip_existing: bool,
    /// Ask the other platforms when the song's own has nothing.
    pub other_source: bool,
    pub picture: bool,
    /// Lyrics in the tag, and lyrics in a file.
    pub tag_lyrics: Kinds,
    pub file_lyrics: Kinds,
    pub gbk: bool,
    pub convert: Option<Format>,
    pub delete_source: bool,
    /// The open WebDAV folder.
    pub dav: Option<Arc<Access>>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            folder: None,
            by_list: false,
            name: "歌名 - 歌手".into(),
            parallel: 3,
            skip_existing: true,
            other_source: false,
            picture: true,
            tag_lyrics: Kinds { on: false, words: true, ..Default::default() },
            file_lyrics: Kinds { on: false, words: true, ..Default::default() },
            gbk: false,
            convert: None,
            delete_source: false,
            dav: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Task {
    pub id: i64,
    pub song: Song,
    /// `queued`, `running`, `paused`, `failed` or `done`.
    pub state: String,
    pub done: u64,
    pub total: Option<u64>,
    /// Bytes a second.
    pub speed: u64,
    /// What went wrong, or what is happening beside the transfer.
    pub note: String,
    /// What was asked for, and after the start what came.
    pub quality: String,
    pub file: Option<PathBuf>,
}
impl Task {
    pub fn percent(&self) -> u8 {
        match self.total {
            _ if self.state == "done" => 100,
            Some(total) if total > 0 => (self.done * 100 / total).min(100) as u8,
            _ => 0,
        }
    }
}

#[derive(Default)]
struct Active {
    stop: AtomicBool,
    progress: Mutex<Progress>,
    /// Folder and name of the file it is going to write, in small letters.
    name: Mutex<Option<String>>,
}
#[derive(Clone, Default)]
struct Progress {
    done: u64,
    total: Option<u64>,
    speed: u64,
    note: &'static str,
    told: Option<(Instant, u64)>,
}
impl Active {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    fn look(&self) -> Progress {
        self.progress.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn at(&self, done: u64, total: Option<u64>) {
        let mut p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        (p.done, p.total) = (done, total);
        let now = Instant::now();
        match p.told {
            Some((when, before)) if total != Some(done) => {
                let passed = now.duration_since(when).as_secs_f64();
                if passed < 0.5 {
                    return;
                }
                let fresh = (done.saturating_sub(before) as f64 / passed) as u64;
                p.speed = if p.speed == 0 { fresh } else { (p.speed * 2 + fresh) / 3 };
            }
            _ => {}
        }
        p.told = Some((now, done));
        drop(p);
        moved();
    }
    fn say(&self, note: &'static str) {
        self.progress.lock().unwrap_or_else(|e| e.into_inner()).note = note;
        moved();
    }
}

static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);
static ACTIVE: Mutex<Option<HashMap<i64, Arc<Active>>>> = Mutex::new(None);
/// Grows with every change that can be seen, and only when a task changes its state.
static REVISION: AtomicU64 = AtomicU64::new(1);
static SHAPE: AtomicU64 = AtomicU64::new(1);

fn active() -> MutexGuard<'static, Option<HashMap<i64, Arc<Active>>>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}
fn moved() {
    REVISION.fetch_add(1, Ordering::AcqRel);
    crate::pulse::wake();
}
fn changed() {
    SHAPE.fetch_add(1, Ordering::AcqRel);
    moved();
}
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}
pub fn settings() -> Settings {
    SETTINGS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}
/// Takes effect with the next song; more at once start right away.
pub fn configure(new: Settings) {
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(new);
    REVISION.fetch_add(1, Ordering::AcqRel);
    // Nothing runs yet before `recover`.
    if active().is_some() {
        pump();
    }
}
/// `音乐\LX Music`, or in the data folder when that was chosen by hand.
pub fn usual_folder() -> Result<PathBuf> {
    if std::env::var_os("LX_NATIVE_DATA_DIR").is_none() {
        if let Some(music) = music_folder() {
            return Ok(music.join("LX Music"));
        }
    }
    old_folder()
}
/// Where downloads were before the folder could be chosen. Their rows hold bare names.
fn old_folder() -> Result<PathBuf> {
    Ok(store::path()?.with_file_name("Downloads"))
}
#[cfg(windows)]
fn music_folder() -> Option<PathBuf> {
    use windows_sys::Win32::{Foundation::MAX_PATH, UI::Shell::{SHGetFolderPathW, CSIDL_MYMUSIC}};
    let mut path = [0u16; MAX_PATH as usize];
    let got = unsafe { SHGetFolderPathW(std::ptr::null_mut(), CSIDL_MYMUSIC as i32, std::ptr::null_mut(), 0, path.as_mut_ptr()) };
    let text = String::from_utf16_lossy(&path[..path.iter().position(|c| *c == 0)?]);
    (got == 0 && !text.is_empty()).then(|| text.into())
}
/// The folder the desktop names, which may be translated, else `~/Music`.
#[cfg(not(windows))]
fn music_folder() -> Option<PathBuf> {
    // Phones let a program write only into some of their folders.
    if let Some(told) = std::env::var_os("LX_MUSIC_DIR").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Some(told);
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let named = || {
        let text = std::fs::read_to_string(store::system_data()?.join("user-dirs.dirs")).ok()?;
        let place = text.lines().find_map(|l| l.trim().strip_prefix("XDG_MUSIC_DIR="))?.trim_matches('"');
        let place = place.strip_prefix("$HOME/").map_or_else(|| PathBuf::from(place), |rest| home.join(rest));
        place.is_absolute().then_some(place)
    };
    Some(named().unwrap_or_else(|| home.join("Music")))
}
pub fn folder() -> Result<PathBuf> {
    settings().folder.map_or_else(usual_folder, Ok)
}

fn open() -> Result<Store> {
    Store::open(&store::path()?)
}
fn located(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(name);
    match name {
        "" => None,
        _ if path.is_absolute() => Some(path),
        _ if name.contains(['/', '\\', ':']) || name == ".." => None,
        _ => Some(old_folder().ok()?.join(name)),
    }
}
/// The file of a song that was downloaded.
pub(crate) fn saved(song: &Song) -> Option<PathBuf> {
    let db = rusqlite::Connection::open_with_flags(store::location().ok()?, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let mut stmt = db.prepare("SELECT filename FROM transfers WHERE track=?1 AND state='done' ORDER BY id DESC").ok()?;
    let names = stmt.query_map([song.key()], |r| r.get::<_, Option<String>>(0)).ok()?;
    let found = names.filter_map(|n| located(&n.ok()??)).find(|p| p.is_file());
    found
}

/// Tasks as they are in the database, without the progress of the running ones.
static KNOWN: Mutex<(u64, Vec<Task>)> = Mutex::new((0, Vec::new()));
fn read() -> Result<Vec<Task>> {
    let db = open()?;
    let mut stmt = db.0.prepare("SELECT id,song,state,done,total,note,filename,quality FROM transfers ORDER BY id DESC")?;
    let mut rows = stmt.query([])?;
    let mut all = Vec::new();
    while let Some(r) = rows.next()? {
        let Ok(song) = serde_json::from_str::<Song>(&r.get::<_, String>(1)?) else { continue };
        let mut t = Task {
            id: r.get(0)?,
            song,
            state: r.get(2)?,
            done: r.get(3)?,
            total: r.get(4)?,
            speed: 0,
            note: r.get(5)?,
            quality: r.get(7)?,
            file: r.get::<_, Option<String>>(6)?.and_then(|n| located(&n)),
        };
        if t.state == "done" {
            match t.file.clone().filter(|p| p.is_file()) {
                Some(path) => t.song.source = Source::File(path),
                None => (t.state, t.note, t.file) = ("failed".into(), "文件已被移动或删除".into(), None),
            }
        }
        all.push(t);
    }
    Ok(all)
}
/// Newest first.
pub fn list() -> Result<Vec<Task>> {
    let shape = SHAPE.load(Ordering::Acquire);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.0 != shape {
        *known = (shape, read()?);
    }
    let mut all = known.1.clone();
    drop(known);
    let active = active();
    for t in all.iter_mut().filter(|t| t.state == "running") {
        let Some(p) = active.as_ref().and_then(|a| a.get(&t.id)).map(|a| a.look()) else { continue };
        (t.done, t.total, t.speed, t.note) = (p.done, p.total, p.speed, p.note.into());
    }
    Ok(all)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Added {
    pub new: usize,
    /// Already on the list and not finished.
    pub waiting: usize,
    /// Already downloaded in this quality.
    pub have: usize,
    /// Files on this computer.
    pub local: usize,
}
/// `quality`: a name like `320k`, or empty for the preferred one. `list`: the list they come from.
pub fn add(songs: &[Song], quality: &str, list: &str) -> Result<Added> {
    let quality = if quality.is_empty() { lx_source::preferred_quality() } else { quality.to_owned() };
    let skip = settings().skip_existing;
    let db = open()?;
    let tx = db.change()?;
    let mut sum = Added::default();
    for song in songs {
        if song.is_local() {
            sum.local += 1;
            continue;
        }
        let (track, own) = (song.key(), format!("{}@{quality}", song.key()));
        let known: Option<(i64, String, Option<String>)> = tx
            .query_row("SELECT id,state,filename FROM transfers WHERE identity=?1 OR identity=?2 AND quality=''", params![own, track], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        match known {
            None => {
                tx.execute("INSERT INTO transfers(identity,track,song,quality,list) VALUES(?1,?2,?3,?4,?5)", params![own, track, serde_json::to_string(song)?, quality, list])?;
                sum.new += 1;
            }
            Some((_, state, _)) if matches!(state.as_str(), "queued" | "running" | "paused") => sum.waiting += 1,
            Some((_, state, name)) if skip && state == "done" && name.as_deref().and_then(located).is_some_and(|p| p.is_file()) => sum.have += 1,
            Some((id, ..)) => {
                tx.execute(
                    "UPDATE transfers SET identity=?2,track=?3,song=?4,quality=?5,list=?6,state='queued',note='',done=0,total=NULL,validator=NULL,filename=NULL WHERE id=?1",
                    params![id, own, track, serde_json::to_string(song)?, quality, list],
                )?;
                sum.new += 1;
            }
        }
    }
    tx.commit()?;
    changed();
    pump();
    Ok(sum)
}
/// Every song when `ids` is empty.
pub fn pause(ids: &[i64]) -> Result<()> {
    each(ids, "UPDATE transfers SET state='paused' WHERE state IN ('running','queued')", true)
}
pub fn resume(ids: &[i64]) -> Result<()> {
    // A finished one starts again only when its file is gone.
    let lost = list()?.into_iter().filter(|t| t.state == "failed" && t.file.is_none()).map(|t| t.id);
    let db = open()?;
    for id in lost.filter(|id| ids.contains(id)) {
        db.0.execute("UPDATE transfers SET state='failed',filename=NULL,done=0 WHERE id=?1 AND state='done'", [id])?;
    }
    each(ids, "UPDATE transfers SET state='queued',note='' WHERE state IN ('failed','paused')", false)
}
/// Off the list. Finished files stay.
pub fn remove(ids: &[i64]) -> Result<()> {
    let db = open()?;
    let mut left = Vec::new();
    for id in ids {
        if let Some(Some(part)) = db.0.query_row("SELECT part FROM transfers WHERE id=?1", [id], |r| r.get::<_, Option<String>>(0)).optional()? {
            left.push((*id, part));
        }
    }
    if !ids.is_empty() {
        each(ids, "DELETE FROM transfers WHERE 1", true)?;
    }
    // The part of a running one goes when its thread lets go of it.
    let running = active();
    left.into_iter().filter(|(id, _)| running.as_ref().is_none_or(|a| !a.contains_key(id))).for_each(|(_, part)| drop(fs::remove_file(part)));
    Ok(())
}
/// Takes the finished ones off the list.
pub fn clear() -> Result<()> {
    open()?.0.execute("DELETE FROM transfers WHERE state='done'", [])?;
    changed();
    Ok(())
}
fn each(ids: &[i64], sql: &str, stop: bool) -> Result<()> {
    let db = open()?;
    let tx = db.change()?;
    if ids.is_empty() {
        tx.execute(sql, [])?;
    }
    for id in ids {
        tx.execute(&format!("{sql} AND id=?1"), [id])?;
    }
    tx.commit()?;
    if stop {
        for (id, a) in active().iter().flatten() {
            if ids.is_empty() || ids.contains(id) {
                a.stop.store(true, Ordering::Release);
            }
        }
    }
    changed();
    pump();
    Ok(())
}
/// Once at the start. What the last session did not finish waits for the user, as in the original.
pub fn recover() -> Result<()> {
    open()?.0.execute("UPDATE transfers SET state='paused' WHERE state IN ('running','queued')", [])?;
    active().get_or_insert_default();
    changed();
    Ok(())
}

struct Job {
    id: i64,
    song: Song,
    quality: String,
    list: String,
}
/// Starts waiting songs until enough run.
fn pump() {
    let mut guard = active();
    let running = guard.get_or_insert_default();
    let most = settings().parallel.clamp(1, 6);
    while running.len() < most {
        let Ok(Some(job)) = claim(running) else { break };
        let id = job.id;
        let state = Arc::new(Active::default());
        running.insert(id, state.clone());
        let made = std::thread::Builder::new().name("lx-download".into()).spawn(move || {
            work(&job, &state);
            if let Some(running) = active().as_mut() {
                running.remove(&id);
            }
            changed();
            pump();
        });
        if made.is_err() {
            running.remove(&id);
            break;
        }
        changed();
    }
}
fn claim(running: &HashMap<i64, Arc<Active>>) -> Result<Option<Job>> {
    let db = open()?;
    // One that was paused and started again at once may still be closing its file.
    let busy = running.keys().map(i64::to_string).collect::<Vec<_>>().join(",");
    let row: Option<(i64, String, String, String)> = db
        .0
        .query_row(
            &format!("UPDATE transfers SET state='running' WHERE id=(SELECT min(id) FROM transfers WHERE state='queued' AND id NOT IN ({busy})) RETURNING id,song,quality,list"),
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    row.map(|(id, song, quality, list)| Ok(Job { id, song: serde_json::from_str(&song)?, quality, list })).transpose()
}
fn work(job: &Job, state: &Active) {
    convert::quiet();
    let Ok(db) = open() else { return };
    let s = settings();
    let result = fetch(&db, job, state, &s);
    let p = state.look();
    let _ = match &result {
        Ok(()) => db.0.execute("UPDATE transfers SET state='done',note='',done=?2,total=?2,validator=NULL,part=NULL WHERE id=?1 AND state='running'", params![job.id, p.done]),
        Err(e) => db.0.execute("UPDATE transfers SET state=CASE state WHEN 'running' THEN 'failed' ELSE state END,note=?2,done=?3,total=?4 WHERE id=?1 AND state IN ('running','paused')",
            params![job.id, if state.stopped() { String::new() } else { e.to_string() }, p.done, p.total]),
    };
    let gone = !db.0.query_row("SELECT EXISTS(SELECT 1 FROM transfers WHERE id=?1)", [job.id], |r| r.get(0)).unwrap_or(true);
    if gone && result.is_err() {
        if let Ok(part) = part(job, &s) {
            let _ = fs::remove_file(part);
        }
    }
}
fn target_folder(job: &Job, s: &Settings) -> Result<PathBuf> {
    let base = s.folder.clone().map_or_else(usual_folder, Ok)?;
    Ok(files::folder(&base, &job.list, s.by_list))
}
fn part(job: &Job, s: &Settings) -> Result<PathBuf> {
    Ok(target_folder(job, s)?.join(format!("{}.lxpart", job.id)))
}
/// The name without its extension, kept for this song until it is done. Other songs on the list
/// that are called the same get a number, another quality of the same song its level. A file from
/// elsewhere is left alone, or replaced when the user wants that.
fn choose(db: &Store, job: &Job, state: &Active, folder: &Path, stem: &str, exts: &[&str], quality: &str, skip: bool) -> Result<String> {
    let running = active();
    let folded = |name: &str| folder.join(name).to_string_lossy().to_lowercase();
    let others: Vec<String> = running.iter().flatten().filter(|(id, _)| **id != job.id).filter_map(|(_, a)| a.name.lock().ok()?.clone()).collect();
    let mut name = stem.to_owned();
    for n in 1..1000 {
        let mut next = None;
        for path in exts.iter().map(|ext| folder.join(format!("{name}.{ext}"))).filter(|p| files::is_there(p)) {
            let owner: Option<String> = db
                .0
                .query_row("SELECT track FROM transfers WHERE id<>?1 AND filename=?2 AND state<>'queued'", params![job.id, path.to_string_lossy()], |r| r.get(0))
                .optional()?;
            match owner {
                Some(track) if track == job.song.key() && n == 1 => next = Some(format!("{stem} [{}]", crate::quality::short(quality))),
                Some(_) => next = Some(format!("{stem} ({})", n + 1)),
                None if skip => return Err("存在同名文件，跳过下载".into()),
                None => {}
            }
        }
        if next.is_none() && others.contains(&folded(&name)) {
            next = Some(format!("{stem} ({})", n + 1));
        }
        match next {
            Some(other) => name = other,
            None => {
                *state.name.lock().unwrap_or_else(|e| e.into_inner()) = Some(folded(&name));
                return Ok(name);
            }
        }
    }
    Err("同名文件太多".into())
}
fn fetch(db: &Store, job: &Job, state: &Active, s: &Settings) -> Result<()> {
    // Downloaded before, only the rest went wrong.
    let ready: Option<String> = db.0.query_row("SELECT filename FROM transfers WHERE id=?1", [job.id], |r| r.get(0))?;
    let ready = ready.as_deref().and_then(located).filter(|p| files::is_there(p));
    let (path, quality) = match ready {
        Some(path) => {
            let size = path.metadata()?.len();
            state.at(size, Some(size));
            (path, job.quality.clone())
        }
        None => receive(db, job, state, s)?,
    };
    let lossless = !matches!(quality.as_str(), "128k" | "192k" | "320k" | "") || path.extension().is_some_and(|e| e == "flac" || e == "wav");
    let path = match s.convert.filter(|f| lossless && path.extension().is_none_or(|e| e != f.ext())) {
        Some(format) => {
            state.say("正在转换");
            let to = path.with_extension(format.ext());
            if !s.skip_existing && to.exists() {
                fs::remove_file(&to)?;
            }
            convert::run(&path, &to, format, &mut |_| !state.stopped()).map_err(|e| format!("转换失败：{e}"))?;
            if s.delete_source {
                let _ = fs::remove_file(&path);
            }
            remember(db, job.id, &to)?;
            to
        }
        None => path,
    };
    state.say("正在写入标签和歌词");
    finish(&job.song, &path, s);
    Ok(())
}
fn remember(db: &Store, id: i64, path: &Path) -> Result<()> {
    db.0.execute("UPDATE transfers SET filename=?2 WHERE id=?1", params![id, path.to_string_lossy()])?;
    Ok(())
}
/// Gives the finished file its name.
fn receive(db: &Store, job: &Job, state: &Active, s: &Settings) -> Result<(PathBuf, String)> {
    let folder = target_folder(job, s)?;
    fs::create_dir_all(&folder).map_err(|e| format!("无法使用下载目录，请检查设置（{e}）"))?;
    let part = part(job, s)?;
    db.0.execute("UPDATE transfers SET part=?2 WHERE id=?1", params![job.id, part.to_string_lossy()])?;
    let mut tries = 0;
    loop {
        state.say("正在获取链接");
        let place = transfer::address_for(&job.song, &job.quality, s.other_source, false)?;
        if state.stopped() {
            return Err("已暂停".into());
        }
        let quality = if place.quality.is_empty() { "128k".into() } else { place.quality.clone() };
        let stem = files::stem(&s.name, files::About::new(&job.song, &quality));
        // Before the transfer, so that nothing is fetched only to be thrown away.
        let later = s.convert.map(Format::ext);
        let pick = |ext: &str| {
            let exts: Vec<&str> = [ext].into_iter().chain(later).collect();
            choose(db, job, state, &folder, &stem, &exts, &quality, s.skip_existing)
        };
        let mut name = pick(files::ext(&quality))?;
        let url = place.urls().cycle().nth(tries).unwrap_or(&place.url);
        let auth = s.dav.as_ref().and_then(|a| a.header(url));
        let tag: Option<String> = db.0.query_row("SELECT validator FROM transfers WHERE id=?1", [job.id], |r| r.get(0))?;
        let mut kept = tag.clone();
        state.say("");
        let got = transfer::receive_with_auth(url, &part, tag.as_deref(), auth, |done, total, tag| {
            if state.stopped() {
                return Err("已暂停".into());
            }
            if kept.as_deref() != tag {
                kept = tag.map(str::to_owned);
                db.0.execute("UPDATE transfers SET validator=?2 WHERE id=?1", params![job.id, tag])?;
            }
            state.at(done, total);
            Ok(())
        });
        let ext = match got {
            Ok(ext) => ext,
            Err(e) if state.stopped() || tries == 2 => return Err(e),
            Err(_) => {
                // Links run out and servers hiccup: ask for a new address and go on.
                tries += 1;
                state.say("正在重试");
                for _ in 0..10 {
                    std::thread::sleep(Duration::from_millis(100));
                    if state.stopped() {
                        return Err("已暂停".into());
                    }
                }
                continue;
            }
        };
        if ext != files::ext(&quality) {
            name = pick(ext)?;
        }
        let to = folder.join(format!("{name}.{ext}"));
        if !s.skip_existing && to.exists() {
            fs::remove_file(&to).map_err(|e| format!("同名文件正在使用，无法替换（{e}）"))?;
        }
        fs::rename(&part, &to).map_err(|e| format!("歌曲保存位置没有写入权限或被占用（{e}）"))?;
        // The identity keeps the quality that was asked for.
        db.0.execute(
            "UPDATE transfers SET filename=?2,validator=NULL,part=NULL,quality=?3 WHERE id=?1",
            params![job.id, to.to_string_lossy(), place.quality],
        )?;
        return Ok((to, quality));
    }
}

/// Tags, cover and lyrics. The song itself is fine without them, so nothing here is an error.
fn finish(song: &Song, path: &Path, s: &Settings) {
    let picture = s.picture.then(|| media::picture_of(song, s.other_source)).flatten();
    let tracks = (s.tag_lyrics.on || s.file_lyrics.on).then(|| media::tracks_of(song, s.other_source)).filter(|t| !t[0].trim().is_empty());
    let inside = tracks.as_ref().filter(|_| s.tag_lyrics.on).map(|t| lrc::build(t, s.tag_lyrics));
    let _ = write_tags(song, path, picture, inside);
    if let Some(tracks) = tracks.filter(|_| s.file_lyrics.on) {
        let _ = fs::write(path.with_extension("lrc"), lrc::encode(&lrc::build(&tracks, s.file_lyrics), s.gbk));
    }
}
fn write_tags(song: &Song, path: &Path, picture: Option<Vec<u8>>, lyrics: Option<String>) -> Result<()> {
    let file = lofty::read_from_path(path)?;
    let kind = file.primary_tag_type();
    let mut tag = file.primary_tag().cloned().unwrap_or_else(|| Tag::new(kind));
    drop(file);
    tag.set_title(song.name.clone());
    if !song.artist.is_empty() {
        tag.set_artist(song.artist.replace('、', ";"));
    }
    if !song.album.is_empty() {
        tag.set_album(song.album.clone());
    }
    if let Some(lyrics) = lyrics {
        tag.insert_text(ItemKey::Lyrics, lyrics);
    }
    if let Some(data) = picture {
        let mime = if data.starts_with(b"\x89PNG") { MimeType::Png } else { MimeType::Jpeg };
        while !tag.pictures().is_empty() {
            tag.remove_picture(0);
        }
        tag.push_picture(Picture::new_unchecked(PictureType::CoverFront, Some(mime), None, data));
    }
    tag.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

#[cfg(test)]
mod tests;
