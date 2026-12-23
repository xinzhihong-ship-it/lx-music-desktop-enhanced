use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListsDto {
    /// New songs go to the top of a list.
    pub add_first: bool,
}

/// Work on lists and on several songs at once. Tracks are those of the list on screen.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum ListsAction {
    /// Into a list of the library, or a new one called `new_list`; without ids all songs. `move`
    /// takes them out of the list on screen.
    Add {
        #[serde(default)]
        list_id: String,
        #[serde(default)]
        new_list: String,
        #[serde(default)]
        track_ids: Vec<String>,
        #[serde(default, rename = "move")]
        take: bool,
    },
    /// One song into a list of the library or out of it, whatever is on screen.
    Put { list_id: String, track_id: String, on: bool },
    /// Out of the list on screen.
    Remove { track_ids: Vec<String> },
    /// Plays a list from a song on, or from its first, without showing it.
    Play {
        list_id: String,
        #[serde(default)]
        track_id: String,
    },
    /// To be played after the current song.
    Queue { track_ids: Vec<String> },
    /// Blocks the songs, see the rules of `SetDislikeRules`.
    Dislike { track_ids: Vec<String> },
    /// Puts songs at a place of the list on screen, counted from 1.
    Place { track_ids: Vec<String>, position: usize },
    /// `by`: name, artist, album, duration, platform. `order`: up, down, random.
    Sort {
        list_id: String,
        #[serde(default)]
        by: String,
        #[serde(default)]
        order: String,
    },
    /// Empties the songs to play next, or those played last.
    Clear { list_id: String },
    /// Shows the songs a list seems to hold twice.
    Doubles { list_id: String },
    /// Moves a list among the lists of the user, counted from 1.
    Arrange { list_id: String, position: usize },
    /// Keeps the playlist on screen as a list that can be updated from its platform.
    Keep {
        #[serde(default)]
        name: String,
    },
    /// Read lists again from their platforms; without an id all that came from one.
    Update {
        #[serde(default)]
        list_id: String,
    },
    /// Update this list at every start.
    Follow { list_id: String, on: bool },
    AddFiles { list_id: String, paths: Vec<String> },
    /// One list as `.lxmc` or `.json`.
    Export { list_id: String, path: String },
    AddFirst { on: bool },
}
