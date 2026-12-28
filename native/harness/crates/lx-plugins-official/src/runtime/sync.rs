//! Official plugins `integration.device-sync` and `integration.webdav-sync`. Nothing listens or
//! connects until the user turns it on.
use super::moving;
use lx_contract::{CloudAction, CloudDto, FetchedPlugin, KernelSnapshot, Moved, PackageFile, PluginGate, SharedPlugin, SyncAction, SyncAskedDto, SyncBackupDto, SyncChoiceDto, SyncDeviceDto, SyncDto};
use lx_runtime::sync::{Invite, Role, SourceScript, Sync, Thing, PLUGIN, SOURCE};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const DEVICES: &str = "integration.device-sync";
const CLOUD: &str = "integration.webdav-sync";

#[derive(Default)]
pub(super) struct Devices {
    sync: Option<Sync>,
    /// Which of the two plugins `sync` was opened for.
    parts: (bool, bool),
    seen: u64,
    /// The sources and plugins with the times of their files when they were last read, while a device asks for them.
    files: Option<Vec<(Thing, Vec<Option<SystemTime>>)>>,
    looked: Option<Instant>,
    plugins: Vec<SharedPlugin>,
    asked: Option<Instant>,
    new_sources: Vec<lx_contract::FetchedSource>,
    new_plugins: Vec<FetchedPlugin>,
    /// A link from outside that waits for the user.
    invited: Option<String>,
}

impl Devices {
    /// True when another device changed the lists since the last call.
    pub fn poll(&mut self, gate: &dyn PluginGate, db: Option<PathBuf>, kind: &'static str) -> bool {
        let library = gate.is_plugin_enabled("library.native-sqlite");
        let parts = (library && gate.is_plugin_enabled(DEVICES), library && gate.is_plugin_enabled(CLOUD));
        if parts != self.parts {
            self.close();
            self.parts = parts;
        }
        if parts == (false, false) {
            return false;
        }
        if self.sync.is_none() {
            (self.seen, self.files, self.looked) = (0, None, None);
            self.sync = db.and_then(|db| {
                let folder = db.parent()?.join("sync");
                Some(Sync::open(db, folder, parts.0, parts.1))
            });
        }
        if let Some(sync) = &self.sync {
            sync.set_kind(kind);
        }
        self.poll_things(gate);
        let now = self.sync.as_ref().map_or(0, Sync::generation);
        std::mem::replace(&mut self.seen, now) != now
    }
    /// Tell connected devices about the sources and plugins of this one.
    fn poll_things(&mut self, gate: &dyn PluginGate) {
        let Some(sync) = self.sync.as_ref().filter(|_| self.parts.0) else { return };
        let sources = sync.wants(SOURCE) && gate.is_plugin_enabled(super::sources::ID);
        if !sources && !sync.wants(PLUGIN) {
            if self.files.take().is_some() {
                sync.set_things(None);
            }
            return;
        }
        if self.files.is_some() && self.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.looked = Some(Instant::now());
        let scripts = if sources { gate.lx_scripts() } else { Vec::new() };
        let scripts = scripts.into_iter().map(|s| Thing { kind: SOURCE.into(), key: s.name.clone(), name: s.name, version: s.version, url: s.url, enabled: s.enabled, files: vec![(String::new(), s.path)], hash: String::new() });
        let plugins = self.plugins.iter().map(|p| Thing { kind: PLUGIN.into(), key: p.id.clone(), name: p.name.clone(), version: p.version.clone(), enabled: p.enabled, files: p.files.clone(), ..Default::default() });
        let time = |t: Thing| {
            let times: Vec<_> = t.files.iter().map(|f| std::fs::metadata(&f.1).and_then(|m| m.modified()).ok()).collect();
            (t, times)
        };
        let files: Vec<_> = scripts.chain(plugins).map(time).collect();
        if self.files.as_ref() != Some(&files) {
            let known: Vec<_> = files.iter().map(|(t, _)| t.clone().hashed()).collect();
            // A script that cannot be read just now, because something else holds it, is tried again.
            let seen = files.into_iter().zip(&known).map(|((t, times), k)| if k.is_none() && t.kind == SOURCE { (t, vec![]) } else { (t, times) }).collect();
            sync.set_things(Some(known.into_iter().flatten().collect()));
            self.files = Some(seen);
        }
    }
    pub fn wants_plugins(&mut self) -> bool {
        let wanted = self.parts.0 && self.sync.as_ref().is_some_and(|s| s.wants(PLUGIN));
        if !wanted {
            self.plugins.clear();
            self.asked = None;
        }
        let now = wanted && self.asked.is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if now {
            self.asked = Some(Instant::now());
        }
        now
    }
    pub fn share_plugins(&mut self, all: Vec<SharedPlugin>) {
        self.plugins = all;
    }
    /// What came from connected devices.
    fn take_things(&mut self) {
        for t in self.sync.as_ref().map(Sync::new_things).unwrap_or_default() {
            if t.kind == SOURCE {
                self.new_sources.push(lx_contract::FetchedSource { name: t.name, text: t.text, url: t.url, from: t.from, ..Default::default() });
            } else if let Ok(files) = t.files() {
                let files = files.into_iter().map(|(path, data)| PackageFile { path, data }).collect();
                self.new_plugins.push(FetchedPlugin { id: t.key, name: t.name, from: t.from, files });
            }
        }
    }
    pub fn take_plugins(&mut self) -> Vec<FetchedPlugin> {
        self.take_things();
        std::mem::take(&mut self.new_plugins)
    }
    pub fn wants_settings(&mut self) -> bool {
        // Those that came may name a theme that is still to be installed.
        self.new_sources.is_empty() && self.new_plugins.is_empty() && self.sync.as_ref().is_some_and(Sync::settings_waiting)
    }
    /// Hands out the settings of this device, or puts others in place. A copy of its own is kept before.
    pub fn settings(&mut self, now: &KernelSnapshot) -> Option<Moved> {
        let sync = self.sync.as_ref()?;
        if sync.settings_wanted() {
            sync.set_settings(moving::for_another(now).to_string());
        }
        let mut done = Moved { commands: vec![], text: sync.notes().join("\n") };
        let Some(new) = sync.new_settings() else { return Some(done).filter(|d| !d.text.is_empty()) };
        let from = &new.from;
        let doc = serde_json::from_str(&new.text).unwrap_or_default();
        let commands = if from.is_empty() { moving::from_file(&doc, now) } else { moving::from_another(&doc, now) };
        let reason = if from.is_empty() { "恢复备份前".to_owned() } else { format!("与「{from}」同步设置前") };
        let kept = commands.ok_or("内容无法识别".to_owned()).and_then(|c| sync.keep_settings(&reason, &moving::own(now).to_string()).map(|()| c).map_err(|e| e.to_string()));
        match kept {
            Ok(commands) => {
                done.commands = commands;
                done.text = if from.is_empty() { "设置已恢复到备份时的状态".into() } else { format!("已换成「{from}」的设置，原来的可以在「设备同步」里恢复") };
            }
            Err(e) => done.text = format!("设置没有同步：{e}"),
        }
        Some(done)
    }
    pub fn port(&self) -> Option<u16> {
        self.sync.as_ref().filter(|_| self.parts.0).map(Sync::port)
    }
    pub fn set_port(&self, port: u16) -> Result<(), String> {
        let sync = self.sync.as_ref().filter(|_| self.parts.0).ok_or("请先启用「设备同步」插件，再改端口")?;
        sync.set_port(port).map_err(|e| e.to_string())
    }
    pub fn auto(&self) -> Option<bool> {
        Some(self.sync.as_ref()?.cloud.as_ref()?.view().auto)
    }
    pub fn close(&mut self) {
        self.sync = None;
    }
    /// A link asks this device to join another one. Only the user can agree.
    pub fn ask(&mut self, link: &str) -> Result<String, String> {
        self.sync.as_ref().filter(|_| self.parts.0).ok_or("设备同步插件已停用，请在插件中心启用")?;
        let invite = Invite::read(link).ok_or("这个同步链接无效")?;
        self.invited = Some(link.trim().into());
        Ok(format!("「{}」邀请这台设备同步，请在「设备同步」里确认", invite.name))
    }
    pub fn apply(&mut self, action: &SyncAction) -> Result<String, String> {
        // A first contact with the cloud asks the same question, and its backups are the same.
        let shared = matches!(action, SyncAction::Choose { .. } | SyncAction::Restore { .. });
        let sync = self.sync.as_ref().filter(|_| self.parts.0 || shared).ok_or("设备同步插件已停用，请在插件中心启用")?;
        let fail = |e: Box<dyn std::error::Error>| e.to_string();
        let text = match action {
            SyncAction::Serve { enabled, port, remote } => {
                if let Some(on) = remote {
                    sync.remote(*on, None).map_err(fail)?;
                }
                let port = port.unwrap_or(sync.view().port);
                sync.serve(*enabled, port).map_err(fail)?;
                if *enabled { "正在开启同步服务…" } else { "同步服务已关闭" }
            }
            SyncAction::Remote { enabled, relay } => {
                sync.remote(*enabled, relay.as_deref()).map_err(fail)?;
                if *enabled { "其他网络里的设备也可以扫码连接" } else { "只有同一个网络里的设备可以连接" }
            }
            SyncAction::Join { accept, way } => {
                let link = self.invited.take().ok_or("没有等待确认的邀请")?;
                if *accept {
                    sync.connect(&link, "", way.as_deref()).map_err(fail)?;
                    "正在连接同步服务…"
                } else {
                    "没有连接"
                }
            }
            SyncAction::RefreshCode => {
                sync.refresh_code().map_err(fail)?;
                "连接码已更换"
            }
            SyncAction::RemoveDevice { id } => {
                sync.remove(id).map_err(fail)?;
                "已移除设备，再次连接需要新的连接码"
            }
            SyncAction::Connect { host, code, way } => {
                self.invited = None;
                sync.connect(host, code, way.as_deref()).map_err(fail)?;
                "正在连接同步服务…"
            }
            SyncAction::Copy { id, way } => {
                if way == "both" {
                    return Err("只能选择从那台设备同步到本机（take），或者从本机同步到它（give）".into());
                }
                sync.copy(id, way).map_err(fail)?;
                "正在同步…"
            }
            SyncAction::Name { name } => {
                sync.set_name(name);
                "名称已更改，其他设备下次连接时会看到"
            }
            SyncAction::Disconnect => {
                sync.disconnect();
                "已断开同步"
            }
            SyncAction::Choose { mode } => {
                sync.choose(Some(mode.as_str()).filter(|m| *m != "cancel")).map_err(fail)?;
                if mode == "cancel" { "已取消同步" } else { "正在同步…" }
            }
            SyncAction::Restore { id } => {
                sync.restore(*id).map_err(fail)?;
                "已恢复到该备份"
            }
            SyncAction::Share { kind, enabled } => {
                sync.share(kind, *enabled).map_err(fail)?;
                "同步内容已更改"
            }
            SyncAction::Pick { one, enabled } => {
                let (kind, key) = one.split_once(':').filter(|(k, _)| [SOURCE, PLUGIN].contains(k)).ok_or("没有这种同步内容")?;
                sync.pick(kind, key, *enabled);
                "同步内容已更改"
            }
        };
        Ok(text.into())
    }
    /// `scripts` are the enabled custom sources.
    pub fn apply_cloud(&self, action: &CloudAction, scripts: Vec<PathBuf>) -> Result<String, String> {
        let cloud = self.sync.as_ref().and_then(|s| s.cloud.as_ref()).ok_or("备份与 WebDAV 同步插件已停用，请在插件中心启用")?;
        let (result, text) = match action {
            CloudAction::Configure { url, user, pass, path, auto } => {
                let text = if url.trim().is_empty() { "已清除 WebDAV 设置" } else { "WebDAV 设置已保存" };
                (cloud.configure(url, user, pass.as_deref(), path, *auto), text)
            }
            CloudAction::Auto { enabled } => (cloud.set_auto(*enabled), if *enabled { "已开启自动同步" } else { "已关闭自动同步" }),
            CloudAction::Sync => (cloud.sync_now(), "正在与 WebDAV 同步…"),
            CloudAction::Upload => (cloud.upload_all(), "正在上传歌单…"),
            CloudAction::Download => (cloud.download_all(), "正在下载歌单…"),
            CloudAction::UploadSources => {
                let read = |p: &PathBuf| {
                    let text = std::fs::read_to_string(p).ok()?;
                    let named = text.lines().take(30).find_map(|l| l.split_once("@name").map(|(_, n)| n.trim().to_owned()));
                    let name = named.filter(|n| !n.is_empty()).or_else(|| Some(p.file_stem()?.to_string_lossy().into_owned()))?;
                    Some(SourceScript { name, text })
                };
                (cloud.upload_sources(scripts.iter().filter_map(read).collect()), "正在上传自定义音源…")
            }
            CloudAction::DownloadSources => (cloud.download_sources(), "正在下载自定义音源…"),
        };
        result.map(|()| text.into()).map_err(|e| e.to_string())
    }
    pub fn take_sources(&mut self) -> Vec<lx_contract::FetchedSource> {
        self.take_things();
        let cloud = self.sync.as_ref().and_then(|s| s.cloud.as_ref());
        let cloud = cloud.map(|c| c.take_sources()).unwrap_or_default().into_iter().map(|s| lx_contract::FetchedSource { name: s.name, text: s.text, ..Default::default() });
        cloud.chain(std::mem::take(&mut self.new_sources)).collect()
    }
    pub fn cloud_dto(&self) -> CloudDto {
        let Some(v) = self.sync.as_ref().and_then(|s| s.cloud.as_ref()).map(|c| c.view()) else {
            return CloudDto::default();
        };
        CloudDto {
            enabled: true,
            url: v.url,
            user: v.user,
            path: v.path,
            pass_set: v.pass_set,
            auto: v.auto,
            busy: v.busy,
            message: v.message,
            last_sync: v.last,
        }
    }
    pub fn dto(&self) -> SyncDto {
        let Some(sync) = &self.sync else {
            return SyncDto::default();
        };
        let v = sync.view();
        let (kinds, left_out) = sync.shared();
        let (invite, qr) = sync.invitation();
        let asked = self.invited.as_deref().and_then(Invite::read).map(|i| SyncAskedDto { device: i.name, replaces: v.role != Role::Off });
        let role = match v.role {
            Role::Off => "off",
            Role::Server => "server",
            Role::Client => "client",
        };
        SyncDto {
            enabled: self.parts.0,
            name: sync.name(),
            role: role.into(),
            port: v.port,
            running: v.running,
            message: v.message,
            addresses: v.addresses,
            code: v.code,
            devices: v
                .devices
                .into_iter()
                .map(|d| SyncDeviceDto { id: d.id, name: d.name, kind: d.kind, connected: d.connected, copies: d.copies, last: d.last })
                .collect(),
            host: v.host,
            server: v.server,
            needs_code: v.needs_code,
            choice: v.choice.map(|(device, kind)| SyncChoiceDto { device, kind: kind.into() }),
            history: v.history.into_iter().map(|k| SyncBackupDto { id: k.id, reason: k.reason, lists: k.lists, songs: k.songs, settings: k.settings }).collect(),
            last_sync: v.last_sync,
            kinds,
            left_out,
            remote: v.remote,
            far: v.far,
            relay: v.relay,
            invite,
            qr,
            way: v.way.into(),
            asked,
        }
    }
}
