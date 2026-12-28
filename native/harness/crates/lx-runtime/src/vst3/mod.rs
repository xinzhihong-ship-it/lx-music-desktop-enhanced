//! VST3 effect rack for the native engine.
//!
//! One manager thread owns the plugin chain: scanning, loading, editor windows and saved states.
//! `Chain` (see `source`) renders audio through whichever chain is currently ready.
mod host;
mod source;
pub mod voice;

use crate::{process, Result};
use host::Host;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub(crate) use source::Chain;
use source::{Outcome, Processor};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

const MAX_SLOTS: usize = 16;
const MAX_FOLDERS: usize = 128;
pub const BUFFERS: [usize; 5] = [1024, 2048, 4096, 8192, 16384];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    #[serde(default)]
    pub category: String,
    /// File size and modification time. Unchanged plugins are not probed again.
    #[serde(default)]
    pub(crate) stamp: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}
impl Found {
    pub fn usable(&self) -> bool {
        self.error.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub id: String,
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    pub enabled: bool,
    #[serde(skip)]
    pub latency: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    folders: Vec<String>,
    #[serde(default)]
    slots: Vec<Slot>,
    #[serde(default = "default_buffer")]
    buffer: usize,
    #[serde(default)]
    plugins: Vec<Found>,
}
fn default_buffer() -> usize {
    4096
}
impl Default for Saved {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            slots: Vec::new(),
            buffer: default_buffer(),
            plugins: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub folders: Vec<String>,
    pub slots: Vec<Slot>,
    pub plugins: Arc<Vec<Found>>,
    pub buffer: usize,
    /// Progress text while a scan is running.
    pub scanning: Option<String>,
    pub loading: bool,
    pub active: bool,
    pub rate: u32,
    pub latency: usize,
    pub error: Option<String>,
    /// Changes with the knobs of the plugins, once they rest.
    pub turned: u32,
    /// The knobs are on disk, so that another helper can start with them.
    pub kept: bool,
}

pub enum Action {
    Scan { full: bool },
    Add(String),
    Remove(String),
    Enable(String, bool),
    Move(String, i32),
    Editor(String, bool),
    AddFolder(String),
    RemoveFolder(String),
    Buffer(usize),
}

enum Job {
    Configure,
    Editor(String, bool),
    Scan(bool),
    Save,
    Stop(Sender<()>),
}

struct Loaded {
    host: Host,
    rate: u32,
    slots: Vec<Slot>,
}
struct Shared {
    dir: PathBuf,
    view: Mutex<View>,
    loaded: Mutex<Option<Loaded>>,
    rate: AtomicU32,
    buffer: AtomicUsize,
    jobs: Mutex<Sender<Job>>,
    /// Holds the one plugin that takes the voice out, and minds its knobs.
    single: bool,
}
impl Shared {
    fn view(&self) -> MutexGuard<'_, View> {
        self.view.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn loaded(&self) -> MutexGuard<'_, Option<Loaded>> {
        self.loaded.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn send(&self, job: Job) {
        let _ = self.jobs.lock().unwrap().send(job);
    }
    fn persist(&self) -> Result<()> {
        let view = self.view();
        let saved = Saved {
            folders: view.folders.clone(),
            slots: view.slots.clone(),
            buffer: view.buffer,
            plugins: view.plugins.as_ref().clone(),
        };
        drop(view);
        std::fs::create_dir_all(&self.dir)?;
        write_atomic(&self.dir.join("rack.json"), &serde_json::to_vec(&saved)?)
    }
    fn fail(&self, error: impl Into<String>) {
        self.view().error = Some(error.into());
    }
    /// The helper died or timed out. Restarting is left to the user's next change so that a
    /// plugin which crashes on every block cannot loop.
    fn lost(&self, error: String) {
        let mut view = self.view();
        view.active = false;
        view.latency = 0;
        view.error = Some(format!("{error}，已改为直通播放。调整效果链可重新加载。"));
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, data)?;
    std::fs::rename(temp, path)?;
    Ok(())
}

impl Processor for Shared {
    fn prepare(&self, rate: u32) {
        if self.rate.swap(rate, Ordering::Relaxed) != rate {
            self.send(Job::Configure);
        }
    }
    fn process(&self, rate: u32, pcm: &mut [f32], slack: Duration) -> Outcome {
        // Never spend more than the queued audio waiting for the editor or a state save.
        let deadline = Instant::now() + slack.mul_f32(0.6);
        let mut guard = loop {
            match self.loaded.try_lock() {
                Ok(guard) => break guard,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(1))
                }
                Err(_) => return Outcome::Dry,
            }
        };
        let Some(loaded) = guard.as_mut().filter(|l| l.rate == rate) else {
            return Outcome::Dry;
        };
        let dry = pcm.to_vec();
        match loaded.host.process(pcm, Duration::from_secs(2)) {
            Ok(latency) => Outcome::Wet(latency),
            Err(e) => {
                *guard = None;
                drop(guard);
                pcm.copy_from_slice(&dry);
                self.lost(e.to_string());
                Outcome::Dry
            }
        }
    }
    fn reset(&self) {
        if let Ok(mut guard) = self.loaded.try_lock() {
            if let Some(loaded) = guard.as_mut() {
                let _ = loaded.host.request(&json!({"command": "reset"}));
            }
        }
    }
    fn buffer_frames(&self) -> usize {
        self.buffer.load(Ordering::Relaxed)
    }
}

/// Cheap to clone. The helper process stops when `close` is called or the player exits.
#[derive(Clone)]
pub struct Rack(Arc<Shared>);

impl Rack {
    pub fn open(dir: PathBuf) -> Self {
        Self::start(dir, false)
    }
    pub(crate) fn single(dir: PathBuf) -> Self {
        Self::start(dir, true)
    }
    fn start(dir: PathBuf, single: bool) -> Self {
        let mut saved: Saved = std::fs::read(dir.join("rack.json"))
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        if single {
            // Nobody wants to wonder after a start where the singer is.
            saved.slots.iter_mut().for_each(|s| s.enabled = false);
        }
        let (tx, rx) = mpsc::channel();
        let buffer = if BUFFERS.contains(&saved.buffer) {
            saved.buffer
        } else {
            default_buffer()
        };
        let shared = Arc::new(Shared {
            dir,
            view: Mutex::new(View {
                folders: saved.folders,
                slots: saved.slots,
                plugins: Arc::new(saved.plugins),
                buffer,
                ..View::default()
            }),
            loaded: Mutex::new(None),
            rate: AtomicU32::new(0),
            buffer: AtomicUsize::new(buffer),
            jobs: Mutex::new(tx),
            single,
        });
        let worker = shared.clone();
        let _ = std::thread::Builder::new()
            .name("lx-vst3-rack".into())
            .spawn(move || manage(worker, rx));
        Self(shared)
    }

    pub fn view(&self) -> View {
        self.0.view().clone()
    }

    /// True when at least one effect should be heard, so the player must route through the chain.
    pub fn wanted(&self) -> bool {
        self.0.view().slots.iter().any(|s| s.enabled)
    }

    pub(crate) fn processor(&self) -> Arc<dyn Processor> {
        self.0.clone()
    }

    /// The only plugin from now on. One that was here before has its knobs where they were.
    pub(crate) fn choose(&self, plugin: Option<&Found>) -> Result<()> {
        use std::hash::{Hash, Hasher};
        let shared = &self.0;
        let mut view = shared.view();
        view.slots = plugin
            .map(|p| {
                let mut mark = std::hash::DefaultHasher::new();
                p.path.hash(&mut mark);
                Slot { id: format!("{:016x}", mark.finish()), path: p.path.clone(), name: p.name.clone(), vendor: p.vendor.clone(), enabled: true, latency: 0 }
            })
            .into_iter()
            .collect();
        (view.error, view.kept) = (None, false);
        drop(view);
        shared.persist()?;
        self.awake();
        Ok(())
    }
    /// Loads the plugin, or lets go of it.
    pub(crate) fn switch(&self, on: bool) {
        let mut view = self.0.view();
        if view.slots.iter().all(|s| s.enabled == on) {
            return;
        }
        view.slots.iter_mut().for_each(|s| s.enabled = on);
        view.error = None;
        drop(view);
        self.awake();
    }
    fn awake(&self) {
        // Its knobs are wanted before anything is played through it.
        let _ = self.0.rate.compare_exchange(0, 48000, Ordering::Relaxed, Ordering::Relaxed);
        self.0.send(Job::Configure);
    }
    pub(crate) fn buffer(&self, frames: usize) {
        self.0.buffer.store(frames, Ordering::Relaxed);
    }
    /// The plugin and its knobs, for another helper.
    pub(crate) fn copy(&self) -> Option<(String, Option<Value>)> {
        let view = self.0.view();
        let slot = view.slots.first().filter(|_| view.kept)?;
        Some((slot.path.clone(), state_of(&self.0.dir, slot)))
    }

    pub fn close(&self) {
        let (tx, done) = mpsc::channel();
        self.0.send(Job::Stop(tx));
        let _ = done.recv_timeout(Duration::from_secs(4));
    }

    pub fn apply(&self, action: Action) -> Result<String> {
        let shared = &self.0;
        let mut message = String::from("效果链已更新");
        let mut view = shared.view();
        match action {
            Action::Scan { full } => {
                if view.scanning.is_some() {
                    return Err("正在扫描插件".into());
                }
                view.scanning = Some("正在查找插件…".into());
                view.error = None;
                drop(view);
                shared.send(Job::Scan(full));
                return Ok("开始扫描 VST3 插件".into());
            }
            Action::Editor(id, open) => {
                if !view.slots.iter().any(|s| s.id == id && s.enabled) {
                    return Err("请先启用该效果器".into());
                }
                drop(view);
                // Plugins load on demand, so the window also works before playback starts.
                if shared.rate.load(Ordering::Relaxed) == 0 {
                    shared.rate.store(48000, Ordering::Relaxed);
                }
                shared.send(Job::Configure);
                shared.send(Job::Editor(id, open));
                return Ok("正在打开插件窗口".into());
            }
            Action::AddFolder(path) => {
                let folder = Path::new(&path);
                if !folder.is_absolute() || !folder.is_dir() {
                    return Err("请选择存在的文件夹".into());
                }
                if view.folders.len() >= MAX_FOLDERS {
                    return Err("最多添加 128 个插件文件夹".into());
                }
                if !view.folders.contains(&path) {
                    view.folders.push(path);
                }
                drop(view);
                shared.persist()?;
                return self.apply(Action::Scan { full: false });
            }
            Action::RemoveFolder(path) => {
                view.folders.retain(|p| *p != path);
                drop(view);
                shared.persist()?;
                return Ok("已移除插件文件夹".into());
            }
            Action::Buffer(frames) => {
                if !BUFFERS.contains(&frames) {
                    return Err("不支持的缓冲大小".into());
                }
                view.buffer = frames;
                shared.buffer.store(frames, Ordering::Relaxed);
                drop(view);
                shared.persist()?;
                return Ok(format!("效果缓冲 {frames} 帧，下一首生效"));
            }
            Action::Add(path) => {
                // Only plugins found by a scan can be loaded, never arbitrary paths.
                let plugin = view
                    .plugins
                    .iter()
                    .find(|p| p.path == path && p.usable())
                    .cloned()
                    .ok_or("请先扫描插件，再从列表中添加")?;
                if view.slots.len() >= MAX_SLOTS {
                    return Err("效果链最多 16 个插件".into());
                }
                message = format!("已添加 {}", plugin.name);
                view.slots.push(Slot {
                    id: process::uuid()?,
                    path: plugin.path,
                    name: plugin.name,
                    vendor: plugin.vendor,
                    enabled: true,
                    latency: 0,
                });
            }
            Action::Remove(id) => {
                let i = position(&view.slots, &id)?;
                let slot = view.slots.remove(i);
                let _ = std::fs::remove_file(shared.dir.join(format!("{}.json", slot.id)));
                message = format!("已移除 {}", slot.name);
            }
            Action::Enable(id, enabled) => {
                let i = position(&view.slots, &id)?;
                view.slots[i].enabled = enabled;
            }
            Action::Move(id, delta) => {
                let i = position(&view.slots, &id)?;
                let to = (i as i64 + i64::from(delta)).clamp(0, view.slots.len() as i64 - 1);
                let slot = view.slots.remove(i);
                view.slots.insert(to as usize, slot);
            }
        }
        view.error = None;
        drop(view);
        shared.persist()?;
        shared.send(Job::Configure);
        Ok(message)
    }
}

fn position(slots: &[Slot], id: &str) -> Result<usize> {
    slots
        .iter()
        .position(|s| s.id == id)
        .ok_or_else(|| "效果器已不在链中".into())
}

struct Manager {
    shared: Arc<Shared>,
    states: BTreeMap<String, Value>,
    edited: bool,
    /// When a window of a plugin was opened last.
    opened: Option<Instant>,
    /// Knobs that may still be turning.
    turning: Option<Value>,
}
fn state_of(dir: &Path, slot: &Slot) -> Option<Value> {
    let raw = std::fs::read(dir.join(format!("{}.json", slot.id))).ok()?;
    let mut saved: Value = serde_json::from_slice(&raw).ok()?;
    (saved["path"] == slot.path.as_str() && saved["state"].is_array()).then(|| saved["state"].take())
}

fn manage(shared: Arc<Shared>, jobs: mpsc::Receiver<Job>) {
    let mut manager = Manager {
        shared,
        states: BTreeMap::new(),
        edited: false,
        opened: None,
        turning: None,
    };
    loop {
        // Closing a plugin window is not reported, so save regularly once one was opened.
        let job = if manager.edited {
            // What the knobs do to the voice is wanted soon.
            let soon = manager.shared.single && manager.opened.is_some_and(|t| t.elapsed() < Duration::from_secs(600));
            match jobs.recv_timeout(Duration::from_secs(if soon { 2 } else { 20 })) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => Job::Save,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match jobs.recv() {
                Ok(job) => job,
                Err(_) => return,
            }
        };
        match job {
            Job::Configure => {
                manager.shared.view().loading = true;
                let result = manager.configure();
                let mut view = manager.shared.view();
                view.loading = false;
                if let Err(e) = result {
                    view.error = Some(e.to_string());
                }
            }
            Job::Editor(id, open) => {
                if let Err(e) = manager.editor(&id, open) {
                    manager.shared.fail(format!("打开插件窗口失败，{e}"));
                }
            }
            Job::Scan(full) => {
                let result = manager.scan(full);
                let mut view = manager.shared.view();
                view.scanning = None;
                if let Err(e) = result {
                    view.error = Some(format!("扫描失败，{e}"));
                }
            }
            Job::Save => manager.save(!manager.shared.single),
            Job::Stop(done) => {
                manager.save(true);
                *manager.shared.loaded() = None;
                let mut view = manager.shared.view();
                view.active = false;
                view.latency = 0;
                drop(view);
                let _ = done.send(());
                return;
            }
        }
    }
}

impl Manager {
    /// `now` also keeps knobs that may still be turning.
    fn save(&mut self, now: bool) {
        let mut guard = self.shared.loaded();
        let Some(loaded) = guard.as_mut() else { return };
        let mut lost = None;
        for slot in &loaded.slots {
            match loaded
                .host
                .request(&json!({"command": "save_state", "plugin_id": slot.id}))
            {
                Ok(Ok(mut reply)) => {
                    let state = reply["state"].take();
                    if self.states.get(&slot.id) == Some(&state) {
                        self.turning = None;
                        continue;
                    }
                    if !now && self.turning.as_ref() != Some(&state) {
                        self.turning = Some(state);
                        continue;
                    }
                    self.turning = None;
                    let data = json!({"path": slot.path, "state": state});
                    let file = self.shared.dir.join(format!("{}.json", slot.id));
                    let _ = std::fs::create_dir_all(&self.shared.dir);
                    if write_atomic(&file, data.to_string().as_bytes()).is_ok() {
                        // The first time it is what the plugin started with.
                        if self.states.insert(slot.id.clone(), state).is_some() {
                            self.shared.view().turned += 1;
                        }
                    }
                }
                // Some effects have no state to save.
                Ok(Err(_)) => {}
                Err(e) => {
                    lost = Some(e.to_string());
                    break;
                }
            }
        }
        if let Some(e) = lost {
            *guard = None;
            drop(guard);
            self.shared.lost(e);
        }
    }

    fn restore(&self, slot: &Slot) -> Option<Value> {
        state_of(&self.shared.dir, slot)
    }

    fn configure(&mut self) -> Result<()> {
        let rate = self.shared.rate.load(Ordering::Relaxed);
        let slots: Vec<Slot> = self
            .shared
            .view()
            .slots
            .iter()
            .filter(|s| s.enabled)
            .cloned()
            .collect();
        if slots.is_empty() {
            self.save(true);
            *self.shared.loaded() = None;
            let mut view = self.shared.view();
            view.active = false;
            view.latency = 0;
            self.edited = false;
            return Ok(());
        }
        if rate == 0 {
            // Nothing has been played yet. Load when the sample rate is known.
            return Ok(());
        }
        let same = |a: &Slot, b: &Slot| a.id == b.id && a.path == b.path;
        if self.shared.loaded().as_ref().is_some_and(|l| {
            l.rate == rate
                && l.slots.len() == slots.len()
                && l.slots.iter().zip(&slots).all(|(a, b)| same(a, b))
        }) {
            return Ok(());
        }
        self.save(true);
        let specs: Vec<Value> = slots
            .iter()
            .map(|s| {
                json!({
                    "id": s.id, "path": s.path, "sample_rate": rate,
                    "block_size": source::BLOCK, "state": self.restore(s),
                })
            })
            .collect();
        // Load in a second helper so the current chain keeps playing until the new one is ready.
        let mut host = Host::start(&host::executable()?)?;
        let reply = host
            .request(&json!({"command": "load_chain", "plugins": specs}))?
            .map_err(|e| format!("加载效果链失败，{e}"))?;
        if self.shared.single {
            self.set_up(&mut host, &slots[0]);
        }
        let mut latencies = BTreeMap::new();
        for plugin in reply["plugins"].as_array().into_iter().flatten() {
            if let Some(id) = plugin["id"].as_str() {
                latencies.insert(
                    id.to_owned(),
                    plugin["latency_samples"].as_u64().unwrap_or(0) as usize,
                );
            }
        }
        let old = self.shared.loaded().replace(Loaded { host, rate, slots });
        drop(old);
        let mut view = self.shared.view();
        for slot in &mut view.slots {
            slot.latency = latencies.get(&slot.id).copied().unwrap_or(0);
        }
        view.rate = rate;
        view.latency = latencies.values().sum();
        view.active = true;
        view.error = None;
        drop(view);
        if self.shared.single {
            // What it says about its knobs right after the start is where changes are counted from.
            self.states.clear();
            self.save(true);
            self.shared.view().kept = true;
        }
        Ok(())
    }

    /// A plugin that is here for the first time leaves the voice in. Most have a switch for it.
    fn set_up(&self, host: &mut Host, slot: &Slot) {
        if self.restore(slot).is_some() {
            return;
        }
        let Ok(Ok(all)) = host.request(&json!({"command": "parameters", "plugin_id": slot.id})) else { return };
        for (id, value) in voice::knobs(&all) {
            let _ = host.request(&json!({"command": "set_parameter", "plugin_id": slot.id, "id": id, "value": value}));
        }
        // They arrive with the next sound.
        let mut nothing = vec![0f32; source::BLOCK * 2];
        for _ in 0..4 {
            let _ = host.process(&mut nothing, Duration::from_secs(5));
        }
    }

    fn editor(&mut self, id: &str, open: bool) -> Result<()> {
        let mut guard = self.shared.loaded();
        let loaded = guard.as_mut().ok_or("效果链尚未加载")?;
        let reply = loaded
            .host
            .request(&json!({"command": "editor", "plugin_id": id, "open": open}));
        match reply {
            Ok(result) => {
                result?;
                self.edited |= open;
                if open {
                    self.opened = Some(Instant::now());
                }
            }
            Err(e) => {
                *guard = None;
                drop(guard);
                self.shared.lost(e.to_string());
                return Ok(());
            }
        }
        drop(guard);
        if !open {
            self.save(true);
        }
        Ok(())
    }

    fn scan(&mut self, full: bool) -> Result<()> {
        let executable = host::executable()?;
        let mut folders = system_folders();
        folders.extend(self.shared.view().folders.iter().map(PathBuf::from));
        let paths = find_plugins(&folders);
        let known: BTreeMap<String, Found> = self
            .shared
            .view()
            .plugins
            .iter()
            .map(|p| (p.path.clone(), p.clone()))
            .collect();
        let mut found = Vec::with_capacity(paths.len());
        for (i, path) in paths.iter().enumerate() {
            let text = path.to_string_lossy().into_owned();
            let stamp = stamp(path);
            let title = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            // One that failed may work now, for example when what it needs is running. Only waiting for it again is too long.
            let settled = |p: &&Found| p.usable() || p.error == host::SILENT;
            if let Some(old) = known.get(&text).filter(|p| !full && p.stamp == stamp).filter(settled) {
                found.push(old.clone());
                continue;
            }
            self.shared.view().scanning = Some(format!("{} / {}  {title}", i + 1, paths.len()));
            // One helper per plugin, so a broken plugin only fails its own probe.
            let probe = Host::start(&executable)
                .and_then(|mut host| host.request(&json!({"command": "probe", "path": text})));
            found.push(match probe {
                Ok(Ok(details)) => {
                    let info = &details["info"];
                    let field = |key: &str| info[key].as_str().unwrap_or_default().to_owned();
                    let name = field("name");
                    Found {
                        path: text,
                        name: if name.is_empty() { title } else { name },
                        vendor: field("vendor"),
                        category: field("category"),
                        stamp,
                        error: String::new(),
                    }
                }
                Ok(Err(e)) => failed(text, title, stamp, e),
                Err(e) => failed(text, title, stamp, e.to_string()),
            });
            if found.len() % 8 == 0 {
                self.shared.view().plugins = Arc::new(found.clone());
            }
        }
        found.sort_by_key(|p| (!p.usable(), p.name.to_lowercase()));
        self.shared.view().plugins = Arc::new(found);
        self.shared.persist()
    }
}

fn failed(path: String, name: String, stamp: String, error: String) -> Found {
    Found {
        path,
        name,
        stamp,
        error,
        ..Found::default()
    }
}

fn stamp(path: &Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    let time = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    format!("{}-{time}", meta.len())
}

fn system_folders() -> Vec<PathBuf> {
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    if cfg!(windows) {
        let common =
            env("CommonProgramFiles").unwrap_or_else(|| r"C:\Program Files\Common Files".into());
        std::iter::once(common.join("VST3"))
            .chain(env("LOCALAPPDATA").map(|p| p.join(r"Programs\Common\VST3")))
            .collect()
    } else if cfg!(target_os = "macos") {
        std::iter::once(PathBuf::from("/Library/Audio/Plug-Ins/VST3"))
            .chain(env("HOME").map(|p| p.join("Library/Audio/Plug-Ins/VST3")))
            .collect()
    } else {
        ["/usr/lib/vst3", "/usr/local/lib/vst3"]
            .iter()
            .map(PathBuf::from)
            .chain(env("HOME").map(|p| p.join(".vst3")))
            .collect()
    }
}

fn find_plugins(folders: &[PathBuf]) -> Vec<PathBuf> {
    let is_plugin = |p: &Path| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vst3"))
    };
    let mut pending: Vec<PathBuf> = folders.to_vec();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    while let Some(path) = pending.pop() {
        let Ok(real) = path.canonicalize() else {
            continue;
        };
        if seen.len() > 20_000 || !seen.insert(real) {
            continue;
        }
        if is_plugin(&path) {
            out.push(path);
            continue;
        }
        for entry in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let child = entry.path();
            if child.is_dir() || is_plugin(&child) {
                pending.push(child);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
    };

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lx-{name}-{}", process::uuid().unwrap()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn helper_protocol_audio_and_plugin_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        let server = std::thread::spawn(move || {
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "{\"command\":\"process_binary\",\"frames\":2}\n");
            let mut pcm = [0u8; 16];
            reader.read_exact(&mut pcm).unwrap();
            writeln!(peer, "{}", json!({"ok":true,"result":{"latency_samples":32,"binary_bytes":16}})).unwrap();
            for chunk in pcm.chunks(4) {
                let v = f32::from_le_bytes(chunk.try_into().unwrap()) * 2.;
                peer.write_all(&v.to_le_bytes()).unwrap();
            }
            line.clear();
            reader.read_line(&mut line).unwrap();
            writeln!(peer, "{}", json!({"ok":false,"error":"no editor"})).unwrap();
        });
        let mut host = Host::from_stream(client).unwrap();
        let mut pcm = [0.1, 0.2, f32::NAN, 0.4];
        assert_eq!(host.process(&mut pcm, Duration::from_secs(2)).unwrap(), 32);
        assert_eq!(pcm, [0.2, 0.4, 0., 0.8]);
        let reply = host.request(&json!({"command": "editor"})).unwrap();
        assert_eq!(reply.unwrap_err(), "no editor");
        server.join().unwrap();
        assert!(host.process(&mut pcm, Duration::from_secs(1)).is_err());
    }

    #[test]
    fn only_scanned_plugins_load_and_chain_order_persists() {
        let dir = folder("rack");
        let found = |n: &str| Found { path: format!("C:/{n}.vst3"), name: n.into(), ..Found::default() };
        let mut bad = found("bad");
        bad.error = "crash".into();
        let saved = Saved { plugins: vec![found("eq"), found("comp"), bad], ..Saved::default() };
        std::fs::write(dir.join("rack.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let rack = Rack::open(dir.clone());
        assert!(!rack.wanted());
        for path in ["C:/other.dll", "C:/bad.vst3"] {
            assert!(rack.apply(Action::Add(path.into())).is_err());
        }
        rack.apply(Action::Add("C:/eq.vst3".into())).unwrap();
        rack.apply(Action::Add("C:/comp.vst3".into())).unwrap();
        let slots = rack.view().slots;
        rack.apply(Action::Move(slots[1].id.clone(), -1)).unwrap();
        rack.apply(Action::Enable(slots[0].id.clone(), false)).unwrap();
        assert!(rack.apply(Action::Editor(slots[0].id.clone(), true)).is_err());
        assert!(rack.apply(Action::Buffer(77)).is_err());
        rack.close();
        let view = Rack::open(dir.clone()).view();
        let names: Vec<_> = view.slots.iter().map(|s| (s.name.as_str(), s.enabled)).collect();
        assert_eq!(names, [("comp", true), ("eq", false)]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_bundles_without_entering_them() {
        let dir = folder("scan");
        std::fs::create_dir_all(dir.join("Vendor/Big.vst3/Contents/x86_64-win")).unwrap();
        std::fs::write(dir.join("Vendor/Big.vst3/Contents/x86_64-win/Big.vst3"), "").unwrap();
        std::fs::write(dir.join("small.VST3"), "").unwrap();
        std::fs::write(dir.join("readme.txt"), "").unwrap();
        assert_eq!(
            find_plugins(std::slice::from_ref(&dir)),
            [dir.join("Vendor/Big.vst3"), dir.join("small.VST3")]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Set LX_VST3_HOST_PATH and LX_VST3_TEST_PLUGIN to run a real effect.
    #[test]
    #[ignore = "needs a local VST3 effect"]
    fn real_plugin_renders_and_restores_state() {
        let path = std::env::var("LX_VST3_TEST_PLUGIN").unwrap();
        let dir = folder("real");
        let saved = Saved {
            plugins: vec![Found { path: path.clone(), name: "test".into(), ..Found::default() }],
            ..Saved::default()
        };
        std::fs::write(dir.join("rack.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let rack = Rack::open(dir.clone());
        rack.apply(Action::Add(path)).unwrap();
        let tone: Vec<f32> = (0..48000 * 4)
            .flat_map(|i| [(i as f32 * 0.05).sin() * 0.3; 2])
            .collect();
        let input = rodio::buffer::SamplesBuffer::new(2, 48000, tone);
        rack.processor().prepare(48000);
        let until = Instant::now() + Duration::from_secs(40);
        while !rack.view().active {
            assert!(rack.view().error.is_none(), "{:?}", rack.view().error);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(50));
        }
        let started = Instant::now();
        let mut chain = Chain::new(input, rack.processor()).ok().unwrap();
        let (mut n, mut peak) = (0usize, 0f32);
        for v in chain.by_ref() {
            assert!(v.is_finite());
            peak = peak.max(v.abs());
            n += 1;
        }
        println!(
            "frames {} peak {peak} latency {} render {:?}",
            n / 2,
            rack.view().latency,
            started.elapsed()
        );
        assert!(rack.view().active && rack.view().error.is_none());
        assert!(peak > 0.001 && n / 2 >= 48000 * 4);
        let id = rack.view().slots[0].id.clone();
        rack.close();
        assert!(dir.join(format!("{id}.json")).is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
