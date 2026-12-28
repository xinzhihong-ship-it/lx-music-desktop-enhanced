//! Whether there is an MPV for the engine of that name, and fetching one.
use serde::{Deserialize, Serialize};

pub const MPV_ENGINE: &str = "audio.mpv-adapter";
/// The same MPV, for the videos of plugins.
pub const MPV_VIDEO: &str = "video.mpv";
pub const SYSTEM_VIDEO: &str = "video.system";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MpvDto {
    pub found: bool,
    /// What a package for this computer takes, in megabytes. Zero if there is none.
    pub megabytes: u32,
    /// What to tell before it is fetched, or how to get it where that is not possible.
    pub offer: String,
    /// What to run in a terminal where there is no package to fetch. May be empty.
    #[serde(default)]
    pub line: String,
    pub installing: bool,
    pub percent: u8,
    /// What happens now, or why the last try failed.
    pub note: String,
    pub failed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum MpvAction {
    /// `then_use`: change to its engine when it is there.
    Install {
        #[serde(default)]
        then_use: bool,
    },
    /// Once more after it has failed, for the same as the last time.
    Again,
    /// Also forgets why the last try failed.
    Stop,
}
