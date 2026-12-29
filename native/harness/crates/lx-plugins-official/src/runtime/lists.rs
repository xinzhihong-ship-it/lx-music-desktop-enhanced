//! Lists that follow a playlist of a platform. Part of the official plugin `library.native-sqlite`.
use super::platform_plugin;
use lx_contract::PluginGate;
use lx_runtime::lists::Refreshed;
use lx_runtime::store::Store;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub(super) const LIBRARY: &str = "library.native-sqlite";
/// Lets the window appear and the first song start before old lists are read again.
const WAIT: Duration = Duration::from_secs(4);

/// Behind the news that a list which followed its platform no longer does.
pub(super) const STOPPED: &str = "已停止和平台同步，想恢复可在菜单里重新勾选";

#[derive(Clone)]
struct Job {
    id: String,
    /// `Follow::cut` when it was asked for.
    cut: u64,
    /// Because the list follows its platform, and only as long as it does.
    auto: bool,
    /// Asked for by the user, who wants to hear how it went.
    asked: bool,
}
#[derive(Default)]
struct State {
    waiting: VecDeque<Job>,
    now: Option<Job>,
    done: usize,
    failed: Vec<String>,
    /// Why lists could not be read the last time.
    trouble: HashMap<String, String>,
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

/// Reads one list again and returns what became of it and how many songs the platform sent.
fn update(path: &PathBuf, id: &str, shared: &Mutex<State>) -> Result<(Refreshed, usize), String> {
    let text = |e: Box<dyn std::error::Error>| e.to_string();
    let origin = Store::open(path).and_then(|db| db.origin(id)).map_err(text)?.ok_or("歌单不是从平台收藏的")?;
    let songs = origin.songs().map_err(text)?;
    let db = Store::open(path).map_err(text)?;
    // The user may have asked for the same while the platform answered.
    let job = lock(shared).now.clone().ok_or("更新已取消")?;
    Ok((db.refresh(id, &songs, job.cut, job.auto).map_err(text)?, songs.len()))
}

impl Updates {
    pub fn start(&self, path: PathBuf, ids: Vec<String>, auto: bool, asked: bool) {
        let follows = Store::open(&path).map(|db| db.follows()).unwrap_or_default();
        let mut state = lock(&self.state);
        for id in ids {
            let new = Job { cut: follows.get(&id).map_or(0, |f| f.cut), id, auto, asked };
            let State { now, waiting, .. } = &mut *state;
            // One that began before songs were taken out will not be written, so it does not stand for this one.
            match now.iter_mut().chain(waiting.iter_mut()).find(|j| j.id == new.id && j.cut == new.cut) {
                Some(job) => {
                    job.auto &= auto;
                    job.asked |= asked;
                }
                None => {
                    waiting.retain(|j| j.id != new.id);
                    waiting.push_back(new);
                }
            }
        }
        state.revision += 1;
        if state.now.is_some() || state.waiting.is_empty() {
            return;
        }
        state.now = state.waiting.pop_front();
        drop(state);
        let shared = self.state.clone();
        std::thread::spawn(move || loop {
            let Some(id) = lock(&shared).now.as_ref().map(|j| j.id.clone()) else { return };
            let name = Store::open(&path).and_then(|db| db.lists()).ok().and_then(|l| l.into_iter().find(|l| l.id == id)).map(|l| l.name).unwrap_or_default();
            let result = update(&path, &id, &shared);
            // Another device took songs out meanwhile, and the list still follows: once more, with what is known now.
            let again = matches!(result, Ok((Refreshed::Stale, _))).then(|| Store::open(&path).ok()?.follows().remove(&id).filter(|f| f.auto)).flatten();
            let mut state = lock(&shared);
            state.revision += 1;
            let job = state.now.take();
            let asked = job.as_ref().is_some_and(|j| j.asked);
            let (mut count, mut stopped) = (0, false);
            match result {
                Ok((Refreshed::Done, n)) => {
                    state.trouble.remove(&id);
                    state.done += usize::from(asked);
                    count = n;
                }
                Ok((Refreshed::Stopped, _)) => {
                    state.trouble.remove(&id);
                    stopped = true;
                }
                Ok((Refreshed::Stale, _)) => {
                    if let (Some(f), Some(job)) = (again, job.filter(|j| j.auto && !state.waiting.iter().any(|w| w.id == j.id))) {
                        state.waiting.push_back(Job { cut: f.cut, ..job });
                    }
                }
                Err(e) => {
                    if asked {
                        state.failed.push(format!("「{name}」{e}"));
                    }
                    state.trouble.insert(id, e);
                }
            }
            state.now = state.waiting.pop_front();
            if !state.now.iter().chain(&state.waiting).any(|j| j.asked) {
                let (done, failed) = (std::mem::take(&mut state.done), std::mem::take(&mut state.failed));
                if done > 0 || !failed.is_empty() {
                    state.news = Some(match (done, failed.first()) {
                        (1, None) => format!("已更新「{name}」，共 {count} 首"),
                        (_, None) => format!("已更新 {done} 个歌单"),
                        (0, Some(why)) => format!("更新失败：{why}"),
                        (_, Some(why)) => format!("已更新 {done} 个歌单，{} 个失败：{why}", failed.len()),
                    });
                }
            }
            if stopped {
                state.news = Some(format!("「{name}」的歌曲在其他设备上移除过，{STOPPED}"));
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
                    let mut ids = Vec::new();
                    for (id, origin) in wanted.filter_map(|l| Some((l.id, l.origin?))) {
                        match closed(gate, &origin.source) {
                            Some(why) => self.fail(&id, why),
                            None => ids.push(id),
                        }
                    }
                    if !ids.is_empty() {
                        self.start(path.clone(), ids, true, false);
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
        state.now.iter().chain(&state.waiting).any(|j| j.id == id)
    }
    /// Why the platform of a list could not be read the last time.
    pub fn trouble(&self, id: &str) -> String {
        lock(&self.state).trouble.get(id).cloned().unwrap_or_default()
    }
    pub fn fail(&self, id: &str, why: String) {
        lock(&self.state).trouble.insert(id.into(), why);
        self.touch();
    }
    pub fn forget_trouble(&self, id: &str) {
        lock(&self.state).trouble.remove(id);
        self.touch();
    }
}
/// Why a platform cannot be asked.
pub(super) fn closed(gate: &dyn PluginGate, source: &str) -> Option<String> {
    (!allowed(gate, source)).then(|| format!("{}插件已停用，请在插件中心启用", lx_runtime::catalog::platform_label(source)))
}
pub(super) fn allowed(gate: &dyn PluginGate, source: &str) -> bool {
    platform_plugin(source).is_ok_and(|id| gate.is_plugin_enabled(id))
}
