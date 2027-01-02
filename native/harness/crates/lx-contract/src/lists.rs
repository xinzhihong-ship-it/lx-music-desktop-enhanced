use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListsDto {
    /// New songs go to the top of a list.
    pub add_first: bool,
}

/// The songs on the first page. They do not follow the list that was opened last.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HomeDto {
    /// `native:default`, or `native:favorites` while nothing is in it. Empty without a library.
    pub list_id: String,
    pub title: String,
    /// All songs of that list, `tracks` are only the first ones.
    pub count: usize,
    pub tracks: crate::memo::Shared<crate::Track>,
}
/// Id of the list on screen while the first page is shown.
pub const HOME_LIST: &str = "home:";
impl crate::KernelSnapshot {
    /// What the first page shows, as the list on screen: rows, menus and choosing work as everywhere else.
    pub fn at_home(mut self) -> Self {
        self.tracks = self.home.tracks.clone();
        self.active_playlist_id = HOME_LIST.into();
        self.active_playlist_title = self.home.title.clone();
        self.playlist_filter.clear();
        self.catalog_loading = false;
        self
    }
    /// Plays a song of the list on screen.
    pub fn play(&self, track_id: &str) -> crate::KernelCommand {
        if self.active_playlist_id == HOME_LIST {
            return crate::KernelCommand::Lists { action: ListsAction::Play { list_id: self.home.list_id.clone(), track_id: track_id.into() } };
        }
        crate::KernelCommand::PlayTrack { track_id: track_id.into() }
    }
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
    /// Out of the list on screen or of `list_id`, which then no longer follows its platform. Out of 本地音乐 they leave
    /// every list. Files stay where they are.
    Remove {
        track_ids: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        list_id: String,
        /// The same screen's single-use AskRemove receipt, required for local:all.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        confirmation: String,
    },
    /// A local preview issues a receipt even when no list needs a warning.
    AskRemove {
        track_ids: Vec<String>,
        /// As in `Remove`.
        #[serde(default)]
        list_id: String,
    },
    /// Brings back what was removed last, while the card for it is there.
    Undo { operation_id: String },
    /// Takes away the card about a song that does not play.
    Dismiss,
    /// A local song whose file is elsewhere now: the file, or a folder with it.
    Relocate { track_id: String, path: String },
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
    /// Puts songs elsewhere in the list on screen, which then no longer follows its platform: at a place counted from 1,
    /// or right before or after another song. Exactly one of the three. A song stays right when a filter hides others.
    Place {
        track_ids: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        position: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    /// `by`: name, artist, album, duration, platform. `order`: up, down, random.
    Sort {
        list_id: String,
        #[serde(default)]
        by: String,
        #[serde(default)]
        order: String,
    },
    /// Empties a list of the library. The list itself and the files stay; it no longer follows its platform.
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
    /// Keeps this list like the one of its platform: read again at once, then at every start.
    Follow { list_id: String, on: bool },
    AddFiles { list_id: String, paths: Vec<String> },
    /// One list as `.lxmc` or `.json`.
    Export { list_id: String, path: String },
    AddFirst { on: bool },
}
