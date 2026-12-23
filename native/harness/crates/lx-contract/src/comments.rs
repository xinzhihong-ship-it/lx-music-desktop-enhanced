//! Comments on a song, shared by every shell.
use crate::memo::Shared;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommentDto {
    pub user: String,
    pub avatar: String,
    pub text: String,
    /// Milliseconds, 0 when unknown.
    pub time: u64,
    pub place: String,
    pub likes: Option<u64>,
    pub pictures: Vec<String>,
    /// For an answer to an older comment, the older one is on the outside.
    pub replies: Vec<CommentDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommentPartDto {
    pub list: Shared<CommentDto>,
    pub total: u64,
    pub loading: bool,
    /// There is more to load.
    pub more: bool,
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommentsDto {
    /// The plugin is on.
    pub enabled: bool,
    pub open: bool,
    /// The platform of the song has comments.
    pub available: bool,
    pub title: String,
    pub platform: String,
    pub hot: CommentPartDto,
    pub new: CommentPartDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum CommentAction {
    /// The playing song when no track of the current list is named. Follows the playing song.
    Open {
        #[serde(default)]
        track_id: Option<String>,
    },
    /// The next page of the best or of the newest ones.
    More { hot: bool },
    Refresh,
    Close,
}
