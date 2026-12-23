//! Conversions the user asked for, one after the other. They survive a restart.
use super::{run, Format};
use crate::{
    store::{self, Store},
    Result,
};
use rusqlite::{params, OptionalExtension};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
};

#[derive(Clone, Debug)]
pub struct Task {
    pub id: i64,
    pub from: PathBuf,
    pub to: PathBuf,
    pub format: String,
    /// `queued`, `running`, `failed` (also when stopped) or `done`.
    pub state: String,
    pub percent: u8,
    pub note: String,
}
/// The one that is being worked on: its id, percentage and whether it shall stop.
static NOW: Mutex<Option<(i64, u8, bool)>> = Mutex::new(None);
static REVISION: AtomicU64 = AtomicU64::new(1);

/// What the last conversion came to, once.
static NEWS: Mutex<Option<String>> = Mutex::new(None);
pub fn news() -> Option<String> {
    NEWS.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn now() -> MutexGuard<'static, Option<(i64, u8, bool)>> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}
fn changed() {
    REVISION.fetch_add(1, Ordering::AcqRel);
    crate::pulse::wake();
}
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}
fn open() -> Result<Store> {
    let db = Store::open(&store::path()?)?;
    db.0.execute_batch(
        "CREATE TABLE IF NOT EXISTS conversions(id INTEGER PRIMARY KEY AUTOINCREMENT,source TEXT NOT NULL,target TEXT NOT NULL,
         format TEXT NOT NULL,clean INTEGER NOT NULL,state TEXT NOT NULL DEFAULT 'queued',note TEXT NOT NULL DEFAULT '');",
    )?;
    Ok(db)
}

pub fn list() -> Result<Vec<Task>> {
    let db = open()?;
    let at = *now();
    let mut stmt = db.0.prepare("SELECT id,source,target,format,state,note FROM conversions ORDER BY id DESC")?;
    let rows = stmt.query_map([], |r| {
        let (id, state): (i64, String) = (r.get(0)?, r.get(4)?);
        let percent = if state == "done" { 100 } else { at.filter(|n| n.0 == id).map_or(0, |n| n.1) };
        Ok(Task { id, from: r.get::<_, String>(1)?.into(), to: r.get::<_, String>(2)?.into(), format: r.get(3)?, state, percent, note: r.get(5)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
/// A name that neither a file nor a waiting conversion has.
fn free_name(db: &Store, from: &Path, folder: &Path, format: Format) -> Result<PathBuf> {
    let stem = from.file_stem().ok_or("无效的文件名")?.to_string_lossy();
    for n in 0..1000 {
        let suffix = if n == 0 { String::new() } else { format!(" ({n})") };
        let to = folder.join(format!("{stem}{suffix}.{}", format.ext()));
        let taken: bool = db.0.query_row("SELECT EXISTS(SELECT 1 FROM conversions WHERE target=?1 AND state IN ('queued','running'))", [to.to_string_lossy()], |r| r.get(0))?;
        if !taken && !to.exists() {
            return Ok(to);
        }
    }
    Err("同名文件太多".into())
}
/// Into `folder`, or beside each source.
pub fn add(files: &[PathBuf], folder: Option<&Path>, format: Format, delete_source: bool) -> Result<usize> {
    if !format.usable() {
        return Err(format!("转换为 {} 需要 ffmpeg，请把 ffmpeg 放到程序目录或加入 PATH", format.label()).into());
    }
    if files.is_empty() || files.len() > 1000 {
        return Err("一次可以转换 1 到 1000 个文件".into());
    }
    if let Some(folder) = folder {
        if !folder.is_absolute() {
            return Err("输出目录必须是完整路径".into());
        }
        std::fs::create_dir_all(folder)?;
    }
    let db = open()?;
    for from in files {
        if !from.is_absolute() || !from.is_file() {
            return Err(format!("找不到文件：{}", from.display()).into());
        }
        let to = free_name(&db, from, folder.or(from.parent()).ok_or("无效的路径")?, format)?;
        db.0.execute(
            "INSERT INTO conversions(source,target,format,clean) VALUES(?1,?2,?3,?4)",
            params![from.to_string_lossy(), to.to_string_lossy(), format.id(), delete_source],
        )?;
    }
    changed();
    start();
    Ok(files.len())
}
pub fn stop(id: i64) -> Result<()> {
    open()?.0.execute("UPDATE conversions SET state='failed',note='已取消' WHERE id=?1 AND state='queued'", [id])?;
    if let Some(at) = now().as_mut().filter(|n| n.0 == id) {
        at.2 = true;
    }
    changed();
    Ok(())
}
pub fn retry(id: i64) -> Result<()> {
    let db = open()?;
    let row: Option<(String, String, String)> =
        db.0.query_row("SELECT source,target,format FROM conversions WHERE id=?1 AND state='failed'", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    let (from, to, format) = row.ok_or("这个任务不能重试")?;
    let folder = Path::new(&to).parent().ok_or("无效的路径")?;
    let to = free_name(&db, Path::new(&from), folder, Format::named(&format).ok_or("未知格式")?)?;
    db.0.execute("UPDATE conversions SET state='queued',note='',target=?2 WHERE id=?1", params![id, to.to_string_lossy()])?;
    changed();
    start();
    Ok(())
}
/// Takes tasks off the list; the files stay.
pub fn remove(ids: &[i64]) -> Result<()> {
    let db = open()?;
    for id in ids {
        db.0.execute("DELETE FROM conversions WHERE id=?1", [id])?;
        if let Some(at) = now().as_mut().filter(|n| n.0 == *id) {
            at.2 = true;
        }
    }
    changed();
    Ok(())
}
/// Goes on with what the last session left.
pub fn recover() -> Result<()> {
    let db = open()?;
    db.0.execute("UPDATE conversions SET state='queued' WHERE state='running'", [])?;
    if db.0.query_row("SELECT EXISTS(SELECT 1 FROM conversions WHERE state='queued')", [], |r| r.get(0))? {
        start();
    }
    Ok(())
}
fn start() {
    let mut at = now();
    if at.is_some() {
        return;
    }
    *at = Some((0, 0, false));
    let made = std::thread::Builder::new().name("lx-convert".into()).spawn(|| {
        quiet_thread();
        while let Ok(true) = next() {}
    });
    if made.is_err() {
        *at = None;
    }
}
/// The song that plays comes first.
pub fn quiet_thread() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
/// Converts one file. False when nothing is left to do.
fn next() -> Result<bool> {
    let db = open().inspect_err(|_| *now() = None)?;
    let row: Option<(i64, String, String, String, bool)> = {
        let mut at = now();
        let row = db
            .0
            .query_row(
                "UPDATE conversions SET state='running' WHERE id=(SELECT min(id) FROM conversions WHERE state='queued') RETURNING id,source,target,format,clean",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .unwrap_or_default();
        *at = row.as_ref().map(|r| (r.0, 0, false));
        row
    };
    let Some((id, from, to, format, clean)) = row else { return Ok(false) };
    changed();
    let from = Path::new(&from);
    let result = Format::named(&format).ok_or_else(|| "未知格式".into()).and_then(|format| {
        run(from, Path::new(&to), format, &mut |percent| {
            let mut at = now();
            let go = at.as_mut().is_some_and(|at| {
                at.1 = percent;
                !at.2
            });
            drop(at);
            changed();
            go
        })
    });
    *NEWS.lock().unwrap_or_else(|e| e.into_inner()) = Some(match &result {
        Ok(()) => format!("转换完成：{to}"),
        Err(e) => format!("「{}」转换失败：{e}", from.file_name().unwrap_or_default().to_string_lossy()),
    });
    match result {
        Ok(()) => {
            let left = clean && std::fs::remove_file(from).is_err();
            db.0.execute("UPDATE conversions SET state='done',note=?2 WHERE id=?1", params![id, if left { "原文件无法删除" } else { "" }])?;
        }
        Err(e) => {
            db.0.execute("UPDATE conversions SET state='failed',note=?2 WHERE id=?1", params![id, e.to_string()])?;
        }
    }
    changed();
    Ok(true)
}
