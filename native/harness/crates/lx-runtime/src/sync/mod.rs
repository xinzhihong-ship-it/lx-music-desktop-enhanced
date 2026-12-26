//! Sync of song lists and "不喜欢" rules between devices, compatible with the desktop and phone
//! versions of LX Music. One computer serves, the others connect to it.
mod client;
mod cloud;
mod copying;
pub mod data;
mod part;
mod server;
mod session;
mod extras;
mod far;
pub mod wire;

use crate::{dislike::Rules, secret, store::{revision, writing, Store}, Result};
pub use cloud::{Cloud, CloudView, SourceScript};
pub use copying::{NewSettings, SETTINGS};
pub use extras::{NewThing, Thing, PLUGIN, SOURCE};
pub use far::Invite;
use data::{now_ms, Lists, Mode};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use part::Part;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use session::Session;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const PORT: u16 = 23332;
const KEPT: usize = 12;
const SYNCING: &str = "正在同步…";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    Off,
    Server,
    Client,
}
/// A device that was let in with a code.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Device {
    name: String,
    mobile: bool,
    /// As it says itself: computer, phone, car or mobile. Empty for the original player.
    kind: String,
    key: String,
    last: u64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    client_id: String,
    key: String,
    name: String,
    kind: String,
}
/// A copy of the lists from before a merge, or of the settings from before others took their place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub id: u64,
    pub reason: String,
    pub lists: usize,
    pub songs: usize,
    #[serde(default)]
    pub settings: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    role: Role,
    port: u16,
    host: String,
    server_id: String,
    devices: BTreeMap<String, Device>,
    servers: BTreeMap<String, Known>,
    history: Vec<Kept>,
    last_sync: u64,
    kinds: extras::Kinds,
    /// Settings are copied unless this is set, also after an update from a version without them.
    no_settings: bool,
    left_out: std::collections::BTreeSet<String>,
    /// Devices in other networks may come too.
    remote: bool,
    /// Own relay for that; empty for the public ones.
    relay: String,
    far_key: String,
    /// What other devices call this one, if the user chose a name.
    name: String,
}
#[derive(Default)]
struct Status {
    running: bool,
    message: String,
    addresses: Vec<String>,
    code: String,
    needs_code: bool,
    /// Name of the server this computer is connected to.
    server: String,
    /// For other networks: starting, on, offline or what went wrong, then the key and the relay to find this one.
    far: String,
    far_id: String,
    relay: String,
    /// How this client reaches its server.
    way: Way,
}
/// Direct in the own network, or through a tunnel that knows whether it needs the relay.
#[derive(Default)]
enum Way {
    #[default]
    Near,
    Far(Arc<std::sync::atomic::AtomicU8>),
}
struct Choice {
    device: String,
    kind: &'static str,
    answer: SyncSender<Option<Mode>>,
}
type Cache<T> = Option<(u64, T)>;

struct Core {
    db: PathBuf,
    folder: PathBuf,
    config: Mutex<Config>,
    status: Mutex<Status>,
    sessions: Mutex<Vec<Arc<Session>>>,
    lists: Mutex<Cache<Lists>>,
    rules: Mutex<Cache<Rules>>,
    turn: Mutex<()>,
    choice: Mutex<Option<Choice>>,
    generation: AtomicU64,
    /// The sources and plugins of this device while a connected one asks for them, and those that came.
    things: Mutex<Option<Vec<Thing>>>,
    new_things: Mutex<Vec<NewThing>>,
    things_changed: AtomicU64,
    /// How often the user asked for a new code.
    codes_asked: AtomicU64,
    /// Which way everything goes at the next meeting with a device.
    wishes: Mutex<BTreeMap<String, copying::Toward>>,
    settings: Mutex<copying::Settings>,
    kind: Mutex<&'static str>,
    /// Stops the current server or client.
    stop: Mutex<Arc<AtomicBool>>,
    /// Ends what waits for other networks.
    far: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// The invitation that was drawn last, and its picture.
    drawn: Mutex<(String, String)>,
}

impl Core {
    fn message(&self, text: &str) {
        lock(&self.status).message = text.into();
    }
    fn synced(&self) {
        {
            // A part that failed or was cancelled has said so.
            let mut status = lock(&self.status);
            if status.message == SYNCING {
                status.message.clear();
            }
        }
        self.configure(|c| c.last_sync = now_ms());
    }
    fn configure<T>(&self, change: impl FnOnce(&mut Config) -> T) -> T {
        let mut config = lock(&self.config);
        let result = change(&mut config);
        let saved = serde_json::to_vec(&*config).map_err(Into::into).and_then(|d| secret::write_private(&self.folder.join("config.json"), &d));
        drop(config);
        if let Err(e) = saved {
            self.message(&format!("无法保存同步设置：{e}"));
        }
        result
    }

    fn read<T: Part>(&self) -> Result<T> {
        let _writing = writing();
        let mut cache = lock(T::cache(self));
        if let Some((_, value)) = cache.as_ref().filter(|(at, _)| *at == revision()) {
            return Ok(value.clone());
        }
        let value = T::load(&Store::open(&self.db)?)?;
        *cache = Some((revision(), value.clone()));
        Ok(value)
    }
    /// Change local data. With `keep`, a copy is kept first when something would disappear.
    fn edit<T: Part>(&self, keep: Option<&str>, change: impl FnOnce(&T) -> Result<T>) -> Result<()> {
        let writing = writing();
        let db = Store::open(&self.db)?;
        let mut cache = lock(T::cache(self));
        let old = match cache.take() {
            Some((at, value)) if at == revision() => value,
            _ => T::load(&db)?,
        };
        let new = change(&old)?;
        if new != old {
            if let Some(name) = keep.filter(|_| old.loses(&new)) {
                self.keep(&db, &format!("与「{name}」同步前"))?;
            }
            new.save(&old, &db, &writing)?;
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        *cache = Some((revision(), new));
        Ok(())
    }

    fn write(&self, path: PathBuf, value: &Value) -> Result<()> {
        let mut out = GzEncoder::new(Vec::new(), Compression::fast());
        serde_json::to_writer(&mut out, value)?;
        secret::write_private(&path, &out.finish()?)
    }
    fn open(&self, path: PathBuf) -> Result<Value> {
        let mut text = String::new();
        GzDecoder::new(std::fs::File::open(path)?).read_to_string(&mut text)?;
        Ok(serde_json::from_str(&text)?)
    }
    fn snapshot(&self, id: &str, part: &str) -> PathBuf {
        self.folder.join("devices").join(format!("{}-{part}.gz", crate::catalog::md5_hex(id.as_bytes())))
    }
    /// What a device had when it was last connected: the base of the next merge.
    fn remember<T: Part>(&self, id: &str, known: &T) {
        if let Err(e) = self.write(self.snapshot(id, T::NAME), &known.to_remote()) {
            self.message(&format!("无法保存同步记录：{e}"));
        }
    }
    fn recall<T: Part>(&self, id: &str) -> Option<T> {
        self.open(self.snapshot(id, T::NAME)).ok().map(|v| T::from_remote(&v))
    }
    fn forget(&self, id: &str) {
        for part in [Lists::NAME, Rules::NAME, SOURCE, PLUGIN] {
            let _ = std::fs::remove_file(self.snapshot(id, part));
        }
    }

    fn kept(&self, id: u64) -> PathBuf {
        self.folder.join("history").join(format!("{id}.gz"))
    }
    fn keep(&self, db: &Store, reason: &str) -> Result<()> {
        let (lists, rules) = (Lists::load(db)?, Rules::load(db));
        let entry = Kept { reason: reason.into(), lists: lists.user.len() + 2, songs: lists.songs(), ..Default::default() };
        self.record(&json!({ "lists": lists.to_value(), "rules": rules.text() }), entry)
    }
    fn record(&self, saved: &Value, mut entry: Kept) -> Result<()> {
        let taken = lock(&self.config).history.last().map_or(0, |k| k.id);
        entry.id = now_ms().max(taken + 1);
        self.write(self.kept(entry.id), saved)?;
        let old = self.configure(|c| {
            c.history.push(entry);
            let extra = c.history.len().saturating_sub(KEPT);
            c.history.drain(..extra).map(|k| k.id).collect::<Vec<_>>()
        });
        old.into_iter().for_each(|id| drop(std::fs::remove_file(self.kept(id))));
        Ok(())
    }

    /// Let the user choose how two devices that both have data are joined.
    fn ask(&self, device: &str, kind: &'static str, gone: &dyn Fn() -> bool) -> Result<Mode> {
        let (answer, wait) = sync_channel(1);
        *lock(&self.choice) = Some(Choice { device: device.into(), kind, answer });
        loop {
            let result = match wait.recv_timeout(Duration::from_millis(400)) {
                Err(RecvTimeoutError::Timeout) if !gone() => continue,
                Ok(mode) => mode.ok_or("已取消同步"),
                // Another question took the place of this one, or the device is gone.
                Err(_) => Err("设备已断开"),
            };
            if gone() {
                let mut choice = lock(&self.choice);
                if choice.as_ref().is_some_and(|c| c.device == device && c.kind == kind) {
                    *choice = None;
                }
            }
            return Ok(result?);
        }
    }

    fn enter(&self, session: &Arc<Session>) {
        lock(&self.sessions).push(session.clone());
    }
    fn leave(&self, session: &Arc<Session>) {
        session.save(self);
        let mut sessions = lock(&self.sessions);
        sessions.retain(|s| !Arc::ptr_eq(s, session));
        if sessions.is_empty() {
            // Without a connection nobody needs the copy in memory.
            *lock(&self.lists) = None;
            *lock(&self.rules) = None;
        }
    }
}

/// Pings, a new code every three minutes, and the records on disk.
fn tick(core: &Core, stop: &AtomicBool, server: bool) {
    let mut seconds = 0u32;
    while !stop.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(500));
        seconds += 1;
        if seconds % 10 == 0 {
            let sessions = lock(&core.sessions).clone();
            sessions.iter().for_each(|s| s.save(core));
        }
        if server && seconds % 50 == 0 {
            let sessions = lock(&core.sessions).clone();
            sessions.iter().for_each(|s| s.peer.ping(s.mobile));
        }
        if server && seconds % 360 == 0 {
            let mut status = lock(&core.status);
            if !status.code.is_empty() {
                status.code = wire::new_code();
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    /// computer, phone, car, or mobile for one of the last two.
    pub kind: String,
    pub connected: bool,
    /// Settings can be copied from and to it.
    pub copies: bool,
    pub last: u64,
}
#[derive(Clone, Debug, Default)]
pub struct View {
    pub role: Role,
    pub port: u16,
    pub running: bool,
    pub message: String,
    pub addresses: Vec<String>,
    pub code: String,
    pub devices: Vec<DeviceView>,
    pub host: String,
    pub server: String,
    pub needs_code: bool,
    pub choice: Option<(String, &'static str)>,
    pub history: Vec<Kept>,
    pub last_sync: u64,
    /// Devices from other networks may come, see `Status::far` for how that goes.
    pub remote: bool,
    pub far: String,
    /// The own relay.
    pub relay: String,
    /// near, direct or relay, once a client is connected.
    pub way: &'static str,
}

pub struct Sync {
    core: Arc<Core>,
    pub cloud: Option<Arc<Cloud>>,
}
impl Sync {
    /// Continues in the role it had before.
    pub fn open(db: PathBuf, folder: PathBuf, devices: bool, cloud: bool) -> Self {
        let config: Config = std::fs::read(folder.join("config.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        let core = Arc::new(Core {
            db,
            folder,
            config: Mutex::new(config),
            status: Mutex::default(),
            sessions: Mutex::default(),
            lists: Mutex::default(),
            rules: Mutex::default(),
            turn: Mutex::default(),
            choice: Mutex::default(),
            generation: AtomicU64::new(0),
            things: Mutex::default(),
            new_things: Mutex::default(),
            things_changed: AtomicU64::new(0),
            codes_asked: AtomicU64::new(0),
            wishes: Mutex::default(),
            settings: Mutex::default(),
            kind: Mutex::new("computer"),
            stop: Mutex::default(),
            far: Mutex::default(),
            drawn: Mutex::default(),
        });
        let this = Self { cloud: cloud.then(|| Cloud::open(core.clone())), core };
        if devices {
            this.start(None);
        }
        this
    }
    fn start(&self, code: Option<String>) {
        self.stop();
        let core = self.core.clone();
        let stop = Arc::new(AtomicBool::new(false));
        *lock(&core.stop) = stop.clone();
        let (role, port, host) = {
            let c = lock(&core.config);
            (c.role, c.port, c.host.clone())
        };
        match role {
            Role::Off => return,
            Role::Server => drop(std::thread::spawn(move || server::run(&core, &stop, if port == 0 { PORT } else { port }))),
            Role::Client => drop(std::thread::spawn(move || client::run(&core, &stop, &host, code))),
        }
        self.start_far();
        let (core, stop) = (self.core.clone(), lock(&self.core.stop).clone());
        std::thread::spawn(move || tick(&core, &stop, role == Role::Server));
    }
    /// Waits for devices from other networks, if this is a server and the user wants them.
    fn start_far(&self) {
        let core = &self.core;
        if let Some(old) = lock(&core.far).take() {
            old.notify_one();
        }
        {
            let mut status = lock(&core.status);
            (status.far, status.far_id, status.relay) = Default::default();
        }
        let port = self.port();
        let c = lock(&core.config);
        if c.role != Role::Server || !c.remote {
            return;
        }
        drop(c);
        let end = Arc::new(tokio::sync::Notify::new());
        *lock(&core.far) = Some(end.clone());
        let (core, stop) = (core.clone(), lock(&core.stop).clone());
        std::thread::spawn(move || far::serve(&core, &stop, &end, port));
    }
    /// Whether devices from other networks may come, and over which relay. `None` keeps the relay.
    pub fn remote(&self, on: bool, relay: Option<&str>) -> Result<()> {
        let relay = relay.map(str::trim);
        if let Some(url) = relay.filter(|r| !r.is_empty()) {
            far::relay(url)?;
        }
        let changed = self.core.configure(|c| {
            let before = (c.remote, c.relay.clone());
            c.remote = on;
            if let Some(url) = relay {
                c.relay = url.into();
            }
            before != (c.remote, c.relay.clone())
        });
        if changed {
            self.start_far();
        }
        Ok(())
    }
    /// What the code to scan says while this is a server.
    fn invite(&self) -> Option<Invite> {
        let (port, name) = (self.port(), self.core.name());
        let status = lock(&self.core.status);
        let config = lock(&self.core.config);
        (status.running && config.role == Role::Server).then(|| Invite {
            name,
            server: config.server_id.clone(),
            code: status.code.clone(),
            near: status.addresses.iter().take(3).map(|a| format!("{a}:{port}")).collect(),
            far: status.far_id.clone(),
            relay: status.relay.clone(),
        })
    }
    /// The invitation as a link, and as a code to scan (`qr::rows`).
    pub fn invitation(&self) -> (String, String) {
        let Some(text) = self.invite().map(|i| i.text()) else { return Default::default() };
        let mut drawn = lock(&self.core.drawn);
        if drawn.0 != text {
            *drawn = (text.clone(), crate::qr::rows(&text).unwrap_or_default());
        }
        drawn.clone()
    }
    /// Ends every connection. What each device has stays on disk for the next one.
    pub fn stop(&self) {
        let core = &self.core;
        lock(&core.stop).store(true, Ordering::Release);
        if let Some(far) = lock(&core.far).take() {
            far.notify_one();
        }
        *lock(&core.choice) = None;
        for session in lock(&core.sessions).clone() {
            session.save(core);
            session.peer.close(wire::NORMAL);
        }
        let port = lock(&core.config).port;
        let old = std::mem::take(&mut *lock(&core.status));
        if !old.code.is_empty() {
            // Wakes a server that waits for the next connection.
            let port = if port == 0 { PORT } else { port };
            let _ = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300));
        }
    }
    pub fn serve(&self, enabled: bool, port: u16) -> Result<()> {
        if enabled && port == 0 {
            return Err("请输入 1 到 65535 之间的端口".into());
        }
        // The old port is needed to wake the old server.
        self.stop();
        self.core.configure(|c| {
            c.role = if enabled { Role::Server } else { Role::Off };
            if enabled {
                c.port = port;
            }
        });
        self.start(None);
        Ok(())
    }
    /// The port others use, also while this computer is no server.
    pub fn port(&self) -> u16 {
        Some(lock(&self.core.config).port).filter(|p| *p != 0).unwrap_or(PORT)
    }
    pub fn set_port(&self, port: u16) -> Result<()> {
        if lock(&self.core.config).role == Role::Server {
            return self.serve(true, port);
        }
        self.core.configure(|c| c.port = port);
        Ok(())
    }
    /// `way` is take, give or both: whether this device becomes like the other one, or the other way round. `None` asks
    /// if both have something.
    pub fn connect(&self, host: &str, code: &str, way: Option<&str>) -> Result<()> {
        let mut code = code.trim().to_owned();
        let host = match Invite::read(host) {
            Some(invite) => {
                if code.is_empty() {
                    code = invite.code.clone();
                }
                // The code lets in once. Later the key is enough.
                Invite { code: String::new(), ..invite }.text()
            }
            None => wire::Address::parse(host)?.url(""),
        };
        self.aim("", way)?;
        self.stop();
        self.core.configure(|c| {
            c.role = Role::Client;
            c.host = host;
        });
        self.start(Some(code).filter(|c| !c.is_empty()));
        Ok(())
    }
    pub fn disconnect(&self) {
        self.stop();
        self.core.configure(|c| c.role = Role::Off);
    }
    pub fn refresh_code(&self) -> Result<()> {
        let mut status = lock(&self.core.status);
        if !status.running || status.code.is_empty() {
            return Err("同步服务没有运行".into());
        }
        status.code = wire::new_code();
        self.core.codes_asked.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        self.core.configure(|c| c.devices.remove(id)).ok_or("找不到该设备")?;
        for session in lock(&self.core.sessions).clone().iter().filter(|s| s.id == id) {
            session.peer.close(wire::NORMAL);
        }
        self.core.forget(id);
        Ok(())
    }
    /// `None` cancels.
    pub fn choose(&self, mode: Option<&str>) -> Result<()> {
        let mode = mode.map(|m| Mode::parse(m).ok_or("未知的同步方式")).transpose()?;
        let choice = lock(&self.core.choice).take().ok_or("没有等待选择的同步")?;
        let _ = choice.answer.send(mode);
        Ok(())
    }
    /// Bring back the lists of an earlier moment, here and on every connected device.
    pub fn restore(&self, id: u64) -> Result<()> {
        let core = &self.core;
        let entry = lock(&core.config).history.iter().find(|k| k.id == id).cloned().ok_or("找不到该备份")?;
        let saved = core.open(core.kept(id))?;
        if entry.settings {
            return self.restore_settings(&saved);
        }
        {
            let _writing = writing();
            core.keep(&Store::open(&core.db)?, "恢复备份前")?;
        }
        core.edit::<Lists>(None, |_| Ok(Lists::from_value(&saved["lists"])))?;
        core.edit::<Rules>(None, |_| Ok(Rules::from_remote(&saved["rules"])))
    }
    /// Grows whenever another device changed something here.
    pub fn generation(&self) -> u64 {
        self.core.generation.load(Ordering::Acquire)
    }
    pub fn view(&self) -> View {
        let sessions: Vec<_> = lock(&self.core.sessions).iter().filter(|s| s.ready.load(Ordering::Acquire) && !s.peer.is_closed()).map(|s| (s.id.clone(), s.copies.load(Ordering::Acquire))).collect();
        let choice = lock(&self.core.choice).as_ref().map(|c| (c.device.clone(), c.kind));
        let status = lock(&self.core.status);
        let config = lock(&self.core.config);
        let view = |id: &str, name: &str, kind: &str, last| {
            let session = sessions.iter().find(|s| s.0 == id);
            DeviceView { id: id.into(), name: name.into(), kind: kind.into(), connected: session.is_some(), copies: session.is_some_and(|s| s.1), last }
        };
        let kind = |d: &Device| if !d.kind.is_empty() { d.kind.clone() } else if d.mobile { "phone".into() } else { "computer".into() };
        // A client only knows the one it is connected to.
        let mut devices: Vec<_> = if config.role == Role::Client {
            sessions.iter().filter_map(|(id, _)| config.servers.get(id.strip_prefix("server:")?).map(|s| view(id, &s.name, if s.kind.is_empty() { "computer" } else { &s.kind }, config.last_sync))).collect()
        } else {
            config.devices.iter().map(|(id, d)| view(id, &d.name, &kind(d), d.last)).collect()
        };
        devices.sort_by_key(|d| (!d.connected, std::cmp::Reverse(d.last)));
        View {
            role: config.role,
            port: if config.port == 0 { PORT } else { config.port },
            running: status.running,
            message: status.message.clone(),
            addresses: status.addresses.clone(),
            code: status.code.clone(),
            devices,
            host: config.host.clone(),
            server: status.server.clone(),
            needs_code: status.needs_code,
            choice,
            history: config.history.iter().rev().cloned().collect(),
            last_sync: config.last_sync,
            remote: config.remote,
            far: status.far.clone(),
            relay: config.relay.clone(),
            way: match &status.way {
                _ if config.role != Role::Client || !status.running => "",
                Way::Near => "near",
                Way::Far(way) => ["", "direct", "relay"][usize::from(way.load(Ordering::Acquire)).min(2)],
            },
        }
    }
}
impl Drop for Sync {
    fn drop(&mut self) {
        self.stop();
        if let Some(cloud) = &self.cloud {
            cloud.stop();
        }
    }
}

#[cfg(test)]
mod tests;
