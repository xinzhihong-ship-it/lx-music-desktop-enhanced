//! File identity for one relocation or undo. Finish filesystem probes before
//! taking the Store write lock. Recheck database membership under that lock.
use super::{Song, Source};
use crate::Result;
use rusqlite::Connection;
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
};

const CONFLICT: &str = "这个文件已在曲库中，请选择其他文件";
const CHANGED: &str = "曲库已变化，未重新定位。请重试。";
const UNDO_CONFLICT: &str = "同一文件已在曲库中，无法撤销。请查看本地音乐。";
const UNDO_CHANGED: &str = "曲库已变化，未撤销。请重试。";

/// For missing files and volumes without file numbers. A real file ID takes
/// precedence: on Unix, e.g. link/../song may go through a symbolic link.
fn spelling(path: &Path) -> PathBuf {
    let mut name = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                name.pop();
            }
            _ => name.push(part),
        }
    }
    #[cfg(windows)]
    {
        let text = name.to_string_lossy().replace('/', "\\").to_lowercase();
        if let Some(unc) = text.strip_prefix(r"\\?\unc\") {
            return format!(r"\\{unc}").into();
        }
        name = text.strip_prefix(r"\\?\").unwrap_or(&text).into();
    }
    name
}

#[derive(Hash, PartialEq, Eq)]
enum FileId {
    Number(u64, u128),
    Canonical(PathBuf),
}

fn by_name(path: &Path) -> FileId {
    FileId::Canonical(spelling(path.canonicalize().as_deref().unwrap_or(path)))
}

#[cfg(not(windows))]
fn probe(path: &Path) -> Option<FileId> {
    let meta = path.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.ino() != 0 {
            return Some(FileId::Number(meta.dev(), meta.ino().into()));
        }
    }
    Some(by_name(path))
}

#[cfg(windows)]
fn probe(path: &Path) -> Option<FileId> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FILE_READ_ATTRIBUTES,
    };

    // Open the file through junctions and symlinks without reading its data.
    let file = match std::fs::File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return path.is_file().then(|| by_name(path)),
    };
    let mut id = FILE_ID_INFO::default();
    // SAFETY: the File owns the handle for both calls. The output buffers
    // have the size and alignment required by their respective Win32 APIs.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            std::ptr::from_mut(&mut id).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    };
    let number = u128::from_le_bytes(id.FileId.Identifier);
    if ok != 0 && number != 0 {
        return Some(FileId::Number(id.VolumeSerialNumber, number));
    }
    // Some older file systems only expose a 64-bit index.
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0 {
        let number = (u128::from(info.nFileIndexHigh) << 32) | u128::from(info.nFileIndexLow);
        if number != 0 {
            return Some(FileId::Number(info.dwVolumeSerialNumber.into(), number));
        }
    }
    Some(by_name(path))
}

/// Numeric IDs distinguish files even on a case-sensitive Windows directory.
/// Compare spellings as well if either end has no definite ID.
#[derive(Default)]
struct Targets<'a> {
    files: HashSet<&'a FileId>,
    names: HashSet<PathBuf>,
    unresolved: HashSet<PathBuf>,
}

impl<'a> Targets<'a> {
    fn check(&self, path: &Path, file: Option<&FileId>) -> Result<()> {
        let names = if matches!(file, Some(FileId::Number(..))) {
            &self.unresolved
        } else {
            &self.names
        };
        if file.is_some_and(|id| self.files.contains(id))
            || (!names.is_empty() && names.contains(&spelling(path)))
        {
            return Err(CONFLICT.into());
        }
        Ok(())
    }

    fn insert(&mut self, path: &Path, file: Option<&'a FileId>) -> Result<()> {
        self.check(path, file)?;
        self.files.extend(file);
        let name = spelling(path);
        if !matches!(file, Some(FileId::Number(..))) {
            self.unresolved.insert(name.clone());
        }
        self.names.insert(name);
        Ok(())
    }
}

// Queue and history entries can exist without a row in local_songs. Repeated
// membership in playlists must not cause repeated file system lookups.
fn stored_paths(db: &Connection, mut visit: impl FnMut(&Path) -> Result<()>) -> Result<()> {
    let mut query = db.prepare_cached(
        "SELECT identity FROM local_songs WHERE identity GLOB 'path:*'
         UNION ALL SELECT identity FROM tracks WHERE identity GLOB 'path:*'",
    )?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let path = Path::new(&row.get_ref(0)?.as_str()?["path:".len()..]);
        if path.is_absolute() {
            visit(path)?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct RelocationPaths {
    files: HashMap<PathBuf, Option<FileId>>,
}

impl RelocationPaths {
    /// Cache misses too, scoped to one search. Most paths are already
    /// accounted for when the worker finishes identifying missing songs.
    pub fn is_file(&mut self, path: &Path) -> bool {
        if let Some(file) = self.files.get(path) {
            return file.is_some();
        }
        let file = probe(path);
        let present = file.is_some();
        self.files.insert(path.to_owned(), file);
        present
    }

    pub(crate) fn prepare(&mut self, db: &Connection, moved: &[(String, Song)]) -> Result<()> {
        if moved.is_empty() {
            return Ok(());
        }
        for (_, song) in moved {
            if let Source::File(path) = &song.source {
                if path.is_absolute() {
                    self.is_file(path);
                }
            }
        }
        self.prepare_stored(db)
    }

    fn prepare_stored(&mut self, db: &Connection) -> Result<()> {
        let mut pending = HashSet::new();
        stored_paths(db, |path| {
            if !self.files.contains_key(path) {
                pending.insert(path.to_owned());
            }
            Ok(())
        })?;
        // Release the SQLite reader as well before any potentially slow I/O.
        for path in pending {
            let file = probe(&path);
            self.files.insert(path, file);
        }
        Ok(())
    }

    /// Check the current rows in the write transaction. A new path that
    /// appeared after prepare() cannot safely be excluded as an alias.
    pub(crate) fn validate(&self, tx: &Connection, moved: &[(String, Song)]) -> Result<()> {
        let mut targets = Targets::default();
        for (old, song) in moved {
            if let Source::File(path) = &song.source {
                if path.is_absolute() && *old != song.key() {
                    targets.insert(path, self.files.get(path).ok_or(CHANGED)?.as_ref())?;
                }
            }
        }
        self.check_stored(tx, &targets, None)
    }

    /// An exact identity can be re-imported between removal and undo. SQL
    /// will keep that row. A different spelling must still pass the file ID
    /// check, even when the two spellings compare equal as Rust Paths.
    fn check_stored(&self, tx: &Connection, targets: &Targets<'_>, restoring: Option<&HashSet<&str>>) -> Result<()> {
        if targets.names.is_empty() {
            return Ok(());
        }
        stored_paths(tx, |path| {
            if restoring.is_some_and(|names| path.to_str().is_some_and(|name| names.contains(name))) {
                return Ok(());
            }
            let file = self.files.get(path).ok_or(if restoring.is_some() { UNDO_CHANGED } else { CHANGED })?;
            targets.check(path, file.as_ref()).map_err(|e| if restoring.is_some() { UNDO_CONFLICT.into() } else { e })
        })
    }
}

/// Validate the complete set before restoring even the first playlist row.
#[derive(Default)]
pub(crate) struct RestorePaths<'a> {
    names: HashSet<&'a str>,
    paths: RelocationPaths,
}

impl<'a> RestorePaths<'a> {
    pub(crate) fn prepare(db: &Connection, keys: impl Iterator<Item = &'a str>) -> Result<Self> {
        let mut restore = Self::default();
        for key in keys {
            if let Some(name) = key.strip_prefix("path:").filter(|name| Path::new(name).is_absolute()) {
                restore.names.insert(name);
                restore.paths.is_file(Path::new(name));
            }
        }
        if !restore.names.is_empty() {
            restore.paths.prepare_stored(db)?;
        }
        Ok(restore)
    }

    pub(crate) fn validate(&self, tx: &Connection) -> Result<()> {
        let mut targets = Targets::default();
        for name in &self.names {
            let path = Path::new(name);
            let file = self.paths.files.get(path).ok_or(UNDO_CHANGED)?;
            targets.insert(path, file.as_ref()).map_err(|_| UNDO_CONFLICT)?;
        }
        self.paths.check_stored(tx, &targets, Some(&self.names))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Store, LOVE, QUEUE};

    fn root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lx-relocation-{label}-{}", std::process::id()))
    }

    #[test]
    fn missing_paths_use_native_spelling_rules() {
        #[cfg(windows)]
        {
            let plain = spelling(Path::new("c:/new/second/01.wav"));
            assert_eq!(
                spelling(Path::new(r"C:\NEW\\first\..\.\second\01.WAV")),
                plain
            );
            assert_eq!(spelling(Path::new(r"\\?\C:\NEW\second\01.wav")), plain);
            assert_eq!(
                spelling(Path::new(r"\\?\UNC\Server\Share\music\01.wav")),
                spelling(Path::new(r"\\server\share\MUSIC\01.WAV"))
            );
        }
        #[cfg(unix)]
        {
            let plain = spelling(Path::new("/new/second/01.wav"));
            assert_eq!(spelling(Path::new("/new//first/.././second/01.wav")), plain);
            assert_ne!(spelling(Path::new("/NEW/second/01.wav")), plain);
        }
    }

    #[test]
    fn existing_and_batch_aliases_fail_before_any_write() -> Result<()> {
        let dir = root("aliases");
        let song = |name: &str| Song::from_file(dir.join(name));
        let db = Store::open(Path::new(":memory:"))?;
        let (one, two) = (song("old/first/01.wav"), song("old/second/01.wav"));
        db.add(LOVE, &[one.clone(), two.clone()])?;
        db.add_local(&[song("new/second/01.wav")])?;
        db.add(QUEUE, &[song("queue/01.wav")])?;
        let free = song("new/first/01.wav");
        let mut aliases = vec![
            song("new/first/../second/01.wav"),
            song("queue/./01.wav"),
            song("new/second/../first/01.wav"),
        ];
        if cfg!(windows) {
            aliases.push(song("NEW/second/01.wav"));
            aliases.push(song("NEW/FIRST/01.WAV"));
        }
        let writes = db.0.total_changes();
        for alias in aliases {
            let batch = [(one.key(), free.clone()), (two.key(), alias)];
            assert_eq!(db.moved_files(&batch).unwrap_err().to_string(), CONFLICT);
            assert_eq!(db.0.total_changes(), writes);
            assert_eq!(db.keys(LOVE, "")?, [one.key(), two.key()]);
            assert_eq!(db.keys(QUEUE, "")?, [song("queue/01.wav").key()]);
            assert_eq!(db.local_count(), 3);
        }
        Ok(())
    }

    #[test]
    fn hard_links_conflict_even_when_only_the_queue_owns_the_file() -> Result<()> {
        let dir = root("links");
        std::fs::create_dir(&dir)?;
        let song = |name: &str| Song::from_file(dir.join(name));
        let db = Store::open(Path::new(":memory:"))?;
        let (one, two) = (song("old.wav"), song("other.wav"));
        db.add(LOVE, &[one.clone(), two.clone()])?;
        std::fs::write(dir.join("a.wav"), b"")?;
        std::fs::hard_link(dir.join("a.wav"), dir.join("b.wav"))?;
        let batch = [(one.key(), song("a.wav")), (two.key(), song("b.wav"))];
        assert_eq!(db.moved_files(&batch).unwrap_err().to_string(), CONFLICT);

        // An alias appeared between the worker's scan and BEGIN IMMEDIATE.
        let single = &batch[..1];
        let mut paths = RelocationPaths::default();
        paths.prepare(&db.0, single)?;
        db.add(QUEUE, &[song("b.wav")])?;
        {
            let tx = db.change()?;
            assert_eq!(
                paths.validate(&tx, single).unwrap_err().to_string(),
                CHANGED
            );
        }
        assert_eq!(db.moved_files(single).unwrap_err().to_string(), CONFLICT);
        assert_eq!(db.keys(LOVE, "")?, [one.key(), two.key()]);
        assert_eq!(db.local_count(), 2);

        // Same contents, now a distinct file. A new operation must not
        // reuse a previous operation's file identity cache.
        std::fs::remove_file(dir.join("b.wav"))?;
        std::fs::write(dir.join("b.wav"), b"")?;
        db.moved_files(single)?;
        assert_eq!(db.keys(LOVE, "")?, [song("a.wav").key(), two.key()]);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn local_undo_is_atomic_for_aliases_and_rechecks_new_paths() -> Result<()> {
        let dir = root("restore");
        std::fs::create_dir(&dir)?;
        let song = |name: &str| Song::from_file(dir.join(name));
        let db = Store::open(Path::new(":memory:"))?;
        let (one, two) = (song("first.wav"), song("second.wav"));
        db.add(LOVE, &[one.clone(), two.clone()])?;
        let keys = [one.key(), two.key()];
        let taken = db.take_local(&keys, &db.local_removal(&keys)?)?;

        // Both files were absent. Another process creates two names for
        // one file, even though the database itself has not changed.
        std::fs::write(dir.join("first.wav"), b"")?;
        std::fs::hard_link(dir.join("first.wav"), dir.join("second.wav"))?;
        let before = db.0.total_changes();
        assert_eq!(db.put_back(&taken).unwrap_err().to_string(), UNDO_CONFLICT);
        assert_eq!(db.0.total_changes(), before);
        assert_eq!(db.local_count(), 0);
        assert!(db.keys(LOVE, "")?.is_empty());

        // Replace the link with an independent file. An alias in just
        // the queue now appears after the preflight, before the write.
        std::fs::remove_file(dir.join("second.wav"))?;
        std::fs::write(dir.join("second.wav"), b"")?;
        let paths = RestorePaths::prepare(&db.0, keys.iter().map(String::as_str))?;
        std::fs::hard_link(dir.join("second.wav"), dir.join("other.wav"))?;
        db.add(QUEUE, &[song("other.wav")])?;
        {
            let tx = db.change()?;
            assert_eq!(paths.validate(&tx).unwrap_err().to_string(), UNDO_CHANGED);
        }
        let before = db.0.total_changes();
        assert_eq!(db.put_back(&taken).unwrap_err().to_string(), UNDO_CONFLICT);
        assert_eq!(db.0.total_changes(), before);
        db.take(QUEUE, None)?;
        db.add_local(&[one])?; // same literal key may already have returned
        db.put_back(&taken)?;
        assert_eq!(db.keys(LOVE, "")?, keys);
        assert_eq!(db.local_count(), 2);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn playlist_undo_checks_reimported_files_before_writing_any_rows() -> Result<()> {
        let dir = root("playlist-undo");
        std::fs::create_dir(&dir)?;
        std::fs::write(dir.join("song.wav"), b"")?;
        std::fs::hard_link(dir.join("song.wav"), dir.join("alias.wav"))?;
        let song = |name: &str| Song::from_file(dir.join(name));
        let (original, alias, other) = (song("song.wav"), song("alias.wav"), song("other.wav"));
        let db = Store::open(Path::new(":memory:"))?;
        let list = db.name(None, "两首歌")?;
        db.add(&list, &[other.clone(), original.clone()])?;
        db.add(LOVE, std::slice::from_ref(&original))?;
        let unliked = db.take(LOVE, Some(&[original.key()]))?;
        let deleted = db.take_list(&list)?;
        let remove = |key: String| -> Result<()> {
            let keys = [key];
            db.take_local(&keys, &db.local_removal(&keys)?)?;
            Ok(())
        };
        remove(original.key())?;
        db.add(LOVE, std::slice::from_ref(&alias))?;
        let writes = db.0.total_changes();
        for taken in [&unliked, &deleted] {
            assert!(!taken.from_local());
            assert_eq!(db.put_back(taken).unwrap_err().to_string(), UNDO_CONFLICT);
            assert_eq!(db.0.total_changes(), writes);
            assert_eq!(db.keys(LOVE, "")?, [alias.key()]);
        }

        // The same undo can safely restore the exact old key, including a
        // favorite which the other device has already added back.
        remove(alias.key())?;
        db.add(LOVE, std::slice::from_ref(&original))?;
        db.put_back(&unliked)?;
        db.put_back(&deleted)?;
        assert_eq!(db.keys(LOVE, "")?, [original.key()]);
        assert_eq!(db.keys(&list, "")?, [other.key(), original.key()]);
        assert_eq!(db.local_count(), 2);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn parent_after_symlink_follows_the_actual_directory() -> Result<()> {
        let dir = root("symlink");
        std::fs::create_dir(&dir)?;
        std::fs::create_dir_all(dir.join("other/child"))?;
        std::os::unix::fs::symlink("other/child", dir.join("link"))?;
        std::fs::write(dir.join("a.wav"), b"")?;
        std::fs::write(dir.join("other/a.wav"), b"")?;
        let song = |name: &str| Song::from_file(dir.join(name));
        let db = Store::open(Path::new(":memory:"))?;
        let old = song("old.wav");
        db.add_local(&[old.clone(), song("a.wav")])?;
        db.moved_files(&[(old.key(), song("link/../a.wav"))])?;
        let batch = [(song("a.wav").key(), song("other/a.wav"))];
        assert_eq!(db.moved_files(&batch).unwrap_err().to_string(), CONFLICT);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
