//! Around the search box: popular words, suggestions while typing, and the next page of the results.
use crate::{memo::Shared, PlazaTagDto};
use serde::{Deserialize, Serialize};

/// Which list needs background date lookups on this device. Page visibility
/// is a hint from the shell, not a command or a change of playback target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogView {
    Search,
    Plaza,
    Other,
}
impl CatalogView {
    pub fn from_page(page: &str) -> Self {
        match page {
            "search" => Self::Search,
            "songlist" => Self::Plaza,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HotWordsDto {
    pub source: String,
    /// Name of the platform.
    pub name: String,
    pub words: Vec<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchDto {
    pub hot: Shared<HotWordsDto>,
    pub hot_loading: bool,
    /// The beginning the suggestions belong to.
    pub tips_for: String,
    pub tips: Vec<String>,
    /// Another page of the results exists.
    pub more: bool,
    pub loading_more: bool,
    /// Why the last search or the last page came to nothing.
    pub error: String,
    /// Ways to put the playlists that were found in order. The first one keeps the order of the platform.
    #[serde(default)]
    pub orders: Vec<PlazaTagDto>,
    #[serde(default)]
    pub order: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SearchAction {
    /// Popular words of a platform, or of `all`.
    Hot { source: String },
    /// How `text` may go on. Empty text ends the suggestions.
    Tips { source: String, text: String },
    /// The next page of what was searched last.
    More,
    /// How the playlists that were found are put in order: `new`, `old`, `plays`, `songs`, or empty for the order of the platform.
    Order { order: String },
}
