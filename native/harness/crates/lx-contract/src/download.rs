//! Downloads and conversions.
use crate::Shared;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTaskDto {
    pub id: i64,
    pub title: String,
    pub artist: String,
    /// `queued`, `running`, `paused`, `failed` or `done`.
    pub state: String,
    pub progress_pct: u8,
    /// What went wrong, or what happens beside the transfer.
    pub note: String,
    /// Bytes a second.
    #[serde(default)]
    pub speed: u64,
    /// Short name of the quality.
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadSettingsDto {
    /// Empty: the usual folder.
    pub folder: String,
    pub by_list: bool,
    /// `歌名 - 歌手`, `歌手 - 歌名`, `歌名` or any text with these two words.
    pub name: String,
    pub parallel: u8,
    pub skip_existing: bool,
    pub other_source: bool,
    pub picture: bool,
    pub tag_lyrics: bool,
    pub tag_translation: bool,
    pub tag_roman: bool,
    pub tag_words: bool,
    pub file_lyrics: bool,
    pub file_translation: bool,
    pub file_roman: bool,
    pub file_words: bool,
    pub gbk: bool,
    /// Convert lossless songs when they are here.
    pub convert: bool,
    /// Also the format for conversions by hand.
    pub format: String,
    pub delete_source: bool,
}
impl Default for DownloadSettingsDto {
    fn default() -> Self {
        Self {
            folder: String::new(),
            by_list: false,
            name: "歌名 - 歌手".into(),
            parallel: 3,
            skip_existing: true,
            other_source: false,
            picture: true,
            tag_lyrics: false,
            tag_translation: false,
            tag_roman: false,
            tag_words: true,
            file_lyrics: false,
            file_translation: false,
            file_roman: false,
            file_words: true,
            gbk: false,
            convert: false,
            format: "flac".into(),
            delete_source: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormatDto {
    pub id: String,
    pub name: String,
    /// False when this computer needs MPV or `ffmpeg` for it.
    pub usable: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionDto {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub format: String,
    /// `queued`, `running`, `failed` or `done`.
    pub state: String,
    pub percent: u8,
    pub note: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TransfersDto {
    pub settings: DownloadSettingsDto,
    pub formats: Shared<FormatDto>,
    pub conversions: Shared<ConversionDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum DownloadAction {
    /// Songs of the list on screen; without ids all of it. `quality` like `320k`, else the preferred one.
    Add {
        #[serde(default)]
        track_ids: Vec<String>,
        #[serde(default)]
        quality: String,
    },
    /// Plays a finished one and goes on with the others.
    Play { id: i64 },
    /// Without ids: every one.
    Start {
        #[serde(default)]
        ids: Vec<i64>,
    },
    Pause {
        #[serde(default)]
        ids: Vec<i64>,
    },
    /// Off the list; files stay.
    Remove { ids: Vec<i64> },
    /// Takes the finished ones off the list.
    Clear,
    /// Any of the fields of `DownloadSettingsDto`.
    Set { settings: serde_json::Value },
    /// Songs of the list on screen or files, into `folder` or beside the source.
    Convert {
        #[serde(default)]
        track_ids: Vec<String>,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        folder: String,
        #[serde(default)]
        format: String,
        #[serde(default)]
        delete_source: bool,
    },
    StopConversion { id: i64 },
    RetryConversion { id: i64 },
    /// Without ids: the finished ones.
    RemoveConversions {
        #[serde(default)]
        ids: Vec<i64>,
    },
}
