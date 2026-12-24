//! Official plugins `integration.device-sync` and `integration.webdav-sync`. Nothing listens or
//! connects until the user turns it on.
use lx_contract::{CloudAction, CloudDto, PluginGate, SyncAction, SyncBackupDto, SyncChoiceDto, SyncDeviceDto, SyncDto};
use lx_runtime::sync::{Role, SourceScript, Sync};
use std::path::PathBuf;

const DEVICES: &str = "integration.device-sync";
const CLOUD: &str = "integration.webdav-sync";

#[derive(Default)]
pub(super) struct Devices {
    sync: Option<Sync>,
    /// Which of the two plugins `sync` was opened for.
    parts: (bool, bool),
    seen: u64,
}

impl Devices {
    /// True when another device changed the lists since the last call.
    pub fn poll(&mut self, gate: &dyn PluginGate, db: Option<PathBuf>) -> bool {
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
            self.seen = 0;
            self.sync = db.and_then(|db| {
                let folder = db.parent()?.join("sync");
                Some(Sync::open(db, folder, parts.0, parts.1))
            });
        }
        let now = self.sync.as_ref().map_or(0, Sync::generation);
        std::mem::replace(&mut self.seen, now) != now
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
    pub fn apply(&self, action: &SyncAction) -> Result<String, String> {
        // A first contact with the cloud asks the same question, and its backups are the same.
        let shared = matches!(action, SyncAction::Choose { .. } | SyncAction::Restore { .. });
        let sync = self.sync.as_ref().filter(|_| self.parts.0 || shared).ok_or("设备同步插件已停用，请在插件中心启用")?;
        let fail = |e: Box<dyn std::error::Error>| e.to_string();
        let text = match action {
            SyncAction::Serve { enabled, port } => {
                let port = port.unwrap_or(sync.view().port);
                sync.serve(*enabled, port).map_err(fail)?;
                if *enabled { "正在开启同步服务…" } else { "同步服务已关闭" }
            }
            SyncAction::RefreshCode => {
                sync.refresh_code().map_err(fail)?;
                "连接码已更换"
            }
            SyncAction::RemoveDevice { id } => {
                sync.remove(id).map_err(fail)?;
                "已移除设备，再次连接需要新的连接码"
            }
            SyncAction::Connect { host, code } => {
                sync.connect(host, code).map_err(fail)?;
                "正在连接同步服务…"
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
    pub fn take_sources(&self) -> Vec<lx_contract::FetchedSource> {
        let cloud = self.sync.as_ref().and_then(|s| s.cloud.as_ref());
        cloud.map(|c| c.take_sources()).unwrap_or_default().into_iter().map(|s| lx_contract::FetchedSource { name: s.name, text: s.text, url: String::new() }).collect()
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
        let role = match v.role {
            Role::Off => "off",
            Role::Server => "server",
            Role::Client => "client",
        };
        SyncDto {
            enabled: self.parts.0,
            role: role.into(),
            port: v.port,
            running: v.running,
            message: v.message,
            addresses: v.addresses,
            code: v.code,
            devices: v
                .devices
                .into_iter()
                .map(|d| SyncDeviceDto { id: d.id, name: d.name, mobile: d.mobile, connected: d.connected, last: d.last })
                .collect(),
            host: v.host,
            server: v.server,
            needs_code: v.needs_code,
            choice: v.choice.map(|(device, kind)| SyncChoiceDto { device, kind: kind.into() }),
            history: v.history.into_iter().map(|k| SyncBackupDto { id: k.id, reason: k.reason, lists: k.lists, songs: k.songs }).collect(),
            last_sync: v.last_sync,
        }
    }
}
