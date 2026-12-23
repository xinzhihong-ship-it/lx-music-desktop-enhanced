//! Choosing the lyrics of a song, shared by every shell.
use crate::{memo::Shared, LyricLineDto};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LyricFoundDto {
    pub id: String,
    pub source: String,
    pub platform: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length: String,
    /// Seconds longer than the song, when both are known.
    pub gap: Option<i64>,
    /// Another title or another length: probably not the same recording.
    pub doubtful: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LyricPreviewDto {
    pub id: String,
    pub loading: bool,
    pub error: String,
    pub words: bool,
    pub translation: bool,
    pub roman: bool,
    pub lines: Shared<LyricLineDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LyricFinderDto {
    /// The plugin is on.
    pub enabled: bool,
    pub open: bool,
    pub title: String,
    pub artist: String,
    pub text: String,
    /// A platform, or `all`.
    pub source: String,
    pub loading: bool,
    /// Platforms that did not answer.
    pub failed: Vec<String>,
    /// Best first.
    pub found: Shared<LyricFoundDto>,
    /// Nothing is looked at while its `id` is empty.
    pub preview: LyricPreviewDto,
    /// What the playing song shows instead of its usual lyrics: the name of a song or a file.
    pub chosen: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum LyricFinderAction {
    /// Searches for the playing song.
    Open,
    /// Empty fields stay as they are.
    Search {
        #[serde(default)]
        text: String,
        #[serde(default)]
        source: String,
    },
    Preview { id: String },
    /// Shows the found lyrics with this song from now on.
    Use { id: String },
    /// A lyric file on this computer.
    Import { path: String },
    /// Lyrics as text, with times.
    Write {
        text: String,
        /// The name of the file it comes from.
        #[serde(default)]
        file: String,
    },
    /// Back to the usual lyrics, asked for anew.
    Restore,
    Close,
}
