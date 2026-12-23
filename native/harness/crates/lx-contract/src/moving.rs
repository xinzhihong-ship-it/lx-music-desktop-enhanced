//! Moving in from the original player, and taking settings from one computer to another.
use crate::KernelCommand;
use serde::{Deserialize, Serialize};

/// What can be taken from the original player.
pub const PARTS: [(&str, &str); 7] = [
    ("lists", "歌单"),
    ("settings", "设置"),
    ("hotkeys", "快捷键"),
    ("sources", "自定义音源"),
    ("dislikes", "不喜欢的歌曲"),
    ("effects", "音效预设"),
    ("lyrics", "改过的歌词"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum MovingAction {
    /// From the data folder of the original player, without `folder` from the one found on this
    /// computer. `parts` are ids of `PARTS`, none for all. Doing it again adds what is new.
    Original {
        #[serde(default)]
        folder: String,
        #[serde(default)]
        parts: Vec<String>,
    },
    /// A backup of the original or of this program with lists, settings or both.
    File { path: String },
    /// Writes the settings of this program to a new file. No passwords, no lists.
    SaveSettings { path: String },
}

/// What came of it, and what the plugin host is to do for the rest.
#[derive(Debug, Clone, Default)]
pub struct Moved {
    pub commands: Vec<KernelCommand>,
    pub text: String,
}
