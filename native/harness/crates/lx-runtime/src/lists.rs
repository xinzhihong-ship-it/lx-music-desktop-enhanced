//! Work on whole lists: order, doubles, moving songs, and lists that follow a playlist of a platform.
use crate::{
    catalog,
    library::{Song, Source},
    store::{is_system, writing, Store, HISTORY, QUEUE},
    Result,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Where a list came from, in the words of the original: `sourceListId` is the id of a playlist, an
/// address, or `board__` and the id of a chart.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    pub source: String,
    pub id: String,
}
impl Origin {
    pub fn playlist(source: &str, id: u64) -> Self {
        let id = match source {
            "kg" => format!("id_{id}"),
            "kw" => format!("digest-8__{id}"),
            _ => id.to_string(),
        };
        Self { source: source.into(), id }
    }
    pub fn chart(source: &str, id: u64) -> Self {
        Self { source: source.into(), id: format!("board__{source}__{id}") }
    }
    fn read(info: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(info).ok()?;
        let text = |key: &str| v[key].as_str().map(str::to_owned).or_else(|| v[key].as_u64().map(|n| n.to_string())).filter(|s| !s.is_empty());
        Some(Self { source: text("source")?, id: text("sourceListId")? })
    }
    fn board(&self) -> Option<u64> {
        self.id.strip_prefix("board__")?.rsplit("__").next()?.parse().ok()
    }
    /// The songs it has now. Blocks.
    pub fn songs(&self) -> Result<Vec<Song>> {
        let songs = match self.board() {
            Some(id) => catalog::board_songs(&self.source, id)?,
            None => catalog::open_shared(&self.source, &self.id)?.songs,
        };
        if songs.is_empty() {
            return Err("平台没有返回歌曲".into());
        }
        Ok(songs)
    }
    /// Its page in a browser.
    pub fn page(&self) -> Option<String> {
        if let Some(id) = self.board() {
            return match self.source.as_str() {
                "wy" => Some(format!("https://music.163.com/#/discover/toplist?id={id}")),
                "tx" => Some(format!("https://y.qq.com/n/ryqq/toplist/{id}")),
                "kg" => Some(format!("https://www.kugou.com/yy/rank/home/1-{id}.html")),
                _ => None,
            };
        }
        if self.id.starts_with("https://") || self.id.starts_with("http://") {
            return Some(self.id.clone());
        }
        let id = plain(&self.id);
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        match self.source.as_str() {
            "wy" => Some(format!("https://music.163.com/#/playlist?id={id}")),
            "tx" => Some(format!("https://y.qq.com/n/ryqq/playlist/{id}")),
            "kg" => self.id.starts_with("id_").then(|| format!("https://www.kugou.com/yy/special/single/{id}.html")),
            "kw" => Some(format!("https://www.kuwo.cn/playlist_detail/{id}")),
            "mg" => Some(format!("https://music.migu.cn/v3/music/playlist/{id}")),
            "qs" => Some(format!("https://music.douyin.com/qishui/share/playlist?playlist_id={id}")),
            _ => None,
        }
    }
}
/// The page of a song on its platform.
pub fn song_page(info: &Value) -> Option<String> {
    let meta = &info["meta"];
    let word = |v: &Value| v.as_str().map(str::to_owned).or_else(|| v.as_u64().map(|n| n.to_string())).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()));
    let (base, id) = match info["source"].as_str()? {
        "wy" => ("https://music.163.com/#/song?id=", word(&meta["songId"])?),
        "tx" => ("https://y.qq.com/n/ryqq/songDetail/", word(&meta["songId"])?),
        "kw" => ("https://www.kuwo.cn/play_detail/", word(&meta["songId"])?),
        "mg" => ("https://music.migu.cn/v3/music/song/", word(&meta["copyrightId"])?),
        "qs" => ("https://music.douyin.com/qishui/share/track?track_id=", word(&meta["songId"])?),
        "bili" => ("https://www.bilibili.com/video/", info["id"].as_str()?.split('_').find(|p| p.starts_with("BV")).map(|p| p.to_owned()).filter(|p| word(&json!(p)).is_some())?),
        "kg" => {
            let album = word(&meta["albumId"]).map(|a| format!("&album_id={a}")).unwrap_or_default();
            ("https://www.kugou.com/song/#hash=", word(&meta["hash"])? + &album)
        }
        _ => return None,
    };
    Some(format!("{base}{id}"))
}
/// The number behind the marks of Kuwo and Kugou. A bare number of Kugou is a code, which is something else.
fn plain(id: &str) -> &str {
    id.strip_prefix("digest-").and_then(|s| s.split_once("__")).map(|s| s.1).or_else(|| id.strip_prefix("id_")).unwrap_or(id)
}
pub(crate) fn same_origin(source: &str, a: &str, b: &str) -> bool {
    a == b || source == "kw" && plain(a) == plain(b)
}

/// What this computer alone remembers of a list that follows a platform.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    /// Read again at once and at every start.
    #[serde(default)]
    pub auto: bool,
    /// Seconds since 1970.
    #[serde(default)]
    pub updated: u64,
    /// Grows whenever songs are taken out. What a platform was asked for before that is not written any more.
    #[serde(default)]
    pub cut: u64,
    /// Songs that other devices took out while `auto` was on. Whether somebody or the platform did, only the platform can tell.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}
/// A song that was in a list, and where.
#[derive(Clone, Debug)]
struct Gone {
    list: String,
    seq: i64,
    key: String,
    song: String,
    info: Option<String>,
}
/// A consistent preview. The database row numbers bind each song to the
/// precise memberships shown to the user, even for two lists of the same name.
#[derive(Debug)]
pub struct LocalRemoval {
    pub confirmation: String,
    pub impact: LocalImpact,
}

#[derive(Debug, PartialEq)]
pub struct LocalImpact {
    pub lists: Vec<crate::library::List>,
    // Detect remove/re-add with a reused row number. Only track the
    // high-churn queue and history revisions when affected.
    versions: (u64, Option<u64>, Option<u64>),
    rows: Vec<(String, i64, Vec<(String, i64)>)>,
}

pub const REMOVAL_CHANGED: &str = "歌单已变化，未移除歌曲。请重新选择。";

/// What was taken out at once, for `Store::put_back`.
#[derive(Clone, Debug, Default)]
pub struct Taken {
    songs: Vec<Gone>,
    local: Vec<(i64, String, String)>,
    followed: Vec<String>,
    list: Option<(String, String, i64, String)>,
}
impl Taken {
    /// A pending restore must follow a successful relocation, including rows
    /// from a deleted album or a local file imported again before undo.
    pub fn relocated(&mut self, changed: &HashMap<&str, &Song>) {
        let update = |key: &mut String, text: &mut String| {
            let Some(song) = changed.get(key.as_str()) else { return false };
            // moved_files has already serialized this exact Song successfully.
            *text = serde_json::to_string(song).expect("committed song");
            *key = song.key();
            true
        };
        for row in &mut self.songs {
            if update(&mut row.key, &mut row.song) {
                row.info = None;
            }
        }
        for (_, key, text) in &mut self.local {
            update(key, text);
        }
    }
    /// Entries, or files when those went from everywhere.
    pub fn count(&self) -> usize {
        if self.local.is_empty() { self.songs.len() } else { self.local.len() }
    }
    pub fn from_local(&self) -> bool {
        !self.local.is_empty()
    }
    /// A list followed its platform until now.
    pub fn stopped(&self) -> bool {
        !self.followed.is_empty()
    }
    pub fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.local.is_empty() && self.list.is_none()
    }
}
/// What became of the songs a platform sent, see `Store::refresh`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refreshed {
    Done,
    /// The list has changed since the platform was asked. Nothing was written.
    Stale,
    /// The user took songs out on another device, so the list follows no longer. Nothing was written.
    Stopped,
}
const FOLLOWS: &str = "list_updates";

#[derive(Clone, Debug)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub count: usize,
    pub origin: Option<Origin>,
    /// Its picture stands for the list.
    pub first: Option<Song>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    Name,
    Artist,
    Album,
    Duration,
    Platform,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Up,
    Down,
    Random,
}

struct Row {
    key: String,
    song: String,
    info: Option<String>,
}

impl Store {
    pub fn details(&self) -> Result<Vec<Info>> {
        let mut stmt = self.0.prepare("SELECT id,name,(SELECT count(*) FROM tracks WHERE album=id),info,
             (SELECT song FROM tracks WHERE album=id ORDER BY seq LIMIT 1) FROM albums ORDER BY position,rowid")?;
        let rows = stmt.query_map([], |r| {
            Ok(Info { id: r.get(0)?, name: r.get(1)?, count: r.get(2)?, origin: Origin::read(&r.get::<_, String>(3)?),
                first: r.get::<_, Option<String>>(4)?.and_then(|t| serde_json::from_str(&t).ok()) })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn origin(&self, id: &str) -> Result<Option<Origin>> {
        let info: Option<String> = self.0.query_row("SELECT info FROM albums WHERE id=?1", [id], |r| r.get(0)).optional()?;
        Ok(info.and_then(|i| Origin::read(&i)))
    }
    pub fn follows(&self) -> HashMap<String, Follow> {
        self.get(FOLLOWS).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn set_follow(&self, id: &str, change: impl FnOnce(&mut Follow)) -> Result<()> {
        let _lock = writing();
        let tx = self.change()?;
        self.note(id, change)?;
        tx.commit()?;
        Ok(())
    }
    /// For callers that already hold the writer lock and have begun a change.
    fn note(&self, id: &str, change: impl FnOnce(&mut Follow)) -> Result<()> {
        let mut all = self.follows();
        change(all.entry(id.into()).or_default());
        // Lists that are gone take their note with them.
        let known: HashSet<String> = self.lists()?.into_iter().map(|l| l.id).collect();
        all.retain(|id, _| known.contains(id));
        self.set(FOLLOWS, &serde_json::to_string(&all)?)
    }
    /// What the user takes out of a list: these songs, or all of them. A list from a platform follows it no longer,
    /// or they would come back. Returns how many went, and whether it did follow until now.
    pub fn take_out(&self, id: &str, keys: Option<&[String]>) -> Result<(usize, bool)> {
        self.take(id, keys).map(|t| (t.count(), t.stopped()))
    }
    /// Like `take_out`, and returns what `put_back` needs.
    pub fn take(&self, id: &str, keys: Option<&[String]>) -> Result<Taken> {
        let lock = writing();
        let tx = self.change()?;
        let mut taken = Taken::default();
        self.take_from(&tx, id, keys, &mut taken)?;
        tx.commit()?;
        if taken.count() > 0 || taken.stopped() {
            lock.touched(id);
        }
        Ok(taken)
    }
    /// The question and the final check both read a single SQLite snapshot.
    pub fn local_removal(&self, keys: &[String]) -> Result<LocalRemoval> {
        let _guard = writing();
        let tx = self.0.unchecked_transaction()?;
        let impact = self.removal_rows(&tx, keys)?;
        let confirmation = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        tx.commit()?;
        Ok(LocalRemoval { confirmation, impact })
    }

    fn removal_rows(&self, tx: &Connection, keys: &[String]) -> Result<LocalImpact> {
        if keys.is_empty() {
            return Err("请指定要移除的歌曲".into());
        }
        let mut present = tx.prepare_cached("SELECT seq,song FROM local_songs WHERE identity=?1")?;
        let mut places = tx.prepare_cached("SELECT album,seq FROM tracks WHERE identity=?1 ORDER BY album")?;
        let mut rows = Vec::with_capacity(keys.len());
        let mut affected = HashSet::new();
        for key in keys {
            let entry = present.query_row([key], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).optional()?;
            let Some((seq, text)) = entry else { return Err("歌曲已不在本地音乐中，请重新选择".into()) };
            if !serde_json::from_str::<Song>(&text).is_ok_and(|s| s.key() == *key && matches!(s.source, Source::File(p) if p.is_absolute())) {
                return Err("歌曲已不在本地音乐中，请重新选择".into());
            }
            let memberships = places.query_map([key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            affected.extend(memberships.iter().map(|(id, _)| id.clone()));
            rows.push((key.clone(), seq, memberships));
        }
        rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let lists = self.lists()?.into_iter().filter(|l| affected.contains(&l.id)).collect();
        let versions = (
            crate::store::revision(),
            affected.contains(QUEUE).then(crate::store::queue_revision),
            affected.contains(HISTORY).then(crate::store::history_revision),
        );
        Ok(LocalImpact { lists, rows, versions })
    }

    /// Recheck after BEGIN IMMEDIATE. No writer can insert a membership
    /// between this check and the last deletion, including a sync worker.
    pub fn take_local(&self, keys: &[String], approved: &LocalRemoval) -> Result<Taken> {
        let lock = writing();
        let tx = self.change()?;
        let plan = self.removal_rows(&tx, keys)?;
        if plan != approved.impact {
            return Err(REMOVAL_CHANGED.into());
        }
        let mut taken = Taken::default();
        for key in keys {
            let row = tx.query_row("DELETE FROM local_songs WHERE identity=?1 RETURNING seq,song", [key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            taken.local.extend(row.map(|(seq, song): (i64, String)| (seq, key.clone(), song)));
        }
        for list in plan.lists {
            self.take_from(&tx, &list.id, Some(keys), &mut taken)?;
        }
        tx.commit()?;
        for (_, _, json) in &taken.local {
            if let Ok(Song { source: Source::File(path), .. }) = serde_json::from_str(json) {
                crate::missing::note(&path, false);
            }
        }
        lock.changed();
        for id in [QUEUE, HISTORY] {
            if taken.songs.iter().any(|row| row.list == id) {
                lock.touched(id);
            }
        }
        Ok(taken)
    }
    fn take_from(&self, tx: &Connection, id: &str, keys: Option<&[String]>, taken: &mut Taken) -> Result<()> {
        let row = |r: &rusqlite::Row| Ok(Gone { list: id.into(), seq: r.get(0)?, key: r.get(1)?, song: r.get(2)?, info: r.get(3)? });
        let before = taken.songs.len();
        match keys {
            None => taken.songs.extend(tx.prepare("DELETE FROM tracks WHERE album=?1 RETURNING seq,identity,song,info")?.query_map([id], row)?.collect::<rusqlite::Result<Vec<_>>>()?),
            Some(keys) => {
                let mut stmt = tx.prepare_cached("DELETE FROM tracks WHERE album=?1 AND identity=?2 RETURNING seq,identity,song,info")?;
                for key in keys {
                    taken.songs.extend(stmt.query_map([id, key], row)?.collect::<rusqlite::Result<Vec<_>>>()?);
                }
            }
        }
        if (taken.songs.len() > before || keys.is_none()) && self.origin(id)?.is_some() {
            self.note(id, |f| {
                if std::mem::take(&mut f.auto) {
                    taken.followed.push(id.into());
                }
                f.cut += 1;
                f.removed.clear();
            })?;
        }
        Ok(())
    }
    /// Deletes a list of the user, and returns what `put_back` needs.
    pub fn take_list(&self, id: &str) -> Result<Taken> {
        if is_system(id) {
            return Err("系统歌单不能删除".into());
        }
        let lock = writing();
        let tx = self.change()?;
        let mut taken = Taken::default();
        taken.list = tx.query_row("SELECT id,name,position,info FROM albums WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?;
        self.take_from(&tx, id, None, &mut taken)?;
        tx.execute("DELETE FROM albums WHERE id=?1", [id])?;
        tx.commit()?;
        lock.changed();
        Ok(taken)
    }
    /// Undoes `take`, `take_local` and `take_list`. What was added again meanwhile stays as it is.
    pub fn put_back(&self, taken: &Taken) -> Result<()> {
        // Unlikes and playlist removals have only track rows. Their files
        // can have been imported again under another name before undo.
        let keys = taken.local.iter().map(|(_, key, _)| key.as_str())
            .chain(taken.songs.iter().map(|row| row.key.as_str()));
        let paths = crate::library::RestorePaths::prepare(&self.0, keys)?;
        let lock = writing();
        let tx = self.change()?;
        paths.validate(&tx)?;
        if let Some((id, name, position, info)) = &taken.list {
            tx.execute("INSERT OR IGNORE INTO albums(id,name,position,info) VALUES(?1,?2,?3,?4)", params![id, name, position, info])?;
        }
        for (seq, key, song) in &taken.local {
            let free = tx.query_row("SELECT 1 FROM local_songs WHERE seq=?1", [seq], |_| Ok(())).optional()?.is_none();
            tx.execute("INSERT INTO local_songs(seq,identity,song) VALUES(?1,?2,?3) ON CONFLICT(identity) DO NOTHING", params![free.then_some(seq), key, song])?;
        }
        let mut albums = HashSet::new();
        let (mut queue_changed, mut history_changed) = (false, false);
        for g in &taken.songs {
            if albums.insert(&g.list) && !tx.prepare_cached("SELECT 1 FROM albums WHERE id=?1")?.exists([&g.list])? {
                return Err("歌单已不存在，无法撤销".into());
            }
            // Its number may belong to a song that came later. Then it was the last one, and goes to the end again.
            let free = tx.query_row("SELECT 1 FROM tracks WHERE seq=?1", [g.seq], |_| Ok(())).optional()?.is_none();
            let inserted = tx.execute(
                "INSERT INTO tracks(seq,album,identity,song,info) SELECT ?1,?2,?3,?4,?5 WHERE EXISTS(SELECT 1 FROM albums WHERE id=?2) ON CONFLICT(album,identity) DO NOTHING",
                params![free.then_some(g.seq), g.list, g.key, g.song, g.info],
            )?;
            if inserted != 0 {
                queue_changed |= g.list == QUEUE;
                history_changed |= g.list == HISTORY;
            }
        }
        for id in &taken.followed {
            self.note(id, |f| f.auto = true)?;
        }
        tx.commit()?;
        lock.changed();
        if queue_changed { lock.touched(QUEUE); }
        if history_changed { lock.touched(HISTORY); }
        Ok(())
    }
    /// A file lies elsewhere now: every list, and the songs of this computer, name the new place.
    pub fn moved_files(&self, moved: &[(String, Song)]) -> Result<()> {
        self.moved_files_with_paths(moved, Default::default())
    }

    pub fn moved_files_with_paths(&self, moved: &[(String, Song)], mut paths: crate::library::RelocationPaths) -> Result<()> {
        paths.prepare(&self.0, moved)?;
        let lock = writing();
        let tx = self.change()?;
        paths.validate(&tx, moved)?;
        let mut sources = HashSet::new();
        for (old, song) in moved {
            if !matches!(&song.source, Source::File(path) if path.is_absolute()) || !sources.insert(old) {
                return Err("重新定位的文件不正确，请重新选择".into());
            }
            if !tx.prepare_cached("SELECT 1 FROM local_songs WHERE identity=?1")?.exists([old])? {
                return Err("歌曲已不在本地音乐中，请重新选择".into());
            }
        }
        for (old, song) in moved {
            let (key, text) = (song.key(), serde_json::to_string(song)?);
            if *old == key { continue; }
            tx.execute("UPDATE local_songs SET identity=?2,song=?3 WHERE identity=?1", params![old, key, text])?;
            tx.execute("UPDATE tracks SET identity=?2,song=?3,info=NULL WHERE identity=?1", params![old, key, text])?;
            for table in ["lyrics", "lyric_choices"] {
                tx.execute(&format!("UPDATE {table} SET key=?2 WHERE key=?1"), params![old, key])
                    .map_err(|_| "目标文件的歌词已有记录，未改动曲库")?;
            }
        }
        tx.commit()?;
        lock.changed();
        lock.touched(QUEUE);
        lock.touched(HISTORY);
        Ok(())
    }
    /// Another device sent this list without these songs. The caller has begun the change.
    pub(crate) fn lost_elsewhere(&self, id: &str, keys: Vec<String>) -> Result<()> {
        if keys.is_empty() || self.origin(id)?.is_none() {
            return Ok(());
        }
        self.note(id, |f| {
            f.cut += 1;
            if f.auto {
                let new: Vec<String> = keys.into_iter().filter(|k| !f.removed.contains(k)).collect();
                f.removed.extend(new);
            }
        })
    }

    fn rows(&self, id: &str) -> Result<Vec<Row>> {
        let mut stmt = self.0.prepare("SELECT identity,song,info FROM tracks WHERE album=?1 ORDER BY seq")?;
        let rows = stmt.query_map([id], |r| Ok(Row { key: r.get(0)?, song: r.get(1)?, info: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// Puts the songs of a list into the order given by `arrange`. A list from a platform follows it no longer, or its
    /// order would come back. Returns whether it did follow until now.
    fn rearrange(&self, id: &str, arrange: impl FnOnce(Vec<Row>) -> Result<Vec<Row>>) -> Result<bool> {
        if id == HISTORY {
            return Err("最近播放按时间排列，不能更改顺序".into());
        }
        let lock = writing();
        let tx = self.change()?;
        let places = tx
            .prepare("SELECT seq FROM tracks WHERE album=?1 ORDER BY seq")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        let old = self.rows(id)?;
        let before: Vec<String> = old.iter().map(|r| r.key.clone()).collect();
        let rows = arrange(old)?;
        debug_assert_eq!(rows.len(), places.len());
        if rows.iter().map(|r| &r.key).eq(&before) {
            return Ok(false);
        }
        tx.execute("DELETE FROM tracks WHERE album=?1", [id])?;
        let mut stmt = tx.prepare("INSERT INTO tracks(seq,album,identity,song,info) VALUES(?1,?2,?3,?4,?5)")?;
        for (seq, row) in places.iter().zip(rows) {
            stmt.execute(params![seq, id, row.key, row.song, row.info])?;
        }
        drop(stmt);
        let mut stopped = false;
        if self.origin(id)?.is_some() {
            self.note(id, |f| {
                stopped = std::mem::take(&mut f.auto);
                f.cut += 1;
                f.removed.clear();
            })?;
        }
        tx.commit()?;
        lock.touched(id);
        Ok(stopped)
    }
    /// Takes the songs out in the order given and puts them back where `find` says, given the others.
    fn put(&self, id: &str, keys: &[String], find: impl FnOnce(&[Row]) -> Result<usize>) -> Result<bool> {
        self.rearrange(id, |rows| {
            let places: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
            let mut wanted: Vec<Option<Row>> = keys.iter().map(|_| None).collect();
            let mut rest = Vec::with_capacity(rows.len());
            for row in rows {
                match places.get(row.key.as_str()) {
                    Some(i) => wanted[*i] = Some(row),
                    None => rest.push(row),
                }
            }
            let at = find(&rest)?;
            rest.splice(at..at, wanted.into_iter().flatten());
            Ok(rest)
        })
    }
    /// The songs take the place `position`, counted from 0, in the order given. Returns what `rearrange` does.
    pub fn put_at(&self, id: &str, keys: &[String], position: usize) -> Result<bool> {
        self.put(id, keys, |rest| Ok(position.min(rest.len())))
    }
    /// The same, right before or after the song `other`.
    pub fn put_beside(&self, id: &str, keys: &[String], other: &str, after: bool) -> Result<bool> {
        self.put(id, keys, |rest| {
            let at = rest.iter().position(|r| r.key == other).ok_or("旁边的那首歌已不在这个歌单里，顺序没有改变")?;
            Ok(at + usize::from(after))
        })
    }
    pub fn sort(&self, id: &str, by: By, order: Order) -> Result<bool> {
        self.rearrange(id, |rows| {
            let songs = rows.iter().map(|r| serde_json::from_str::<Song>(&r.song)).collect::<std::result::Result<Vec<_>, _>>()?;
            let mut slots: Vec<_> = rows.into_iter().map(Some).collect();
            Ok(sorted(&songs, by, order).into_iter().filter_map(|i| slots[i].take()).collect())
        })
    }
    /// Out of one list, into another. Returns how many were new there.
    /// The second is that of `take_out`.
    pub fn move_songs(&self, from: &str, to: &str, keys: &[String]) -> Result<(usize, bool)> {
        if from == to {
            return Ok((0, false));
        }
        let songs = self.fetch(from, keys.iter())?;
        let added = self.add(to, &songs)?;
        Ok((added, self.take_out(from, Some(keys))?.1))
    }
    /// The songs of a list become those its platform sent, unless somebody took songs out since `cut` was read.
    /// `auto`: the user did not ask for just this, so it counts only while the list follows its platform.
    /// What is known of the qualities of a song stays when the new entry lacks it.
    pub fn refresh(&self, id: &str, songs: &[Song], cut: u64, auto: bool) -> Result<Refreshed> {
        let lock = writing();
        let tx = self.change()?;
        if !self.known(id) {
            return Err("歌单已删除".into());
        }
        let now = self.follows().remove(id).unwrap_or_default();
        if now.cut != cut || auto && !now.auto {
            return Ok(Refreshed::Stale);
        }
        if auto && !now.removed.is_empty() {
            let here: HashSet<String> = self.keys(id, "")?.into_iter().collect();
            let sent: HashSet<String> = songs.iter().map(Song::key).collect();
            // The platform still has it, so it was the user who took it out.
            if now.removed.iter().any(|k| sent.contains(k) && !here.contains(k)) {
                self.note(id, |f| {
                    f.auto = false;
                    f.removed.clear();
                })?;
                tx.commit()?;
                return Ok(Refreshed::Stopped);
            }
        }
        let old: HashMap<String, Row> = self.rows(id)?.into_iter().map(|r| (r.key.clone(), r)).collect();
        tx.execute("DELETE FROM tracks WHERE album=?1", [id])?;
        let mut stmt = tx.prepare("INSERT OR IGNORE INTO tracks(album,identity,song) VALUES(?1,?2,?3)")?;
        for song in songs {
            let (mut song, key) = (song.clone(), song.key());
            if let (Source::Online(new), Some(old)) = (&mut song.source, old.get(&key)) {
                if new["meta"]["_qualitys"].as_object().is_none_or(|q| q.is_empty()) {
                    if let Ok(Song { source: Source::Online(old), .. }) = serde_json::from_str(&old.song) {
                        for key in ["qualitys", "_qualitys"] {
                            if !old["meta"][key].is_null() {
                                new["meta"][key] = old["meta"][key].clone();
                            }
                        }
                    }
                }
            }
            stmt.execute(params![id, key, serde_json::to_string(&song)?])?;
        }
        drop(stmt);
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.note(id, |f| {
            f.updated = time;
            f.removed.clear();
        })?;
        tx.commit()?;
        lock.touched(id);
        Ok(Refreshed::Done)
    }
    /// Moves a list of the user among the others, counted from 0.
    pub fn arrange(&self, id: &str, position: usize) -> Result<()> {
        if is_system(id) {
            return Err("系统歌单不能移动".into());
        }
        let lock = writing();
        let mut own: Vec<String> = self.lists()?.into_iter().map(|l| l.id).filter(|l| !is_system(l)).collect();
        let at = own.iter().position(|l| l == id).ok_or("没有这个歌单")?;
        let list = own.remove(at);
        own.insert(position.min(own.len()), list);
        let tx = self.change()?;
        for (i, id) in own.iter().enumerate() {
            tx.execute("UPDATE albums SET position=?1 WHERE id=?2", params![i as i64, id])?;
        }
        tx.commit()?;
        lock.changed();
        Ok(())
    }
    pub fn known(&self, id: &str) -> bool {
        self.0.query_row("SELECT 1 FROM albums WHERE id=?1", [id], |_| Ok(())).is_ok()
    }
}

/// `sourceListId` and `source` in the form lists keep them.
pub(crate) fn info_of(origin: &Origin) -> Value {
    json!({ "source": origin.source, "sourceListId": origin.id, "locationUpdateTime": null })
}

fn seconds(song: &Song) -> Option<u32> {
    if song.length.is_empty() {
        return None;
    }
    song.length.split(':').try_fold(0u32, |all, part| Some(all * 60 + part.trim().parse::<u32>().ok()?))
}
/// The places of the songs in their new order. Songs without the wanted detail come first, as in the original.
pub fn sorted(songs: &[Song], by: By, order: Order) -> Vec<usize> {
    let mut all: Vec<usize> = (0..songs.len()).collect();
    if order == Order::Random {
        let mut seed = crate::process::random_bytes::<8>().map(u64::from_le_bytes).unwrap_or(0x9e37_79b9_7f4a_7c15) | 1;
        for i in (1..all.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            all.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        return all;
    }
    if by == By::Duration {
        all.sort_by_key(|i| seconds(&songs[*i]));
    } else {
        let source = |s: &Song| match &s.source {
            Source::Online(v) => v["source"].as_str().unwrap_or_default().to_owned(),
            Source::List { local: false, .. } => "lx".into(),
            _ => "local".into(),
        };
        all.sort_by_cached_key(|i| {
            let s = &songs[*i];
            collation(&match by {
                By::Name => s.name.clone(),
                By::Artist => s.artist.clone(),
                By::Album => s.album.clone(),
                _ => source(s),
            })
        });
    }
    if order == Order::Down {
        // Equal ones keep their order either way.
        let same = |a: usize, b: usize| match by {
            By::Duration => seconds(&songs[a]) == seconds(&songs[b]),
            By::Name => songs[a].name == songs[b].name,
            By::Artist => songs[a].artist == songs[b].artist,
            By::Album => songs[a].album == songs[b].album,
            By::Platform => false,
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in all {
            match groups.last_mut() {
                Some(g) if same(g[0], i) => g.push(i),
                _ => groups.push(vec![i]),
            }
        }
        return groups.into_iter().rev().flatten().collect();
    }
    all
}
/// A key that puts Chinese in the order of pinyin and numbers in the order of their value.
#[cfg(windows)]
pub(crate) fn collation(text: &str) -> Vec<u8> {
    use windows_sys::Win32::Globalization::{LCMapStringEx, LCMAP_SORTKEY, NORM_IGNORECASE, NORM_IGNOREWIDTH, SORT_DIGITSASNUMBERS};
    let wide: Vec<u16> = text.encode_utf16().take(256).collect();
    if wide.is_empty() {
        return Vec::new();
    }
    let locale: Vec<u16> = "zh-CN\0".encode_utf16().collect();
    let map = |out: *mut u16, size: i32| unsafe {
        LCMapStringEx(locale.as_ptr(), LCMAP_SORTKEY | NORM_IGNORECASE | NORM_IGNOREWIDTH | SORT_DIGITSASNUMBERS, wide.as_ptr(), wide.len() as i32, out, size, std::ptr::null(), std::ptr::null(), 0)
    };
    // The size of a sort key is in bytes.
    let size = map(std::ptr::null_mut(), 0).max(0) as usize;
    let mut key = vec![0u16; size.div_ceil(2)];
    if size == 0 || map(key.as_mut_ptr(), size as i32) == 0 {
        return text.to_lowercase().into_bytes();
    }
    key.iter().flat_map(|w| w.to_le_bytes()).take(size).collect()
}
#[cfg(not(windows))]
use crate::chinese::table::collation;

/// A name without what people and platforms write in different ways.
fn tidy(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| !c.is_whitespace() && !"'.,，&\"、()（）`~-<>|/[]".contains(*c)).collect()
}
fn singers(song: &Song) -> Vec<String> {
    let mut all: Vec<String> = song.artist.split(['、', '&', ';', '；', '/', ',', '，', '|']).map(tidy).filter(|s| !s.is_empty()).collect();
    all.sort();
    all.dedup();
    all
}
/// The same for every entry of one song on one platform, which often has it under several ids.
/// Another version has another name, such as `(Live)`. Files, and songs whose singer is not known, are always themselves.
pub(crate) fn same_song(song: &Song) -> Option<String> {
    let Source::Online(info) = &song.source else { return None };
    let (name, singers) = (tidy(&song.name), singers(song));
    (!name.is_empty() && !singers.is_empty()).then(|| format!("{}\n{name}\n{}", info["source"].as_str().unwrap_or_default(), singers.join("\n")))
}
/// Songs that seem to be in the list twice, those alike beside each other. `(Live)` and the like do not count.
pub fn doubles(songs: &[Song]) -> Vec<usize> {
    let bare = |name: &str| {
        let (mut out, mut held, mut depth) = (String::new(), String::new(), false);
        for c in name.chars() {
            match c {
                '(' | '（' if !depth => (depth, held) = (true, c.to_string()),
                ')' | '）' if depth => depth = false,
                _ if depth => held.push(c),
                _ => out.push(c),
            }
        }
        if depth { out + &held } else { out }
    };
    let mut groups: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (i, song) in songs.iter().enumerate() {
        let mut name = tidy(&bare(&song.name));
        if name.is_empty() {
            name = tidy(&song.name);
        }
        let mut singers = singers(song);
        if singers.is_empty() {
            singers.push(String::new());
        }
        for singer in singers {
            groups.entry((name.clone(), singer)).or_default().push(i);
        }
    }
    let mut groups: Vec<_> = groups.into_iter().filter(|g| g.1.len() > 1).map(|g| (collation(&g.0 .0), g.0 .1, g.1)).collect();
    groups.sort();
    let mut seen = HashSet::new();
    groups.into_iter().flat_map(|g| g.2).filter(|i| seen.insert(*i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{LOVE, TRIAL};
    use std::path::Path;

    fn song(id: u32, name: &str, artist: &str, length: &str) -> Song {
        Song::from_info(json!({ "id": format!("wy_{id}"), "name": name, "singer": artist, "interval": length, "source": "wy", "meta": { "songId": id, "albumName": "" } })).unwrap()
    }
    fn names(songs: &[Song], order: Vec<usize>) -> Vec<&str> {
        order.into_iter().map(|i| songs[i].name.as_str()).collect()
    }

    #[test]
    fn sorting() {
        let songs = [song(1, "晴天", "周杰伦", "04:29"), song(2, "Track 10", "b", ""), song(3, "爱在西元前", "周杰伦", "03:54"), song(4, "track 9", "a", "1:02:03")];
        assert_eq!(names(&songs, sorted(&songs, By::Duration, Order::Up)), ["Track 10", "爱在西元前", "晴天", "track 9"]);
        assert_eq!(names(&songs, sorted(&songs, By::Duration, Order::Down)), ["track 9", "晴天", "爱在西元前", "Track 10"]);
        assert_eq!(names(&songs, sorted(&songs, By::Name, Order::Up)), ["track 9", "Track 10", "爱在西元前", "晴天"]);
        // The way of the other systems, whatever this one is.
        let mut words = ["周杰伦", "陈奕迅", "ａbc", "Track 10", "track 9", "阿信", "007", "8", "邓紫棋", "(x)"];
        words.sort_by_key(|w| crate::chinese::table::collation(w));
        assert_eq!(words, ["(x)", "007", "8", "ａbc", "track 9", "Track 10", "阿信", "陈奕迅", "邓紫棋", "周杰伦"]);
        // Equal ones stay in order.
        let by = names(&songs, sorted(&songs, By::Artist, Order::Down));
        assert_eq!(by.iter().position(|n| *n == "晴天").unwrap() + 1, by.iter().position(|n| *n == "爱在西元前").unwrap());
        let mut mixed = sorted(&songs, By::Name, Order::Random);
        mixed.sort();
        assert_eq!(mixed, [0, 1, 2, 3]);
    }
    #[test]
    fn doubles_are_found_by_name_and_any_singer() {
        let songs = [
            song(1, "晴天", "周杰伦", ""), song(2, "别的歌", "周杰伦", ""), song(3, "晴天 (Live)", "周杰伦、阿信", ""), song(4, "Hello", "Adele", ""),
            song(5, "hello（Remix）", "ADELE", ""), song(6, "Hello", "别人", ""), song(7, "(Intro)", "x", ""), song(8, "(Outro)", "x", ""),
        ];
        let found = doubles(&songs);
        assert_eq!(found.len(), 4);
        let at = |i: usize| found.iter().position(|x| *x == i).unwrap();
        assert_eq!((at(2), at(4)), (at(0) + 1, at(3) + 1));
    }
    #[test]
    fn local_songs_leave_every_list_and_come_back() {
        let dir = std::env::temp_dir().join(format!("lx-local-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (one, two) = (Song::from_file(dir.join("a.mp3")), Song::from_file(dir.join("b.mp3")));
        let base = dir.join("x.sqlite3");
        let db = Store::open(&base).unwrap();
        let keys = |list: &str| db.keys(list, "").unwrap();
        // Added files are in no list, those put into a list are local songs as well.
        assert_eq!(db.add_local(std::slice::from_ref(&one)).unwrap(), 1);
        assert!(keys("default").is_empty());
        let list = db.name(None, "我的").unwrap();
        db.add(&list, &[one.clone(), song(7, "online", "", ""), two.clone()]).unwrap();
        db.add(crate::store::LOVE, std::slice::from_ref(&one)).unwrap();
        assert_eq!((db.of_this_computer().unwrap().len(), db.add_local(&[one.clone(), two.clone()]).unwrap()), (2, 0));
        let before = (keys(&list), keys(crate::store::LOVE), db.of_this_computer().unwrap().iter().map(Song::key).collect::<Vec<_>>());
        // Neither a collision with a previous row nor two sources naming
        // the same new file may leave a partially moved batch behind.
        let free = Song::from_file(dir.join("free.mp3"));
        for target in [one.clone(), free.clone()] {
            assert!(db.moved_files(&[(one.key(), free.clone()), (two.key(), target)]).is_err());
            assert_eq!(keys(&list), before.0);
            assert_eq!(keys(crate::store::LOVE), before.1);
            assert_eq!(db.of_this_computer().unwrap().iter().map(Song::key).collect::<Vec<_>>(), before.2);
        }
        let wrong = [one.key(), song(7, "online", "", "").key()];
        assert!(db.local_removal(&wrong).is_err());
        let approval = db.local_removal(&[one.key()]).unwrap();
        assert!(db.take_local(&wrong, &approval).is_err());
        assert!(db.take_local(&[two.key()], &approval).is_err());
        assert_eq!(keys(&list), before.0);
        assert_eq!(db.local_count(), 2);
        // Out of a list only, it stays with the local songs.
        let taken = db.take(&list, Some(&[two.key()])).unwrap();
        assert_eq!((taken.count(), db.of_this_computer().unwrap().len()), (1, 2));
        db.put_back(&taken).unwrap();
        assert_eq!(keys(&list), before.0);
        // Out of the local songs, it leaves every list. Then all of it is undone, in the old order.
        let approved = db.local_removal(&[one.key()]).unwrap();
        let other = db.name(None, "确认后加入").unwrap();
        db.add(&other, std::slice::from_ref(&one)).unwrap();
        assert_eq!(db.take_local(&[one.key()], &approved).unwrap_err().to_string(), REMOVAL_CHANGED);
        assert_eq!(keys(&other), vec![one.key()]);
        assert_eq!(keys(&list), before.0);
        assert_eq!(db.local_count(), 2);
        db.take(&other, None).unwrap();
        let approved = db.local_removal(&[one.key()]).unwrap();
        let taken = db.take_local(&[one.key()], &approved).unwrap();
        assert_eq!((taken.count(), keys(crate::store::LOVE).len(), keys(&list).len(), db.of_this_computer().unwrap().len()), (1, 0, 2, 1));
        db.put_back(&taken).unwrap();
        assert_eq!((keys(&list), keys(crate::store::LOVE), db.of_this_computer().unwrap().iter().map(Song::key).collect::<Vec<_>>()), before);
        // A deleted list comes back with its songs.
        let taken = db.take_list(&list).unwrap();
        assert!(!db.lists().unwrap().iter().any(|l| l.id == list));
        db.put_back(&taken).unwrap();
        assert_eq!(keys(&list), before.0);
        assert!(db.lists().unwrap().iter().any(|l| l.id == list && l.name == "我的"));
        // The file moved: every place names the new one.
        let moved = Song { source: Source::File(dir.join("new/a.mp3")), ..one.clone() };
        db.moved_files(&[(one.key(), moved.clone())]).unwrap();
        assert_eq!((keys(crate::store::LOVE), keys(&list)[0].clone()), (vec![moved.key()], moved.key()));
        assert!(db.of_this_computer().unwrap().iter().any(|s| s.key() == moved.key()) && !db.of_this_computer().unwrap().iter().any(|s| s.key() == one.key()));
        drop(db);
        // A library of an earlier version: what its lists hold are the local songs, once.
        let raw = Connection::open(&base).unwrap();
        raw.execute_batch("DELETE FROM local_songs; PRAGMA user_version=2;").unwrap();
        drop(raw);
        let db = Store::open(&base).unwrap();
        assert_eq!(db.of_this_computer().unwrap().len(), 2);
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn origins() {
        assert_eq!(Origin::chart("tx", 62).id, "board__tx__62");
        assert_eq!(Origin::chart("tx", 62).page().unwrap(), "https://y.qq.com/n/ryqq/toplist/62");
        assert_eq!(Origin::playlist("kg", 5).page().unwrap(), "https://www.kugou.com/yy/special/single/5.html");
        assert_eq!(Origin::playlist("kw", 5).page().unwrap(), "https://www.kuwo.cn/playlist_detail/5");
        assert!(Origin { source: "wy".into(), id: "javascript:alert(1)".into() }.page().is_none());
        assert_eq!(song_page(&json!({ "source": "kg", "meta": { "hash": "AB", "albumId": 7 } })).unwrap(), "https://www.kugou.com/song/#hash=AB&album_id=7");
        assert!(song_page(&json!({ "source": "wy", "meta": { "songId": "../x" } })).is_none());
        assert!(same_origin("kw", "5", "digest-8__5") && !same_origin("kg", "5", "id_5"));
    }
    #[test]
    fn lists_change_as_a_whole() {
        let db = Store::open(Path::new(":memory:")).unwrap();
        let id = db.adopt("榜", &Origin::chart("wy", 7), &[song(1, "c", "", ""), song(2, "a", "", ""), song(3, "b", "", "")]).unwrap();
        let ids = |list: &str| db.entries(list).unwrap().iter().map(|e| e.2["id"].as_str().unwrap()[3..].to_owned()).collect::<String>();
        let key = |n: u32| format!("id:wy_{n}");
        db.sort(&id, By::Name, Order::Up).unwrap();
        assert_eq!(ids(&id), "231");
        db.put_at(&id, &[key(1), key(3)], 0).unwrap();
        assert_eq!(ids(&id), "132");
        db.put_at(&id, &[key(1)], 99).unwrap();
        assert_eq!(ids(&id), "321");
        assert!(db.put_at(HISTORY, &[], 0).is_err());
        // Beside another song, several at once in the order given. One that is gone changes nothing.
        db.put_beside(&id, &[key(1), key(3)], &key(2), true).unwrap();
        assert_eq!(ids(&id), "213");
        db.put_beside(&id, &[key(3)], &key(2), false).unwrap();
        assert_eq!(ids(&id), "321");
        for other in [key(9), key(3)] {
            assert!(db.put_beside(&id, &[key(3)], &other, true).is_err());
        }
        assert!(db.put_beside(HISTORY, &[key(1)], &key(2), true).is_err());
        assert_eq!(ids(&id), "321");
        db.add(LOVE, &[song(2, "a", "", "")]).unwrap();
        assert_eq!(db.move_songs(&id, LOVE, &[key(3), key(2)]).unwrap(), (1, false));
        assert_eq!((ids(&id), ids(LOVE)), ("1".into(), "32".into()));

        let mut rich = song(9, "x", "", "");
        if let Source::Online(v) = &mut rich.source {
            v["meta"]["_qualitys"] = json!({ "flac": {} });
        }
        let cut = db.follows()[&id].cut;
        assert_eq!(db.refresh(&id, &[rich], cut, false).unwrap(), Refreshed::Done);
        assert_eq!(db.refresh(&id, &[song(8, "y", "", ""), song(9, "x", "", "")], cut, false).unwrap(), Refreshed::Done);
        assert_eq!(ids(&id), "89");
        assert!(db.entries(&id).unwrap()[1].2["meta"]["_qualitys"]["flac"].is_object());

        let (a, b) = (db.name(None, "甲").unwrap(), db.name(None, "乙").unwrap());
        db.arrange(&b, 0).unwrap();
        let own: Vec<_> = db.details().unwrap().into_iter().skip(4).map(|l| l.id).collect();
        assert_eq!(own, [b, id.clone(), a.clone()]);
        assert!(db.arrange(TRIAL, 0).is_err());
        assert_eq!(db.origin(&id).unwrap().unwrap().id, "board__wy__7");
        assert!(db.origin(&a).unwrap().is_none());
        db.set_follow(&id, |f| f.auto = true).unwrap();
        db.set_follow(&a, |f| f.updated = 5).unwrap();
        db.delete(&a).unwrap();
        db.set_follow(&id, |f| f.updated = 6).unwrap();
        assert_eq!(db.follows(), HashMap::from([(id, Follow { auto: true, updated: 6, cut, removed: vec![] })]));
    }
    #[test]
    fn songs_taken_out_do_not_come_back_from_the_platform() {
        let db = Store::open(Path::new(":memory:")).unwrap();
        let all = [song(1, "a", "", ""), song(2, "b", "", ""), song(3, "c", "", "")];
        let id = db.adopt("榜", &Origin::chart("wy", 7), &all).unwrap();
        let key = |n: u32| format!("id:wy_{n}");
        let (cut, count) = (|| db.follows().get(&id).map_or(0, |f| f.cut), || db.keys(&id, "").unwrap().len());
        let follows = || db.follows()[&id].auto;
        // Nobody asked for it, and the list does not follow.
        assert_eq!(db.refresh(&id, &all[..1], cut(), true).unwrap(), Refreshed::Stale);
        db.set_follow(&id, |f| f.auto = true).unwrap();
        // Taking out what is not there changes nothing.
        assert_eq!(db.take_out(&id, Some(&[key(9)])).unwrap(), (0, false));
        assert!(follows());
        // The platform was asked before the song went, also when the user asked for the update.
        let before = cut();
        assert_eq!(db.take_out(&id, Some(&[key(1)])).unwrap(), (1, true));
        assert!(!follows());
        for auto in [true, false] {
            assert_eq!(db.refresh(&id, &all, before, auto).unwrap(), Refreshed::Stale);
        }
        // Ticked again at once: the old answer still does not count, the new one does.
        db.set_follow(&id, |f| f.auto = true).unwrap();
        assert_eq!(db.refresh(&id, &all, before, true).unwrap(), Refreshed::Stale);
        assert_eq!(db.refresh(&id, &all, cut(), true).unwrap(), Refreshed::Done);
        assert_eq!((count(), follows()), (3, true));
        assert_eq!(db.move_songs(&id, LOVE, &[key(2)]).unwrap(), (1, true));
        // All of them. The list and where it came from stay.
        db.set_follow(&id, |f| f.auto = true).unwrap();
        assert_eq!(db.take_out(&id, None).unwrap(), (2, true));
        assert_eq!(db.take_out(&id, None).unwrap(), (0, false));
        assert_eq!((count(), db.origin(&id).unwrap().unwrap().id.as_str()), (0, "board__wy__7"));
        assert_eq!(db.keys(LOVE, "").unwrap(), [key(2)]);
        // An order of one's own ends it too, one that changes nothing does not.
        assert_eq!(db.refresh(&id, &all, cut(), false).unwrap(), Refreshed::Done);
        db.set_follow(&id, |f| f.auto = true).unwrap();
        let before = cut();
        assert!(!db.put_beside(&id, &[key(2)], &key(1), true).unwrap());
        assert!(follows());
        assert!(db.put_beside(&id, &[key(3)], &key(1), false).unwrap());
        assert!(!follows());
        assert_eq!(db.refresh(&id, &all, before, false).unwrap(), Refreshed::Stale);
        assert_eq!(db.keys(&id, "").unwrap(), [key(3), key(1), key(2)]);
        // Own lists have nothing to stop.
        assert_eq!(db.take_out(LOVE, None).unwrap(), (1, false));
        assert!(!db.follows().contains_key(LOVE));
        // What an earlier version wrote.
        assert_eq!(serde_json::from_str::<Follow>(r#"{"auto":true,"updated":6}"#).unwrap(), Follow { auto: true, updated: 6, ..Default::default() });
    }
    #[test]
    fn songs_other_devices_took_out_stop_it_only_if_the_platform_still_has_them() {
        let db = Store::open(Path::new(":memory:")).unwrap();
        let all = [song(1, "a", "", ""), song(2, "b", "", ""), song(3, "c", "", "")];
        let id = db.adopt("榜", &Origin::chart("wy", 7), &all).unwrap();
        db.set_follow(&id, |f| f.auto = true).unwrap();
        let count = || db.keys(&id, "").unwrap().len();
        let without_last = || {
            let old = db.shared().unwrap();
            let mut new = old.clone();
            new.user[0].songs.pop();
            db.share(&old, &new, &writing()).unwrap();
        };
        let before = db.follows()[&id].cut;
        without_last();
        let now = db.follows()[&id].clone();
        assert_eq!((count(), now.auto, now.removed.as_slice()), (2, true, &["id:wy_3".to_string()][..]));
        // What was on its way when it came does not count.
        assert_eq!(db.refresh(&id, &all, before, true).unwrap(), Refreshed::Stale);
        // Gone from the platform too: on as before.
        assert_eq!(db.refresh(&id, &all[..2], now.cut, true).unwrap(), Refreshed::Done);
        assert_eq!((count(), db.follows()[&id].auto, db.follows()[&id].removed.len()), (2, true, 0));
        // The platform has it still: the user took it out.
        without_last();
        let cut = db.follows()[&id].cut;
        assert_eq!(db.refresh(&id, &all[..2], cut, true).unwrap(), Refreshed::Stopped);
        assert_eq!((count(), db.follows()[&id].auto), (1, false));
        // Asking for an update by hand is another thing.
        assert_eq!(db.refresh(&id, &all, cut, false).unwrap(), Refreshed::Done);
        assert_eq!((count(), db.follows()[&id].auto), (3, false));
    }
}
