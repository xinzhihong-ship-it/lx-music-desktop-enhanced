//! The picture of songs that come from a video, shared by every shell.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoDto {
    /// The plugin is on.
    pub enabled: bool,
    /// This process has a window for pictures. Pages show them without one.
    pub ready: bool,
    /// The playing song has a video.
    pub available: bool,
    /// Songs with a video play with their picture.
    pub on: bool,
    /// A picture plays in the window now.
    pub showing: bool,
    /// The best quality to use, "auto" for the usual one.
    pub wanted: String,
    /// What plays, empty when there is nothing to choose.
    pub quality: String,
    pub qualities: Vec<String>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum VideoAction {
    /// Picture and sound, or sound only.
    Show { on: bool },
    /// "auto", "360p" … "8K".
    Quality { quality: String },
}
