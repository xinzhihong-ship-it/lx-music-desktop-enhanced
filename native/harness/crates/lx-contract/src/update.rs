//! New versions of the player itself.
use serde::{Deserialize, Serialize};

pub const UPDATER: &str = "integration.updater";
/// Counts the releases, whatever their versions are called. It grows with every one, before it is built.
pub const RELEASE: u32 = 14;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateDto {
    pub enabled: bool,
    /// What a package for this device is called, empty where the player cannot replace itself.
    pub kind: String,
    /// What the user does instead, there.
    pub how: String,
    /// What runs now.
    pub now: String,
    /// `""` before anything was asked, `checking`, `latest`, `found`, `loading`, `ready` or `failed`.
    pub state: String,
    pub title: String,
    pub date: String,
    pub notes: String,
    /// Its page, for a browser.
    pub page: String,
    pub megabytes: u32,
    pub percent: u8,
    /// Why it did not work, or how far it is.
    pub note: String,
    /// The line the news came by.
    pub by: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum UpdateAction {
    Check,
    Download,
    Cancel,
    /// Ends the player and starts the new one.
    Install,
    /// The system was asked to install it, and this came of it. Empty when it is asked again.
    Refused { why: String },
    /// Not this version. It is not offered by itself again.
    Later,
}
