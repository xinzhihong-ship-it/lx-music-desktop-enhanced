use crate::Result;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[path = "relocation_paths.rs"]
mod relocation_paths;
pub use relocation_paths::RelocationPaths;
pub(crate) use relocation_paths::RestorePaths;

pub const PAGE: usize = 100;
fn download(db: &Connection, id: &str) -> Result<Song> {
    let (path, raw): (String, String) = db.query_row(
        "SELECT filePath,musicInfo FROM download_list WHERE id=?1 AND isComplate=1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("下载目录不是绝对路径".into());
    }
    let mut song = Song::from_file(path);
    if let Ok(v) = serde_json::from_str::<Value>(&raw) {
        if let Some(s) = v["name"].as_str() {
            song.name = s.into()
        }
        song.artist = v["singer"].as_str().unwrap_or_default().into();
        song.length = v["interval"].as_str().unwrap_or_default().into();
        song.album = v["meta"]["albumName"].as_str().unwrap_or_default().into();
    }
    Ok(song)
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub id: String,
    pub name: String,
    pub count: usize,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Source {
    File(PathBuf),
    Online(Value),
    List {
        db: PathBuf,
        list: String,
        id: String,
        local: bool,
    },
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Song {
    pub name: String,
    pub artist: String,
    pub album: String,
    pub length: String,
    pub source: Source,
}

impl Song {
    pub fn from_file(path: PathBuf) -> Self {
        Self {
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            artist: String::new(),
            album: String::new(),
            length: String::new(),
            source: Source::File(path),
        }
    }
    pub fn is_local(&self) -> bool {
        !matches!(
            self.source,
            Source::Online(_) | Source::List { local: false, .. }
        )
    }
    pub fn matches(&self, q: &str) -> bool {
        [&self.name, &self.artist, &self.album]
            .iter()
            .any(|v| v.to_lowercase().contains(q))
    }
    /// Persist the original spelling in lists and undo records. Whether two
    /// paths lead to the same file is checked separately by RelocationPaths.
    pub fn key(&self) -> String {
        match &self.source {
            Source::File(p) => format!("path:{}", p.display()),
            Source::List { id, .. } => format!("id:{id}"),
            Source::Online(v) => format!("id:{}", v["id"].as_str().unwrap_or_default()),
        }
    }
    pub fn from_info(v: Value) -> Result<Self> {
        if !v["id"].is_string() || !v["source"].is_string() || !v["meta"].is_object() {
            return Err("无效的歌曲资料".into());
        }
        let mut s = Self {
            name: v["name"].as_str().ok_or("缺少曲名")?.into(),
            artist: v["singer"].as_str().unwrap_or_default().into(),
            length: v["interval"].as_str().unwrap_or_default().into(),
            album: v["meta"]["albumName"].as_str().unwrap_or_default().into(),
            source: Source::Online(v),
        };
        if let Source::Online(v) = &s.source {
            if v["source"] == "local" {
                let p = PathBuf::from(v["meta"]["filePath"].as_str().ok_or("缺少本地路径")?);
                if !p.is_absolute() {
                    return Err("无效的本地文件路径".into());
                }
                s.source = Source::File(p);
            }
        }
        Ok(s)
    }
    /// Never fails: a song this computer cannot use must still stay in the shared lists.
    pub(crate) fn from_other_device(v: &Value) -> Self {
        let plain = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        Self::from_info(v.clone()).unwrap_or_else(|_| Self {
            name: plain("name"),
            artist: plain("singer"),
            length: plain("interval"),
            album: v["meta"]["albumName"].as_str().unwrap_or_default().into(),
            source: Source::Online(v.clone()),
        })
    }
    pub fn info(&self) -> Result<Value> {
        match &self.source {
            Source::Online(v) => Ok(v.clone()),
            Source::List { db, list, id, .. } => {
                let (source, meta): (String, String) = open(db)?.query_row(
                    "SELECT source,meta FROM my_list_music_info WHERE listId=?1 AND id=?2",
                    [list, id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                Ok(
                    serde_json::json!({"id":id,"name":self.name,"singer":self.artist,"interval":self.length,"source":source,"meta":serde_json::from_str::<Value>(&meta)?}),
                )
            }
            _ => Err("仅支持 LX 歌曲".into()),
        }
    }
    pub(crate) fn cached_url(&self) -> Option<String> {
        let Source::List { db, id, .. } = &self.source else {
            return None;
        };
        let conn = open(db).ok()?;
        ["320k","128k","flac","hires","master","atmos","atmos_plus"].iter().find_map(|key|
            conn.query_row("SELECT url FROM music_url WHERE id=?1 AND length(url)<=8192 AND url LIKE 'https://%'",[format!("{id}_{key}")],|r|r.get(0)).ok()
        )
    }
    pub fn cached_lyrics(&self) -> Option<String> {
        self.lyric_tracks()[0].take()
    }
    pub(crate) fn lyric_tracks(&self) -> [Option<String>; 4] {
        let mut tracks = Default::default();
        let Source::List { db, id, .. } = &self.source else {
            return tracks;
        };
        if let Ok(db) = open(db) {
            if let Ok(mut stmt)=db.prepare("SELECT text FROM lyric WHERE id=?1 AND type=?2 AND source IN ('edited','raw') AND length(text)<=1048576 ORDER BY source LIMIT 1"){
                tracks=["lyric","tlyric","rlyric","lxlyric"].map(|kind|stmt.query_row([id.as_str(),kind],|r|r.get(0)).ok());
            }
        }
        tracks
    }
    pub fn local_path(&self) -> Result<PathBuf> {
        match &self.source {
            Source::File(path) => Ok(path.clone()),
            Source::List {
                db,
                list,
                id,
                local: true,
            } => {
                let raw: String = open(db)?.query_row(
                    "SELECT meta FROM my_list_music_info
                     WHERE listId=?1 AND id=?2 AND source='local'",
                    [list, id],
                    |r| r.get(0),
                )?;
                let meta: Value = serde_json::from_str(&raw)?;
                let path = PathBuf::from(meta["filePath"].as_str().ok_or("歌曲没有本地路径")?);
                if !path.is_absolute() || !path.is_file() {
                    return Err("本地文件已移动或不存在".into());
                }
                Ok(path)
            }
            _ => Err("在线歌曲需要连接完整版".into()),
        }
    }
}

pub(crate) fn open(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(std::time::Duration::from_millis(800))?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA cache_size=-2048;")?;
    Ok(db)
}

/// Finished downloads of the original player that are still where it put them.
pub(crate) fn downloads(db: &Connection) -> Result<Vec<Song>> {
    if !db.table_exists(None, "download_list")? {
        return Ok(Vec::new());
    }
    let mut stmt = db.prepare("SELECT id FROM download_list WHERE isComplate=1 ORDER BY position")?;
    let ids = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let songs = ids.iter().filter_map(|id| download(db, id).ok());
    Ok(songs.filter(|s| s.local_path().is_ok_and(|p| p.is_file())).collect())
}

#[derive(Clone, Debug)]
pub enum Library {
    Files(Arc<Vec<PathBuf>>),
    Saved(PathBuf, String),
    Songs(Arc<Vec<Song>>),
}

// Keep only stable IDs for navigation. Reordering/deleting tracks elsewhere
// cannot redirect a queued play command to a different song at the same offset.
#[derive(Clone, Debug)]
pub struct View {
    library: Library,
    keys: Arc<Vec<String>>,
}
impl Library {
    pub fn search(&self, text: &str) -> Result<View> {
        let q = text.trim().to_lowercase();
        let mut keys = Vec::new();
        match self {
            Self::Saved(path, id) => keys = crate::store::Store::open(path)?.keys(id, &q)?,
            Self::Songs(songs) => {
                for (i, song) in songs.iter().enumerate() {
                    if q.is_empty() || song.matches(&q) {
                        keys.push(i.to_string())
                    }
                }
            }
            Self::Files(paths) => {
                for (index, path) in paths.iter().enumerate() {
                    if q.is_empty()
                        || crate::media::tags(path.clone()).matches(&q)
                        || path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&q)
                    {
                        keys.push(index.to_string())
                    }
                }
            }
        }
        Ok(View {
            library: self.clone(),
            keys: Arc::new(keys),
        })
    }
}

impl View {
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    /// The indices into in-memory sources are private to a view. Callers
    /// always use the stable identifier returned by key(), even after a reload.
    pub fn position(&self, key: &str) -> Option<usize> {
        match self.library {
            Library::Saved(..) => self.keys.iter().position(|k| k == key),
            _ => (0..self.len()).find(|&i| self.key(i).as_deref() == Some(key)),
        }
    }
    /// `Song::key` of the song at a place, without reading the song.
    pub fn key(&self, index: usize) -> Option<String> {
        let key = self.keys.get(index)?;
        Some(match &self.library {
            Library::Saved(..) => key.clone(),
            Library::Songs(songs) => songs.get(key.parse::<usize>().ok()?)?.key(),
            Library::Files(files) => format!("path:{}", files.get(key.parse::<usize>().ok()?)?.display()),
        })
    }
    pub fn all_songs(&self)->Result<Vec<Song>> {
        self.read(0,self.len())
    }
    pub fn page(&self, start: usize) -> Result<Vec<Song>> {
        self.read(start, PAGE)
    }
    pub fn song(&self, index: usize) -> Result<Song> {
        self.read(index, 1)?
            .pop()
            .ok_or_else(|| "歌曲已失效，请刷新".into())
    }
    /// Up to `n` songs from this place on.
    pub fn part(&self, start: usize, n: usize) -> Result<Vec<Song>> {
        self.read(start, n)
    }
    fn read(&self, start: usize, n: usize) -> Result<Vec<Song>> {
        let keys = self.keys.iter().skip(start).take(n);
        match &self.library {
            Library::Saved(path, id) => crate::store::Store::open(path)?.fetch(id, keys),
            Library::Songs(songs) => keys
                .map(|k| Ok(songs[k.parse::<usize>()?].clone()))
                .collect(),
            Library::Files(files) => keys
                .map(|k| Ok(crate::media::tags(files[k.parse::<usize>()?].clone())))
                .collect(),
        }
    }
}

/// Folders of the original player, the one beside this program first.
pub(crate) fn default_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(root) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned))
    {
        dirs.push(root.join("portable/userData"));
    }
    if let Some(data) = crate::store::system_data() {
        for name in ["lx-music-desktop-enhanced", "lx-music-desktop"] {
            dirs.push(data.join(name));
        }
    }
    dirs
}
