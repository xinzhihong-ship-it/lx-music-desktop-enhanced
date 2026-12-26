//! The key of the playing song, shared by every shell.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KeySegmentDto {
    pub at_ms: u64,
    /// 0 to 11, from C to B, as the song was recorded.
    pub note: u8,
    pub minor: bool,
    /// What is heard, moved by speed and pitch.
    pub name: String,
    /// Place on the Camelot wheel. Neighbours mix well.
    pub camelot: String,
    /// Per cent.
    pub sure: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SongKeyDto {
    /// The plugin is on.
    pub enabled: bool,
    pub open: bool,
    /// Listening to the song.
    pub busy: bool,
    pub error: String,
    /// `user`, `library` for the list that comes with the program, `analysis`, or empty.
    pub origin: String,
    /// One key for all of the song: `segments` is that one.
    #[serde(default)]
    pub whole: bool,
    /// The user chose a key for this song, kept for every time it plays.
    #[serde(default)]
    pub own: bool,
    /// What was found counts all the same.
    #[serde(default)]
    pub auto: bool,
    pub segments: Vec<KeySegmentDto>,
    /// The segment that is edited.
    pub selected: usize,
    /// Semitones that speed and pitch add.
    pub shift: i32,
    /// Auto-Tune is told the key.
    pub hand_over: bool,
    /// How fast Auto-Tune corrects, 0 for at once, 100 for slowly.
    pub retune: u8,
    /// MIDI output that gets `retune`, empty if there is none.
    pub retune_to: String,
}
impl SongKeyDto {
    /// The segment that is heard at a position.
    pub fn at(&self, ms: u64) -> Option<usize> {
        self.segments.iter().rposition(|s| s.at_ms <= ms).or((!self.segments.is_empty()).then_some(0))
    }
}

pub const NOTES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
pub fn key_name(note: u8, minor: bool) -> String {
    let note = NOTES[usize::from(note) % 12];
    if minor { format!("{note}m 小调") } else { format!("1={note} 大调") }
}
pub fn camelot(note: u8, minor: bool) -> String {
    // Fifths go around the wheel. C major is 8B, A minor 8A.
    let major = if minor { u32::from(note) + 3 } else { note.into() };
    format!("{}{}", (major * 7 + 7) % 12 + 1, if minor { 'A' } else { 'B' })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SongKeyAction {
    Open,
    Close,
    /// The settings are shown somewhere else than on the page of the lyrics.
    Look,
    /// One key for all of the song, or a key for every segment. Counts for other songs too, except those
    /// that were changed by hand.
    Whole { on: bool },
    /// The key the user chose for this song, or the one that was found. The choice is kept either way.
    /// Without a choice yet, what was found becomes it.
    Use { own: bool },
    /// Which segment the next changes are about.
    Select { index: usize },
    /// The key of the selected segment.
    Note { note: u8, minor: bool },
    /// Another segment from here on. Without a position, from where the song is now.
    Split {
        #[serde(default)]
        at_ms: Option<u64>,
    },
    /// Where the selected segment starts.
    Move { at_ms: u64 },
    Remove { index: usize },
    /// Listens to the song again. What the user chose stays, see `Use`.
    Listen,
    /// Forgets what the user set.
    Restore,
    /// Whether Auto-Tune is told the key, and how fast it corrects.
    Set {
        #[serde(default)]
        hand_over: Option<bool>,
        #[serde(default)]
        retune: Option<u8>,
    },
}

#[test]
fn keys_have_their_names() {
    let name = |note, minor| (key_name(note, minor), camelot(note, minor));
    assert_eq!(name(0, false), ("1=C 大调".into(), "8B".into()));
    assert_eq!(name(11, false), ("1=B 大调".into(), "1B".into()));
    assert_eq!(name(10, false), ("1=Bb 大调".into(), "6B".into()));
    assert_eq!(name(9, true), ("Am 小调".into(), "8A".into()));
    assert_eq!(name(8, true), ("Abm 小调".into(), "1A".into()));
    assert_eq!(name(1, true), ("Dbm 小调".into(), "12A".into()));
    let song = SongKeyDto { segments: vec![KeySegmentDto::default(), KeySegmentDto { at_ms: 9000, ..Default::default() }], ..Default::default() };
    assert_eq!((song.at(0), song.at(8999), song.at(9000), SongKeyDto::default().at(5)), (Some(0), Some(0), Some(1), None));
}
