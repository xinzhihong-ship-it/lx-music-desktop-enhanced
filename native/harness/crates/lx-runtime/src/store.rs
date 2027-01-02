use crate::{
    library::{List, Song, Source},
    Result,
};
use crate::lists::{info_of, same_origin, same_song, Origin};
use crate::sync::data::{track_id, Lists, Track, UserList};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub const LOVE: &str = "favorites";
pub const HISTORY: &str = "history";
/// Songs leave this list when they are played, so it is never shared with other devices.
pub const QUEUE: &str = "queue";
/// "试听列表" of the original application.
pub const TRIAL: &str = "default";
/// Lists that fill themselves while listening. A song of one platform is in them once, whatever ids it has there.
const ONCE: [&str; 2] = [TRIAL, HISTORY];
const SYSTEM: [&str; 4] = [LOVE, HISTORY, QUEUE, TRIAL];

pub fn is_system(id: &str) -> bool {
    SYSTEM.contains(&id)
}

/// What the list of `QUEUE` is called on the screen. Libraries, backups and links keep the name it had before.
pub const QUEUE_NAME: &str = "下一首播放";
pub const QUEUE_ONCE: &str = "待播清单";
pub fn shown_name(id: &str, name: String) -> String {
    if id == QUEUE { QUEUE_NAME.into() } else { name }
}

static WRITER: Mutex<()> = Mutex::new(());
static REVISION: AtomicU64 = AtomicU64::new(1);
static LOVED: AtomicU64 = AtomicU64::new(1);
static LATER: AtomicU64 = AtomicU64::new(1);
static RECENT: AtomicU64 = AtomicU64::new(1);
/// Grows with every change of the lists that other devices may see.
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}
/// Like `revision`, for "我喜欢" only.
pub fn love_revision() -> u64 {
    LOVED.load(Ordering::Acquire)
}
/// Like `revision`, for the songs to play next, which `revision` leaves out.
pub fn queue_revision() -> u64 {
    LATER.load(Ordering::Acquire)
}
/// Recording a listen invalidates history, without invalidating ordinary song lists.
pub fn history_revision() -> u64 {
    RECENT.load(Ordering::Acquire)
}
/// Held while lists change, so that a merge never overwrites an edit made in between.
pub(crate) struct Writing(#[allow(dead_code)] MutexGuard<'static, ()>);
pub(crate) fn writing() -> Writing {
    Writing(WRITER.lock().unwrap_or_else(|e| e.into_inner()))
}
impl Writing {
    pub fn changed(&self) {
        LOVED.fetch_add(1, Ordering::AcqRel);
        REVISION.fetch_add(1, Ordering::AcqRel);
    }
    /// One list changed.
    pub fn touched(&self, id: &str) {
        match id {
            HISTORY => {
                RECENT.fetch_add(1, Ordering::AcqRel);
            }
            QUEUE => {
                LATER.fetch_add(1, Ordering::AcqRel);
            }
            LOVE => self.changed(),
            _ => {
                REVISION.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

/// Where programs of this user keep their data, whatever this program is told to use.
pub(crate) fn system_data() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        var("APPDATA").or_else(|| Some(var("USERPROFILE")?.join("AppData").join("Roaming")))
    } else if cfg!(target_os = "macos") {
        Some(var("HOME")?.join("Library").join("Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))
    }
}
pub(crate) fn location() -> Result<PathBuf> {
    let root = std::env::var_os("LX_NATIVE_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(system_data()?.join("lx-native")))
        .ok_or("找不到用户目录")?;
    Ok(root.join("library.sqlite"))
}
pub fn path() -> Result<PathBuf> {
    let path = location()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?
    }
    Ok(path)
}
pub struct Store(pub Connection);
/// Begins a change. It waits its turn right away: SQLite refuses at once when a change that began
/// with reading meets another one.
fn change(db: &Connection) -> rusqlite::Result<rusqlite::Transaction<'_>> {
    rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)
}
impl Store {
    /// The folder of the program has another place, as on an iPhone after every update. What is kept names files in it.
    pub fn relocate(&self, from: &str, to: &str) -> Result<()> {
        let change = self.change()?;
        let columns: Vec<(String, String)> = change
            .prepare("SELECT m.name, c.name FROM sqlite_master m, pragma_table_info(m.name) c WHERE m.type='table' AND m.name NOT LIKE 'sqlite_%' AND upper(c.type)='TEXT'")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (table, column) in columns {
            let (table, column) = (table.replace('"', "\"\""), column.replace('"', "\"\""));
            change.execute(&format!("UPDATE OR IGNORE \"{table}\" SET \"{column}\"=replace(\"{column}\",?1,?2) WHERE instr(\"{column}\",?1)"), [from, to])?;
        }
        change.commit()?;
        Ok(())
    }
    pub(crate) fn change(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        change(&self.0)
    }
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch("
     PRAGMA foreign_keys=ON;
     PRAGMA trusted_schema=OFF;
     CREATE TABLE IF NOT EXISTS albums(id TEXT PRIMARY KEY,name TEXT NOT NULL,
       position INTEGER NOT NULL DEFAULT 0,info TEXT NOT NULL DEFAULT '');
     CREATE TABLE IF NOT EXISTS tracks(seq INTEGER PRIMARY KEY,album TEXT REFERENCES albums(id) ON DELETE CASCADE,
       identity TEXT NOT NULL, song TEXT NOT NULL, info TEXT, UNIQUE(album,identity));
     CREATE INDEX IF NOT EXISTS by_album ON tracks(album,seq);
     CREATE TABLE IF NOT EXISTS local_songs(seq INTEGER PRIMARY KEY,identity TEXT UNIQUE NOT NULL,song TEXT NOT NULL);
     CREATE TABLE IF NOT EXISTS preferences(key TEXT PRIMARY KEY,value TEXT);
     CREATE TABLE IF NOT EXISTS lyrics(key TEXT PRIMARY KEY,tracks TEXT NOT NULL,used INTEGER NOT NULL);
     CREATE TABLE IF NOT EXISTS lyric_choices(key TEXT PRIMARY KEY,choice TEXT NOT NULL);
     CREATE TABLE IF NOT EXISTS song_keys(name TEXT PRIMARY KEY,keys TEXT NOT NULL);
     CREATE TABLE IF NOT EXISTS transfers(
       id INTEGER PRIMARY KEY AUTOINCREMENT,identity TEXT UNIQUE NOT NULL,song TEXT NOT NULL,
       state TEXT NOT NULL DEFAULT 'queued',done INTEGER NOT NULL DEFAULT 0,total INTEGER,
       validator TEXT,filename TEXT,note TEXT NOT NULL DEFAULT '');")?;
        upgrade(&db)?;
        repair_ids(&db)?;
        join_doubles(&db)?;
        gather_local(&db)?;
        // After the ids, which the first of these columns repeats.
        if db.prepare("SELECT track FROM transfers").is_err() {
            db.execute_batch("ALTER TABLE transfers ADD COLUMN track TEXT NOT NULL DEFAULT '';
             ALTER TABLE transfers ADD COLUMN quality TEXT NOT NULL DEFAULT '';
             ALTER TABLE transfers ADD COLUMN list TEXT NOT NULL DEFAULT '';
             ALTER TABLE transfers ADD COLUMN part TEXT;
             UPDATE transfers SET track=identity;")?;
        }
        // Even without anything to insert this would wait for whoever is writing.
        let there: i64 = db.query_row("SELECT count(*) FROM albums WHERE id IN('favorites','history','queue','default')", [], |r| r.get(0))?;
        if there < 4 {
            db.execute_batch("INSERT OR IGNORE INTO albums(id,name,position)
     VALUES('favorites','我喜欢',-4),('history','最近播放',-2),('queue','待播清单',-1),('default','试听列表',-3);")?;
        }
        Ok(Self(db))
    }
    pub fn lists(&self) -> Result<Vec<List>> {
        let mut stmt=self.0.prepare("SELECT id,name,(SELECT count(*) FROM tracks WHERE album=id) FROM albums ORDER BY position,rowid")?;
        let rows = stmt.query_map([], |r| {
            Ok(List {
                id: r.get(0)?,
                name: r.get(1)?,
                count: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn name(&self, id: Option<&str>, name: &str) -> Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err("歌单名称需要 1 至 64 个字符".into());
        }
        let lock = writing();
        let taken = "SELECT 1 FROM albums WHERE name=?1 AND id IS NOT ?2 AND id<>'queue'";
        if name == QUEUE_NAME || self.0.query_row(taken, params![name, id], |_| Ok(())).optional()?.is_some() {
            return Err("已有同名歌单".into());
        }
        let id = self.name_as(id, name)?;
        lock.changed();
        Ok(id)
    }
    /// For callers that already hold the writer lock.
    pub(crate) fn name_as(&self, id: Option<&str>, name: &str) -> Result<String> {
        if let Some(key) = id {
            if is_system(key) {
                return Err("系统歌单不能重命名".into());
            }
            self.0.execute("UPDATE albums SET name=?1 WHERE id=?2", [name, key])?;
            return Ok(key.into());
        }
        Ok(self.0.query_row(
            "INSERT INTO albums(id,name,position) SELECT 'user-'||lower(hex(randomblob(16))),?1,max(0,max(position)+1) FROM albums RETURNING id",
            [name],
            |r| r.get(0),
        )?)
    }
    pub fn delete(&self, id: &str) -> Result<()> {
        if is_system(id) {
            return Err("系统歌单不能删除".into());
        }
        let lock = writing();
        self.0.execute("DELETE FROM albums WHERE id=?1", [id])?;
        lock.changed();
        Ok(())
    }
    /// Where new songs go in lists of the user. The original puts them first.
    pub fn adds_first(&self) -> bool {
        self.get("add_first").as_deref() != Some("false")
    }
    pub fn add(&self, id: &str, songs: &[Song]) -> Result<usize> {
        self.place(id, songs, id != HISTORY && id != QUEUE && self.adds_first())
    }
    /// Songs that are already in a list stay where they are, except in the queue: there `first` moves them.
    pub fn place(&self, id: &str, songs: &[Song], first: bool) -> Result<usize> {
        let lock = writing();
        let tx = self.change()?;
        let (mut n, mut joined) = (0, false);
        let mut there = if ONCE.contains(&id) { same_songs(&tx, id)? } else { HashMap::new() };
        let lowest: i64 = tx.query_row("SELECT coalesce(min(seq),1) FROM tracks", [], |r| r.get(0))?;
        for (i, song) in songs.iter().enumerate() {
            let mut s = song.clone();
            // Keep a usable copy even if the original LX list is later removed.
            if let Source::List { local, .. } = s.source {
                s.source = if local {
                    Source::File(song.local_path()?)
                } else {
                    Source::Online(song.info()?)
                };
            }
            if id == HISTORY || first && id == QUEUE {
                tx.execute(
                    "DELETE FROM tracks WHERE album=?1 AND identity=?2",
                    params![id, s.key()],
                )?;
            }
            let mark = same_song(&s).filter(|_| ONCE.contains(&id));
            if let Some(mut rows) = mark.as_ref().and_then(|m| there.remove(m)) {
                // The newest entry of a song is the one to keep: in the place of the earlier one, or on top of the played ones.
                let stays = rows.iter().position(|r| r.1 == s.key()).unwrap_or(0);
                let (place, key) = rows.remove(stays);
                for (seq, _) in &rows {
                    joined |= tx.execute("DELETE FROM tracks WHERE seq=?1", [seq])? > 0;
                }
                if id == HISTORY {
                    tx.execute("DELETE FROM tracks WHERE seq=?1", [place])?;
                } else {
                    if key != s.key() {
                        tx.execute("UPDATE tracks SET identity=?2,song=?3,info=NULL WHERE seq=?1", params![place, s.key(), serde_json::to_string(&s)?])?;
                        joined = true;
                    }
                    there.extend(mark.map(|m| (m, vec![(place, s.key())])));
                    continue;
                }
            }
            if id != HISTORY && id != QUEUE {
                keep_local(&tx, &s, None)?;
            }
            let seq = first.then(|| lowest - (songs.len() - i) as i64);
            n+=tx.execute("INSERT INTO tracks(seq,album,identity,song) VALUES(?4,?1,?2,?3) ON CONFLICT(album,identity) DO NOTHING",params![id,s.key(),serde_json::to_string(&s)?,seq])?;
            there.extend(mark.map(|m| (m, vec![(tx.last_insert_rowid(), s.key())])));
        }
        if id == HISTORY {
            tx.execute("DELETE FROM tracks WHERE album=?1 AND seq IN (SELECT seq FROM tracks WHERE album=?1 ORDER BY seq DESC LIMIT -1 OFFSET 1000)",[id])?;
        }
        tx.commit()?;
        if n > 0 || joined {
            lock.touched(id);
        }
        Ok(n)
    }
    /// The list made from a playlist of a platform, if there is one.
    pub fn collected(&self, source: &str, playlist: &str) -> Result<Option<(String, String)>> {
        let same = |o: &Origin| o.source == source && same_origin(source, &o.id, playlist);
        Ok(self.details()?.into_iter().find(|l| l.origin.as_ref().is_some_and(same)).map(|l| (l.id, l.name)))
    }
    pub fn collect(&self, name: &str, source: &str, playlist: &str, songs: &[Song]) -> Result<String> {
        self.adopt(name, &Origin { source: source.into(), id: playlist.into() }, songs)
    }
    /// A list with this id, made when it is missing.
    pub fn ensure(&self, id: &str, name: &str, info: &Value) -> Result<()> {
        let lock = writing();
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(64).collect();
        let n = self.0.execute(
            "INSERT INTO albums(id,name,position,info) SELECT ?1,?2,max(0,max(position)+1),?3 FROM albums WHERE true ON CONFLICT(id) DO NOTHING",
            params![id, if name.is_empty() { "新歌单" } else { &name }, if info.is_null() { "{}".to_string() } else { info.to_string() }],
        )?;
        if n > 0 {
            lock.changed();
        }
        Ok(())
    }
    /// Keep a playlist of a platform as a list that remembers where it came from.
    pub fn adopt(&self, name: &str, origin: &Origin, songs: &[Song]) -> Result<String> {
        let Origin { source, id: playlist } = origin;
        // The original names lists of charts by the chart alone.
        let mark = if playlist.starts_with("board__") { playlist.clone() } else { format!("{source}__{playlist}") };
        let id = format!("{source}_{}", crate::catalog::md5_hex(mark.as_bytes()));
        let name: String = name.trim().chars().take(64).collect();
        {
            let lock = writing();
            self.0.execute(
                "INSERT INTO albums(id,name,position,info) SELECT ?1,?2,max(0,max(position)+1),?3 FROM albums",
                params![id, if name.is_empty() { playlist } else { &name }, info_of(origin).to_string()],
            )?;
            lock.changed();
        }
        self.place(&id, songs, false)?;
        Ok(id)
    }
    /// Every song of a list with its key and the form other LX programs know.
    pub fn entries(&self, id: &str) -> Result<Vec<(String, Song, Value)>> {
        let mut stmt = self.0.prepare("SELECT identity,song,info FROM tracks WHERE album=?1 ORDER BY seq")?;
        let mut rows = stmt.query([id])?;
        let mut all = Vec::new();
        while let Some(r) = rows.next()? {
            let song: Song = serde_json::from_str(r.get_ref(1)?.as_str()?)?;
            let raw = r.get_ref(2)?.as_str().ok().and_then(|t| serde_json::from_str(t).ok());
            let info = match raw {
                Some(v) => v,
                None => crate::backup::public_info(&song)?,
            };
            all.push((r.get(0)?, song, info));
        }
        Ok(all)
    }
    /// The songs of this computer that the user added, newest first unless new songs go to the end of lists.
    pub fn of_this_computer(&self) -> Result<Vec<Song>> {
        let mut found = self.0.prepare("SELECT song FROM local_songs ORDER BY seq")?;
        let mut rows = found.query([])?;
        let mut all = Vec::new();
        while let Some(r) = rows.next()? {
            all.extend(serde_json::from_str::<Song>(r.get_ref(0)?.as_str()?).ok());
        }
        Ok(all)
    }
    pub fn local_count(&self) -> usize {
        self.0.query_row("SELECT count(*) FROM local_songs", [], |r| r.get::<_, i64>(0)).map_or(0, |n| n as usize)
    }
    /// Adds files to the songs of this computer, and to no list. Returns how many were not there yet.
    pub fn add_local(&self, songs: &[Song]) -> Result<usize> {
        let lock = writing();
        let tx = self.change()?;
        let lowest: i64 = tx.query_row("SELECT coalesce(min(seq),1) FROM local_songs", [], |r| r.get(0))?;
        let first = self.adds_first();
        let mut n = 0;
        for (i, song) in songs.iter().enumerate() {
            n += keep_local(&tx, song, first.then(|| lowest - (songs.len() - i) as i64))?;
        }
        tx.commit()?;
        if n > 0 {
            lock.touched(TRIAL);
        }
        Ok(n)
    }
    /// The lists that hold a song, without the played ones and those to play next.
    pub fn holding(&self, key: &str) -> Result<Vec<String>> {
        let mut found = self.0.prepare_cached("SELECT album FROM tracks WHERE identity=?1 AND album NOT IN (?2,?3)")?;
        let lists = found.query_map(params![key, HISTORY, QUEUE], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        Ok(lists)
    }
    pub fn remove_keys(&self, id: &str, keys: &[String]) -> Result<usize> {
        let lock = writing();
        let tx = self.change()?;
        let mut n = 0;
        for key in keys {
            n += tx.execute("DELETE FROM tracks WHERE album=?1 AND identity=?2", params![id, key])?;
        }
        tx.commit()?;
        if n > 0 {
            lock.touched(id);
        }
        Ok(n)
    }
    pub fn remove(&self, id: &str, s: &Song) -> Result<()> {
        let lock = writing();
        self.0.execute(
            "DELETE FROM tracks WHERE album=?1 AND identity=?2",
            params![id, s.key()],
        )?;
        lock.touched(id);
        Ok(())
    }

    /// Everything other devices may see, in the form the sync protocol uses.
    pub(crate) fn shared(&self) -> Result<Lists> {
        let tx = self.change()?;
        let mut stmt = tx.prepare("SELECT song,info FROM tracks WHERE album=?1 ORDER BY seq")?;
        let mut songs = |id: &str| -> Result<Vec<Track>> {
            let mut rows = stmt.query([id])?;
            let mut all = Vec::new();
            while let Some(r) = rows.next()? {
                let song: Song = serde_json::from_str(r.get_ref(0)?.as_str()?)?;
                let raw = r.get_ref(1)?.as_str().ok().and_then(|t| serde_json::from_str(t).ok());
                let info = match (raw, song.source) {
                    (Some(v), _) => v,
                    (None, Source::Online(v)) => v,
                    (None, source) => crate::backup::music_info(&Song { source, ..song })?,
                };
                if !track_id(&info).is_empty() {
                    all.push(Arc::new(info));
                }
            }
            Ok(all)
        };
        let mut lists = Lists { trial: songs(TRIAL)?, love: songs(LOVE)?, user: Vec::new() };
        let mut albums = tx.prepare("SELECT id,name,info FROM albums ORDER BY position,rowid")?;
        let mut rows = albums.query([])?;
        while let Some(r) = rows.next()? {
            let (id, name): (String, String) = (r.get(0)?, r.get(1)?);
            if is_system(&id) {
                continue;
            }
            let mut info: Map<String, Value> = serde_json::from_str(r.get_ref(2)?.as_str()?).unwrap_or_else(|_| {
                let empty = ["source", "sourceListId", "locationUpdateTime"];
                empty.map(|k| (k.to_string(), Value::Null)).into_iter().collect()
            });
            info.insert("id".into(), id.clone().into());
            info.insert("name".into(), name.into());
            lists.user.extend(UserList::new(info, songs(&id)?));
        }
        Ok(lists)
    }
    /// Turn the shared lists from `old` into `new`. The caller holds the writer lock since reading `old`.
    pub(crate) fn share(&self, old: &Lists, new: &Lists, lock: &Writing) -> Result<()> {
        let tx = self.change()?;
        let fill = |id: &str, songs: &[Track]| -> Result<()> {
            let before = self.keys(id, "")?;
            tx.execute("DELETE FROM tracks WHERE album=?1", [id])?;
            let mut stmt = tx.prepare_cached("INSERT OR IGNORE INTO tracks(album,identity,song,info) VALUES(?1,?2,?3,?4)")?;
            for raw in songs {
                let song = Song::from_other_device(raw);
                let info = song.is_local().then(|| raw.to_string());
                let text = serde_json::to_string(&song)?;
                if stmt.execute(params![id, song.key(), text, info])? == 0 {
                    // Two entries for one file. Keep both, or this device would delete one everywhere.
                    stmt.execute(params![id, format!("id:{}", track_id(raw)), text, info])?;
                }
            }
            let after: HashSet<String> = self.keys(id, "")?.into_iter().collect();
            self.lost_elsewhere(id, before.into_iter().filter(|k| !after.contains(k)).collect())?;
            Ok(())
        };
        if old.trial != new.trial {
            fill(TRIAL, &new.trial)?;
        }
        if old.love != new.love {
            fill(LOVE, &new.love)?;
        }
        for list in old.user.iter().filter(|l| !new.user.iter().any(|n| n.id == l.id)) {
            tx.execute("DELETE FROM albums WHERE id=?1", [&list.id])?;
        }
        for (position, list) in new.user.iter().enumerate().filter(|(_, l)| !is_system(&l.id)) {
            let before = old.user.iter().find(|l| l.id == list.id);
            let mut info = list.info.clone();
            info.remove("id");
            let name = info.remove("name").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
            tx.execute(
                "INSERT INTO albums(id,name,position,info) VALUES(?1,?2,?3,?4)
                 ON CONFLICT(id) DO UPDATE SET name=?2,position=?3,info=?4",
                params![list.id, name, position as i64, Value::Object(info).to_string()],
            )?;
            if before.is_none_or(|l| l.songs != list.songs) {
                fill(&list.id, &list.songs)?;
            }
        }
        tx.commit()?;
        lock.changed();
        Ok(())
    }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO preferences VALUES(?1,?2)",
            [key, value],
        )?;
        Ok(())
    }
    /// Lyrics fetched before: text, translation, romanised text, words.
    pub(crate) fn lyrics(&self, key: &str) -> Option<[String; 4]> {
        let text: String = self.0.query_row("SELECT tracks FROM lyrics WHERE key=?1", [key], |r| r.get(0)).ok()?;
        let _ = self.0.execute("UPDATE lyrics SET used=unixepoch() WHERE key=?1 AND used<unixepoch()-86400", [key]);
        serde_json::from_str(&text).ok()
    }
    /// Keeps the lyrics of the last 3000 songs.
    pub(crate) fn keep_lyrics(&self, key: &str, tracks: &[String; 4]) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO lyrics VALUES(?1,?2,unixepoch())", (key, serde_json::to_string(tracks)?))?;
        self.0.execute("DELETE FROM lyrics WHERE key IN (SELECT key FROM lyrics ORDER BY used DESC LIMIT -1 OFFSET 3000)", [])?;
        Ok(())
    }
    pub(crate) fn forget_lyrics(&self, key: &str) -> Result<()> {
        self.0.execute("DELETE FROM lyrics WHERE key=?1", [key])?;
        Ok(())
    }
    pub(crate) fn song_key(&self, name: &str) -> Option<crate::key::Keys> {
        let text: String = self.0.query_row("SELECT keys FROM song_keys WHERE name=?1", [name], |r| r.get(0)).ok()?;
        serde_json::from_str(&text).ok()
    }
    pub(crate) fn keep_song_key(&self, name: &str, keys: Option<&crate::key::Keys>) -> Result<()> {
        match keys {
            Some(k) => self.0.execute("INSERT OR REPLACE INTO song_keys VALUES(?1,?2)", (name, serde_json::to_string(k)?))?,
            None => self.0.execute("DELETE FROM song_keys WHERE name=?1", [name])?,
        };
        Ok(())
    }
    /// What the user chose for the lyrics of a song.
    pub(crate) fn lyric_choice(&self, key: &str) -> Option<crate::lyrics::find::Choice> {
        let text: String = self.0.query_row("SELECT choice FROM lyric_choices WHERE key=?1", [key], |r| r.get(0)).ok()?;
        serde_json::from_str(&text).ok()
    }
    pub(crate) fn keep_lyric_choice(&self, key: &str, choice: Option<&crate::lyrics::find::Choice>) -> Result<()> {
        match choice {
            Some(c) => self.0.execute("INSERT OR REPLACE INTO lyric_choices VALUES(?1,?2)", (key, serde_json::to_string(c)?))?,
            None => self.0.execute("DELETE FROM lyric_choices WHERE key=?1", [key])?,
        };
        Ok(())
    }
    pub fn get(&self, key: &str) -> Option<String> {
        self.0
            .query_row("SELECT value FROM preferences WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .ok()
    }
    pub fn keys(&self, id: &str, q: &str) -> Result<Vec<String>> {
        let order = if id == HISTORY { "DESC" } else { "ASC" };
        let mut stmt=self.0.prepare(&format!("SELECT identity,CASE WHEN ?2 THEN song END FROM tracks WHERE album=?1 ORDER BY seq {order}"))?;
        let mut rows = stmt.query(params![id, !q.is_empty()])?;
        let mut keys = Vec::new();
        while let Some(r) = rows.next()? {
            if q.is_empty() || serde_json::from_str::<Song>(&r.get::<_, String>(1)?)?.matches(q) {
                keys.push(r.get(0)?)
            }
        }
        Ok(keys)
    }
    pub fn fetch<'a>(&self, id: &str, keys: impl Iterator<Item = &'a String>) -> Result<Vec<Song>> {
        let mut stmt = self
            .0
            .prepare("SELECT song FROM tracks WHERE album=?1 AND identity=?2")?;
        keys.map(|key| {
            Ok(serde_json::from_str(
                &stmt.query_row([id, key], |r| r.get::<_, String>(0))?,
            )?)
        })
        .collect()
    }
}

/// Tables of earlier versions had unique names, no order and no room for data of other devices.
fn upgrade(db: &Connection) -> Result<()> {
    if db.prepare("SELECT position,info FROM albums").is_err() {
        db.execute_batch("
     PRAGMA foreign_keys=OFF;
     BEGIN IMMEDIATE;
     CREATE TABLE albums_new(id TEXT PRIMARY KEY,name TEXT NOT NULL,
       position INTEGER NOT NULL DEFAULT 0,info TEXT NOT NULL DEFAULT '');
     INSERT INTO albums_new(id,name,position) SELECT id,name,
       CASE id WHEN 'favorites' THEN -4 WHEN 'history' THEN -2 WHEN 'queue' THEN -1 ELSE rowid END FROM albums ORDER BY rowid;
     DROP TABLE albums;
     ALTER TABLE albums_new RENAME TO albums;
     COMMIT;
     PRAGMA foreign_keys=ON;")?;
    }
    if db.prepare("SELECT info FROM tracks").is_err() {
        db.execute_batch("ALTER TABLE tracks ADD COLUMN info TEXT")?;
    }
    Ok(())
}

/// Once per library: give songs the ids that the other LX programs use.
fn repair_ids(db: &Connection) -> Result<()> {
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? >= 1 {
        return Ok(());
    }
    let tx = change(db)?;
    for table in ["tracks", "transfers"] {
        let mut stmt = tx.prepare(&format!("SELECT rowid,song FROM {table}"))?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows.collect::<rusqlite::Result<Vec<_>>>()? {
            let Ok(mut song) = serde_json::from_str::<Song>(&row.1) else { continue };
            let Source::Online(v) = &mut song.source else { continue };
            if crate::catalog::repair(v) {
                let text = serde_json::to_string(&song)?;
                if tx.execute(&format!("UPDATE OR IGNORE {table} SET identity=?2,song=?3 WHERE rowid=?1"), params![row.0, song.key(), text])? == 0 {
                    tx.execute(&format!("DELETE FROM {table} WHERE rowid=?1"), [row.0])?;
                }
            }
        }
    }
    tx.pragma_update(None, "user_version", 1)?;
    tx.commit()?;
    Ok(())
}
/// The entries of every song in a list, by what is the same for them: place and key, from the top of the table.
fn same_songs(db: &Connection, id: &str) -> Result<HashMap<String, Vec<(i64, String)>>> {
    let mut stmt = db.prepare("SELECT seq,identity,song FROM tracks WHERE album=?1 ORDER BY seq")?;
    let mut rows = stmt.query([id])?;
    let mut all: HashMap<String, Vec<(i64, String)>> = HashMap::new();
    while let Some(r) = rows.next()? {
        if let Some(mark) = serde_json::from_str(&r.get::<_, String>(2)?).ok().as_ref().and_then(same_song) {
            all.entry(mark).or_default().push((r.get(0)?, r.get(1)?));
        }
    }
    Ok(all)
}
/// A file goes to the songs of this computer. One that another device named in its own way does not.
pub(crate) fn keep_local(db: &Connection, song: &Song, seq: Option<i64>) -> Result<usize> {
    let Source::File(path) = &song.source else { return Ok(0) };
    if !path.is_absolute() {
        return Ok(0);
    }
    Ok(db.execute("INSERT INTO local_songs(seq,identity,song) VALUES(?1,?2,?3) ON CONFLICT(identity) DO NOTHING", params![seq, song.key(), serde_json::to_string(song)?])?)
}
/// Once per library: the songs of this computer were those in any list, now they have a place of their own.
fn gather_local(db: &Connection) -> Result<()> {
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? >= 3 {
        return Ok(());
    }
    let tx = change(db)?;
    let songs: Vec<String> = tx
        .prepare("SELECT song,min(seq) FROM tracks WHERE album NOT IN (?1,?2) AND identity LIKE 'path:%' GROUP BY identity ORDER BY 2")?
        .query_map(params![HISTORY, QUEUE], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for song in songs.iter().filter_map(|s| serde_json::from_str::<Song>(s).ok()) {
        keep_local(&tx, &song, None)?;
    }
    tx.pragma_update(None, "user_version", 3)?;
    tx.commit()?;
    Ok(())
}
/// Once per library: earlier versions kept every id of a song in the lists that should have it once.
fn join_doubles(db: &Connection) -> Result<()> {
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? >= 2 {
        return Ok(());
    }
    let tx = change(db)?;
    for id in ONCE {
        for mut rows in same_songs(&tx, id)?.into_values() {
            // What stands first on the screen stays. The played songs are shown from the end.
            if id == HISTORY {
                rows.reverse();
            }
            for (seq, _) in &rows[1..] {
                tx.execute("DELETE FROM tracks WHERE seq=?1", [seq])?;
            }
        }
    }
    tx.pragma_update(None, "user_version", 2)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn changes_wait_for_each_other() {
        let dir = std::env::temp_dir().join(format!("lx-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.sqlite");
        let songs: Vec<_> = (0..3).map(|i| Song::from_info(json!({"id":format!("wy_{i}"),"name":"a","source":"wy","meta":{}})).unwrap()).collect();
        let db = Store::open(&path).unwrap();
        db.add("default", &songs).unwrap();
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE; INSERT INTO preferences VALUES('a','b');").unwrap();
        std::thread::scope(|s| {
            let waits = s.spawn(|| {
                // Reading goes on meanwhile.
                let db = Store::open(&path).unwrap();
                assert_eq!(db.lists().unwrap().iter().find(|l| l.id == "default").unwrap().count, 3);
                db.remove("default", &songs[0]).map_err(|e| e.to_string())
            });
            std::thread::sleep(std::time::Duration::from_millis(400));
            other.execute_batch("COMMIT").unwrap();
            waits.join().unwrap().unwrap();
        });
        drop((db, other));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn an_old_library_is_upgraded_in_place() {
        let dir = std::env::temp_dir().join(format!("lx-upgrade-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.sqlite");
        let song = Song::from_info(json!({"id":"wy_1","name":"a","source":"wy","meta":{}})).unwrap();
        let old = Connection::open(&path).unwrap();
        old.execute_batch("PRAGMA foreign_keys=ON;
     CREATE TABLE albums(id TEXT PRIMARY KEY,name TEXT NOT NULL UNIQUE);
     CREATE TABLE tracks(seq INTEGER PRIMARY KEY,album TEXT REFERENCES albums(id) ON DELETE CASCADE,
       identity TEXT NOT NULL, song TEXT NOT NULL, UNIQUE(album,identity));
     INSERT INTO albums VALUES('favorites','我喜欢'),('history','最近播放'),('queue','待播清单'),('user-AB','试听列表');").unwrap();
        let text = serde_json::to_string(&song).unwrap();
        old.execute("INSERT INTO tracks(album,identity,song) VALUES('user-AB','id:wy_1',?1)", [text]).unwrap();
        drop(old);
        for _ in 0..2 {
            let db = Store::open(&path).unwrap();
            let lists: Vec<_> = db.lists().unwrap().into_iter().map(|l| (l.id, l.count)).collect();
            assert_eq!(lists, [("favorites".into(), 0), ("default".into(), 0), ("history".into(), 0), ("queue".into(), 0), ("user-AB".into(), 1)]);
            db.delete("user-none").unwrap();
        }
        let db = Store::open(&path).unwrap();
        db.delete("user-AB").unwrap();
        assert_eq!(db.0.query_row("SELECT count(*) FROM tracks", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn old_song_ids_become_the_common_ones() {
        let dir = std::env::temp_dir().join(format!("lx-ids-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.sqlite");
        let song = |id: &str, source: &str, meta: Value| Song::from_info(json!({"id":id,"name":"a","source":source,"meta":meta})).unwrap();
        let db = Store::open(&path).unwrap();
        db.place(LOVE, &[
            song("kg_1_AB", "kg", json!({"songId":1})),
            song("1_AB", "kg", json!({"songId":1})),
            song("mg_600", "mg", json!({"songId":"7","copyrightId":"600"})),
            song("tx_mid", "tx", json!({"songId":42})),
            song("wy_5", "wy", json!({"songId":5})),
        ], false).unwrap();
        db.0.pragma_update(None, "user_version", 0).unwrap();
        drop(db);
        let db = Store::open(&path).unwrap();
        let all = db.entries(LOVE).unwrap();
        let ids: Vec<_> = all.iter().map(|e| track_id(&e.2).to_owned()).collect();
        assert_eq!(ids.len(), 4);
        assert!(["1_AB", "mg_7", "tx_mid", "wy_5"].iter().all(|id| ids.iter().any(|x| x == id)));
        let tx = &all.iter().find(|e| e.1.key() == "id:tx_mid").unwrap().2;
        assert_eq!((&tx["meta"]["songId"], &tx["meta"]["id"]), (&json!("mid"), &json!(42)));
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn new_songs_go_first_and_the_queue_can_be_jumped() {
        let db = Store::open(Path::new(":memory:")).unwrap();
        let song = |n: u32| Song::from_info(json!({"id":format!("wy_{n}"),"name":"a","source":"wy","meta":{"songId":n}})).unwrap();
        let ids = |list: &str| db.entries(list).unwrap().iter().map(|e| track_id(&e.2)[3..].parse::<u32>().unwrap()).collect::<Vec<_>>();
        db.add(TRIAL, &[song(1), song(2)]).unwrap();
        db.add(TRIAL, &[song(3), song(2), song(4)]).unwrap();
        assert_eq!(ids(TRIAL), [3, 4, 1, 2]);
        db.set("add_first", "false").unwrap();
        db.add(TRIAL, &[song(5)]).unwrap();
        assert_eq!(ids(TRIAL), [3, 4, 1, 2, 5]);
        let before = (revision(), queue_revision());
        db.add(QUEUE, &[song(1), song(2), song(3)]).unwrap();
        db.place(QUEUE, &[song(3), song(9)], true).unwrap();
        assert_eq!(ids(QUEUE), [3, 9, 1, 2]);
        assert!(queue_revision() > before.1);
        let id = db.collect(" 旅行 ", "wy", "77", &[song(1), song(2)]).unwrap();
        assert_eq!(id, "wy_14ff204d04fd0b9eeb326e419212b8e6");
        assert_eq!(db.collected("wy", "77").unwrap().unwrap(), (id.clone(), "旅行".into()));
        assert_eq!(ids(&id), [1, 2]);
        assert_eq!(db.remove_keys(&id, &["id:wy_1".into()]).unwrap(), 1);
        assert_eq!(ids(&id), [2]);
    }
    #[test]
    fn one_song_of_a_platform_is_there_once() {
        let db = Store::open(Path::new(":memory:")).unwrap();
        let song = |id: &str, name: &str, singer: &str| Song::from_info(json!({"id":id,"name":name,"singer":singer,"source":&id[..2],"meta":{"songId":&id[3..]}})).unwrap();
        let ids = |list: &str| db.entries(list).unwrap().iter().map(|e| track_id(&e.2).to_string()).collect::<Vec<_>>();
        let (first, second) = (song("kg_1", "折枝花满衣", "泽典"), song("kg_2", "折枝花满衣 ", "泽典"));
        let rest = [song("tx_1", "折枝花满衣", "泽典"), song("kg_3", "折枝花满衣 (Live)", "泽典"), song("kg_4", "折枝花满衣", "别人")];
        db.set("add_first", "false").unwrap();
        // Other platforms, versions and singers are other songs. The newer entry takes the place of the earlier one.
        assert_eq!(db.add(TRIAL, &[&[first.clone()], &rest[..]].concat()).unwrap(), 4);
        let before = revision();
        assert_eq!(db.add(TRIAL, std::slice::from_ref(&second)).unwrap(), 0);
        assert!(revision() > before);
        assert_eq!(ids(TRIAL), ["kg_2", "tx_1", "kg_3", "kg_4"]);
        assert_eq!(db.add(TRIAL, std::slice::from_ref(&second)).unwrap(), 0);
        assert_eq!(db.keys(TRIAL, "").unwrap().len(), 4);
        for s in [&first, &rest[0], &second, &rest[0]] {
            db.add(HISTORY, std::slice::from_ref(s)).unwrap();
        }
        assert_eq!(db.keys(HISTORY, "").unwrap(), ["id:tx_1", "id:kg_2"]);
        // Without a singer nobody knows whether it is the same.
        assert_eq!(db.add(TRIAL, &[song("kg_8", "无题", ""), song("kg_9", "无题", "")]).unwrap(), 2);
        db.remove_keys(TRIAL, &["id:kg_8".into(), "id:kg_9".into()]).unwrap();
        // In the lists somebody makes, both may stay.
        assert_eq!(db.add(LOVE, &[first.clone(), second.clone()]).unwrap(), 2);
        // A library of an earlier version.
        for (list, s) in [(TRIAL, &first), (HISTORY, &first), (HISTORY, &rest[1])] {
            db.0.execute("INSERT INTO tracks(album,identity,song) VALUES(?1,?2,?3)", params![list, s.key(), serde_json::to_string(s).unwrap()]).unwrap();
        }
        db.0.pragma_update(None, "user_version", 1).unwrap();
        join_doubles(&db.0).unwrap();
        assert_eq!(ids(TRIAL), ["kg_2", "tx_1", "kg_3", "kg_4"]);
        assert_eq!(db.keys(HISTORY, "").unwrap(), ["id:kg_3", "id:kg_1", "id:tx_1"]);
        assert_eq!(db.keys(LOVE, "").unwrap().len(), 2);
    }
    #[test]
    fn shared_lists_round_trip() {
        let db = Store::open(Path::new(":memory:")).unwrap();
        let mine = Song::from_info(json!({"id":"wy_1","name":"a","source":"wy","meta":{"songId":1}})).unwrap();
        db.add(LOVE, std::slice::from_ref(&mine)).unwrap();
        db.add(QUEUE, std::slice::from_ref(&mine)).unwrap();
        db.name(None, "旅行").unwrap();
        assert!(db.name(None, "旅行").is_err());
        let old = db.shared().unwrap();
        assert_eq!((old.trial.len(), old.love.len(), old.user.len()), (0, 1, 1));
        // Same names, a phone path, two entries for one file, unknown fields.
        let new = Lists::from_value(&json!({
            "defaultList":[{"id":"local_1","name":"x","singer":"","source":"local","interval":null,"meta":{"filePath":"/storage/emulated/0/x.mp3","songId":"1"}}],
            "loveList":[
                {"id":"p1","name":"x","singer":"","source":"local","interval":null,"meta":{"filePath":"C:\\a.mp3","songId":"1","albumName":""}},
                {"id":"p2","name":"x","singer":"","source":"local","interval":null,"meta":{"filePath":"C:\\a.mp3","songId":"1","albumName":""}},
                {"id":"tx_2","singer":"","source":"tx","meta":{}}],
            "userList":[
                {"id":"userlist_1","name":"旅行","source":"wy","sourceListId":"9","locationUpdateTime":5,"list":[{"id":"wy_1","name":"a","source":"wy","meta":{"songId":1}}]},
                {"id":"userlist_2","name":"旅行","locationUpdateTime":null,"list":[]}]
        }));
        let lock = writing();
        let before = revision();
        db.share(&old, &new, &lock).unwrap();
        assert!(revision() > before);
        assert_eq!(db.shared().unwrap(), new);
        assert_eq!(db.shared().unwrap().digest(), new.digest());
        assert_eq!(db.keys(QUEUE, "").unwrap().len(), 1);
        db.share(&new, &old, &lock).unwrap();
        assert_eq!(db.shared().unwrap(), old);
    }
}
