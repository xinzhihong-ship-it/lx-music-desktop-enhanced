//! Device sync data shared by every shell.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncDeviceDto {
    pub id: String,
    pub name: String,
    /// computer, tablet, phone, car, or mobile where the device itself does not know which of the last two it is.
    pub kind: String,
    pub connected: bool,
    /// Everything can be copied from and to it: a native version that is connected.
    pub copies: bool,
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
/// A copy of the lists from before a merge, or of the settings from before others took their place.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncBackupDto {
    /// Also the time in milliseconds since 1970.
    pub id: u64,
    pub reason: String,
    pub lists: usize,
    pub songs: usize,
    pub settings: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncDto {
    /// False when the plugin is disabled in the plugin center.
    pub enabled: bool,
    /// What other devices call this one.
    pub name: String,
    /// off, server or client
    pub role: String,
    pub port: u16,
    pub running: bool,
    pub message: String,
    pub addresses: Vec<String>,
    /// Six digits another device types to join. Replaced after each use and every three minutes.
    pub code: String,
    /// Those that were let in, or the one this device is connected to.
    pub devices: Vec<SyncDeviceDto>,
    pub host: String,
    /// Name of the server this computer is connected to.
    pub server: String,
    pub needs_code: bool,
    pub choice: Option<SyncChoiceDto>,
    pub history: Vec<SyncBackupDto>,
    pub last_sync: u64,
    /// What is shared, of `SYNC_KINDS`.
    pub kinds: Vec<String>,
    /// `source:name` or `plugin:id` of single ones that are not.
    pub left_out: Vec<String>,
    /// Devices from other networks may connect too, directly or over a relay.
    pub remote: bool,
    /// `starting`, `on`, `offline` (no relay answers), or what went wrong.
    pub far: String,
    /// Own relay, empty for the public ones.
    pub relay: String,
    /// While others can connect: the link a device opens to join, and the same as a code to scan. The rows of the code
    /// are apart by a space, `1` is dark.
    pub invite: String,
    pub qr: String,
    /// How this device reaches its server: `near`, `direct` for another network, or `relay`.
    pub way: String,
    /// A link from outside asks to join this device. Nothing happens before the user agrees.
    pub asked: Option<SyncAskedDto>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncAskedDto {
    pub device: String,
    /// The user has no reason to agree if this device already serves or is connected elsewhere, without knowing it.
    pub replaces: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SyncAction {
    /// Let other devices connect to this computer.
    Serve {
        enabled: bool,
        #[serde(default)]
        port: Option<u16>,
        /// Also for devices in other networks. Left out it stays as it is.
        #[serde(default)]
        remote: Option<bool>,
    },
    /// Whether devices from other networks may connect, and the relay for that. An empty one is the public one.
    Remote {
        enabled: bool,
        #[serde(default)]
        relay: Option<String>,
    },
    /// Answers `SyncDto::asked`.
    Join {
        accept: bool,
        #[serde(default)]
        way: Option<String>,
    },
    RefreshCode,
    RemoveDevice { id: String },
    /// `host` is an address or the link of an invitation. Leaving out `code` uses the one of the invitation, or the
    /// key from the last connection.
    Connect {
        host: String,
        #[serde(default)]
        code: String,
        /// take: this device becomes like the other one. give: the other one becomes like this. both: they are joined.
        /// Left out, the user is asked where both have lists.
        #[serde(default)]
        way: Option<String>,
    },
    /// Copies what is shared from a connected device (`take`) or to it (`give`), once.
    Copy { id: String, way: String },
    /// What other devices call this one. Empty for the name the system has.
    Name { name: String },
    Disconnect,
    /// merge_local_remote, merge_remote_local, overwrite_local_remote, overwrite_remote_local, the
    /// last two also with `_full`, or cancel.
    Choose { mode: String },
    Restore { id: u64 },
    /// Whether a kind of `SYNC_KINDS` is shared.
    Share { kind: String, enabled: bool },
    /// Whether a single source or plugin is: `source:name` or `plugin:id`.
    Pick { one: String, enabled: bool },
}

/// What can be shared, in the order shown. The last three only with other native versions, and settings only when
/// the user copies from one device to another.
pub const SYNC_KINDS: [(&str, &str); 5] = [("list", "歌单"), ("dislike", "不喜欢的歌曲"), ("settings", "设置"), ("source", "自定义音源"), ("plugin", "自己安装的插件")];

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
