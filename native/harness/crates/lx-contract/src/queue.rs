//! What plays now and what follows. Asked for when it is shown, since the list may be long.
use crate::Track;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayingListDto {
    pub id: String,
    pub len: usize,
    pub at: Option<usize>,
    /// Another number when songs changed places or were taken out.
    #[serde(default)]
    pub rev: u64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayQueueDto {
    /// Name of the list that plays.
    pub title: String,
    pub total: usize,
    /// Place of the first of `songs` in the list.
    pub first: usize,
    pub songs: Vec<Track>,
    /// Of a search: the place of each of `songs`, which are not one after the other then, and how many there are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<usize>,
    /// Place of the song that plays or played last. Nothing while a song from elsewhere plays.
    pub now: Option<usize>,
    /// Songs that go first, whatever the list says.
    pub later: Vec<Track>,
}

/// `place` counts from 0 in the whole list, `track_id` is the song that was seen there.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum QueueAction {
    Play { place: usize, track_id: String },
    /// The list it came from keeps the song.
    Remove { place: usize, track_id: String },
    /// To the place `to` of the list without this song. The list it came from stays as it is.
    Move { place: usize, track_id: String, to: usize },
    PlayLater { track_id: String },
    RemoveLater { track_id: String },
    MoveLater { track_id: String, to: usize },
    ClearLater,
}
