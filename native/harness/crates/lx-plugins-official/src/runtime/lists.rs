//! Lists that follow a playlist of a platform. Part of the official plugin `library.native-sqlite`.
use super::platform_plugin;
use lx_contract::PluginGate;
use lx_runtime::store::Store;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub(super) const LIBRARY: &str = "library.native-sqlite";
/// Lets the window appear and the first song start before old lists are read again.
const WAIT: Duration = Duration::from_secs(4);

#[derive(Default)]
struct State {
    waiting: VecDeque<String>,
    now: Option<String>,
    /// Asked for by the user, who wants to hear how it went.
    asked: bool,
    done: usize,
    failed: Vec<String>,
    news: Option<String>,
    revision: u64,
}
pub(super) struct Updates {
    state: Arc<Mutex<State>>,
    /// When the lists that follow a platform are read, once.
    due: Option<Instant>,
}
impl Default for Updates {
    fn default() -> Self {
        Self { state: Default::default(), due: Some(Instant::now() + WAIT) }
    }
}
fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads one list again and returns how many songs it has now.
fn update(path: &PathBuf, id: &str) -> Result<usize, String> {
    let text = |e: Box<dyn std::error::Error>| e.to_string();
    let origin = Store::open(path).and_then(|db| db.origin(id)).map_err(text)?.ok_or("歌单不是从平台收藏的")?;
    let songs = origin.songs().map_err(text)?;
    let db = Store::open(path).map_err(text)?;
    // It may have been deleted while the platform answered.
    if !db.known(id) {
        return Err("歌单已删除".into());
    }
    db.overwrite(id, &songs).map_err(text)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    db.set_follow(id, |f| f.updated = now).map_err(text)?;
    Ok(songs.len())
}

impl Updates {
    pub fn start(&self, path: PathBuf, ids: Vec<String>, asked: bool) {
        let mut state = lock(&self.state);
        for id in ids {
            if state.now.as_ref() != Some(&id) && !state.waiting.contains(&id) {
                state.waiting.push_back(id);
            }
        }
        state.asked |= asked;
        state.revision += 1;
        if state.now.is_some() || state.waiting.is_empty() {
            return;
        }
        state.now = state.waiting.pop_front();
        drop(state);
        let shared = self.state.clone();
        std::thread::spawn(move || loop {
            let Some(id) = lock(&shared).now.clone() else { return };
            let name = Store::open(&path).and_then(|db| db.lists()).ok().and_then(|l| l.into_iter().find(|l| l.id == id)).map(|l| l.name).unwrap_or_default();
            let result = update(&path, &id);
            let mut state = lock(&shared);
            state.revision += 1;
            let count = match result {
                Ok(count) => {
                    state.done += 1;
                    count
                }
                Err(e) => {
                    state.failed.push(format!("「{name}」{e}"));
                    0
                }
            };
            state.now = state.waiting.pop_front();
            if state.now.is_none() {
                let (done, failed) = (std::mem::take(&mut state.done), std::mem::take(&mut state.failed));
                if std::mem::take(&mut state.asked) {
                    state.news = Some(match (done, failed.first()) {
                        (1, None) => format!("已更新「{name}」，共 {count} 首"),
                        (_, None) => format!("已更新 {done} 个歌单"),
                        (0, Some(why)) => format!("更新失败：{why}"),
                        (_, Some(why)) => format!("已更新 {done} 个歌单，{} 个失败：{why}", failed.len()),
                    });
                }
            }
            drop(state);
            lx_runtime::pulse::wake();
        });
    }
    /// Reads the lists that follow their platform, once after the start.
    pub fn poll(&mut self, gate: &dyn PluginGate, path: Option<&PathBuf>) -> Option<String> {
        if self.due.is_some_and(|at| Instant::now() >= at) {
            self.due = None;
            if let Some(path) = path.filter(|_| gate.is_plugin_enabled(LIBRARY)) {
                if let Ok(db) = Store::open(path) {
                    let follows = db.follows();
                    let wanted = db.details().unwrap_or_default().into_iter().filter(|l| follows.get(&l.id).is_some_and(|f| f.auto));
                    let ids: Vec<String> = wanted.filter(|l| l.origin.as_ref().is_some_and(|o| allowed(gate, &o.source))).map(|l| l.id).collect();
                    if !ids.is_empty() {
                        self.start(path.clone(), ids, false);
                    }
                }
            }
        }
        lock(&self.state).news.take()
    }
    pub fn revision(&self) -> u64 {
        lock(&self.state).revision
    }
    /// Something the interface shows of lists has changed.
    pub fn touch(&self) {
        lock(&self.state).revision += 1;
    }
    pub fn busy(&self, id: &str) -> bool {
        let state = lock(&self.state);
        state.now.as_deref() == Some(id) || state.waiting.iter().any(|w| w == id)
    }
}
pub(super) fn allowed(gate: &dyn PluginGate, source: &str) -> bool {
    platform_plugin(source).is_ok_and(|id| gate.is_plugin_enabled(id))
}
