//! The playlist square of the music platforms, shared by every shell.
use crate::{memo::Shared, SonglistCardDto};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlazaTagDto {
    pub id: String,
    pub name: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlazaGroupDto {
    pub name: String,
    pub tags: Vec<PlazaTagDto>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlazaDto {
    /// Platforms that are switched on.
    pub sources: Vec<PlazaTagDto>,
    pub source: String,
    pub sorts: Vec<PlazaTagDto>,
    pub sort: String,
    /// Ways to put the playlists that are here in order. The first one keeps the order of the platform.
    #[serde(default)]
    pub orders: Vec<PlazaTagDto>,
    #[serde(default)]
    pub order: String,
    /// The category shown, without identifier for all of them.
    pub tag: PlazaTagDto,
    pub hot: Shared<PlazaTagDto>,
    pub groups: Shared<PlazaGroupDto>,
    pub lists: Shared<SonglistCardDto>,
    pub loading: bool,
    pub more: bool,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum PlazaAction {
    /// What is left out stays as it is. `tag` is the identifier or the name of a category, or empty for all.
    Open {
        #[serde(default)]
        source: Option<String>,
        #[serde(default)]
        sort: Option<String>,
        /// `new`, `old`, `plays`, `songs`, or empty for the order of the platform.
        #[serde(default)]
        order: Option<String>,
        #[serde(default)]
        tag: Option<String>,
    },
    More,
    Refresh,
}
