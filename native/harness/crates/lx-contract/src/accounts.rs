//! Accounts of the music platforms, shared by every shell. Credentials never appear here.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccountPlaylistDto {
    pub id: String,
    pub name: String,
    pub author: String,
    pub cover: String,
    pub count: u64,
    /// Songs can be added and removed.
    pub editable: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccountDto {
    pub id: String,
    /// wy, tx, kg, bili or qs
    pub source: String,
    pub label: String,
    pub nickname: String,
    pub avatar: String,
    /// Bilibili and Soda Music have no daily recommendations.
    pub daily: bool,
    pub loading: bool,
    pub error: String,
    pub playlists: Vec<AccountPlaylistDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccountLoginDto {
    pub source: String,
    pub label: String,
    pub wechat: bool,
    /// False while a pasted cookie is checked.
    pub scan: bool,
    /// starting, waiting, scanned, expired, failed or done
    pub stage: String,
    pub message: String,
    /// The code as a PNG data address for browsers.
    pub image: String,
    #[serde(skip)]
    pub picture: Option<std::sync::Arc<crate::Artwork>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccountsDto {
    /// False when the plugin is disabled in the plugin center.
    pub enabled: bool,
    pub accounts: Vec<AccountDto>,
    pub selected: String,
    pub login: Option<AccountLoginDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum AccountAction {
    /// Show a login code. `wechat` applies to QQ Music.
    Scan {
        source: String,
        #[serde(default)]
        wechat: bool,
    },
    Cookie { source: String, cookie: String },
    Cancel,
    Select { id: String },
    Refresh { id: String },
    Logout { id: String },
    Open { id: String, playlist: String },
    Daily { id: String },
    /// Add songs of the current list, or the playing one, to a playlist. For songs of other platforms the
    /// same song is looked for on this one.
    Add {
        id: String,
        playlist: String,
        tracks: Vec<String>,
    },
}
