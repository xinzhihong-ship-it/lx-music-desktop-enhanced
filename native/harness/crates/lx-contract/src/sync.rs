//! Device sync data shared by every shell.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncDeviceDto {
    pub id: String,
    pub name: String,
    pub mobile: bool,
    pub connected: bool,
    /// Last connection in milliseconds since 1970.
    pub last: u64,
}
/// Two devices with different data meet for the first time; the user picks how to join them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncChoiceDto {
    pub device: String,
    /// list or dislike
    pub kind: String,
}
/// A copy of the lists from before a merge.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncBackupDto {
    /// Also the time in milliseconds since 1970.
    pub id: u64,
    pub reason: String,
    pub lists: usize,
    pub songs: usize,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncDto {
    /// False when the plugin is disabled in the plugin center.
    pub enabled: bool,
    /// off, server or client
    pub role: String,
    pub port: u16,
    pub running: bool,
    pub message: String,
    pub addresses: Vec<String>,
    /// Six digits another device types to join. Replaced after each use and every three minutes.
    pub code: String,
    pub devices: Vec<SyncDeviceDto>,
    pub host: String,
    /// Name of the server this computer is connected to.
    pub server: String,
    pub needs_code: bool,
    pub choice: Option<SyncChoiceDto>,
    pub history: Vec<SyncBackupDto>,
    pub last_sync: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SyncAction {
    /// Let other devices connect to this computer.
    Serve {
        enabled: bool,
        #[serde(default)]
        port: Option<u16>,
    },
    RefreshCode,
    RemoveDevice { id: String },
    /// Leaving out `code` uses the key from the last connection.
    Connect {
        host: String,
        #[serde(default)]
        code: String,
    },
    Disconnect,
    /// merge_local_remote, merge_remote_local, overwrite_local_remote, overwrite_remote_local, the
    /// last two also with `_full`, or cancel.
    Choose { mode: String },
    Restore { id: u64 },
}

/// How to join, in the order shown. The last two replace everything on one side.
pub const SYNC_MODES: [(&str, &str); 6] = [
    ("merge_local_remote", "合并，本机优先"),
    ("merge_remote_local", "合并，对方优先"),
    ("overwrite_local_remote", "用本机歌单覆盖对方的同名歌单"),
    ("overwrite_remote_local", "用对方歌单覆盖本机的同名歌单"),
    ("overwrite_local_remote_full", "对方完全改成和本机一样"),
    ("overwrite_remote_local_full", "本机完全改成和对方一样"),
];

/// Lists kept in a WebDAV folder. The password never leaves the runtime.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CloudDto {
    /// False when the plugin is disabled in the plugin center.
    pub enabled: bool,
    pub url: String,
    pub user: String,
    pub path: String,
    pub pass_set: bool,
    pub auto: bool,
    pub busy: bool,
    pub message: String,
    pub last_sync: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum CloudAction {
    /// Leaving out `pass` keeps the stored one. An empty `url` forgets everything.
    Configure {
        url: String,
        #[serde(default)]
        user: String,
        #[serde(default)]
        pass: Option<String>,
        #[serde(default)]
        path: String,
        #[serde(default)]
        auto: bool,
    },
    /// Turn automatic sync on or off.
    Auto { enabled: bool },
    Sync,
    /// Replace the lists in the cloud with those of this computer.
    Upload,
    /// Replace the lists of this computer with those in the cloud.
    Download,
    UploadSources,
    DownloadSources,
}
