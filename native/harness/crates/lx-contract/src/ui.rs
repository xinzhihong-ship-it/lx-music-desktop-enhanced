//! What plugins add to the interface and change in it, shared by every shell.
use crate::memo::Shared;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What happens on a click.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActDto {
    /// `plugin#function`, for `UiAction::Press`.
    pub run: String,
    /// Another page of a plugin: `plugin/id`.
    pub page: String,
    pub args: Value,
    pub url: String,
}
impl ActDto {
    pub fn is_empty(&self) -> bool {
        self.run.is_empty() && self.page.is_empty() && self.url.is_empty()
    }
}
/// Something to set or to press.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlDto {
    /// `button`, `switch`, `choice`, `input`, `slider` or `color`.
    pub kind: String,
    pub label: String,
    pub icon: String,
    pub value: Value,
    /// Value and name.
    pub options: Vec<(String, String)>,
    pub low: f64,
    pub high: f64,
    pub step: f64,
    pub unit: String,
    pub hint: String,
    /// What is typed is a number.
    pub number: bool,
    pub off: bool,
    pub act: ActDto,
}
/// A part of a page. Every shell draws all of them, except `html`, which needs a browser.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockDto {
    /// `title`, `text`, `rule`, `group`, `row`, `buttons`, `songs`, `tiles`, `image`, `progress`, `video` or `html`.
    pub kind: String,
    pub name: String,
    pub note: String,
    pub icon: String,
    pub cover: String,
    pub value: f64,
    pub act: ActDto,
    pub controls: Vec<ControlDto>,
    pub items: Vec<BlockDto>,
    /// Songs as plugins know them: `name`, `singer`, `album`, `cover`, `duration` and more.
    pub songs: Vec<Value>,
    /// What `html` is told, again whenever it changes. The episodes of a `video`: `items`, `index`, `at`, `auto`.
    pub data: Value,
}
/// Something new at a place of the interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EntryDto {
    pub plugin: String,
    /// `side`, `foot`, `bar`, `lyrics`, `home`, `song`, `list`, or the way to a group: `设置 › 外观 › 歌词`.
    pub at: String,
    /// The name of a neighbour.
    pub before: String,
    pub after: String,
    #[serde(flatten)]
    pub block: BlockDto,
}
/// Something that is there already and is to be different.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangeDto {
    pub plugin: String,
    /// The name it has, with what it stands in before it if there are several: `歌词 › 时间`. `*` stands for anything.
    /// `command:next-track` means whatever gives this command.
    pub what: String,
    pub hide: bool,
    pub name: Option<String>,
    pub note: Option<String>,
    pub before: String,
    pub after: String,
    /// In place of its own.
    pub controls: Vec<ControlDto>,
    pub act: ActDto,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageDto {
    /// `plugin/id`
    pub id: String,
    pub args: Value,
    pub name: String,
    pub note: String,
    /// The page it belongs to, and the pages beside it with their names.
    pub parent: String,
    pub tabs: Vec<(String, String)>,
    pub blocks: Vec<BlockDto>,
    pub loading: bool,
    pub error: String,
}
/// Looks that a plugin adds, for the shells that are web pages.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StyleDto {
    pub plugin: String,
    pub css: String,
}
/// Controls for videos that a plugin draws. Only those of the active plugin are used.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerDto {
    pub plugin: String,
    pub html: String,
    pub height: f64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UiDto {
    pub entries: Shared<EntryDto>,
    pub changes: Shared<ChangeDto>,
    pub styles: Shared<StyleDto>,
    pub players: Shared<PlayerDto>,
    /// Those that somebody looked at a moment ago.
    pub pages: Shared<PageDto>,
    /// A page a plugin wants to show, and how often one did.
    pub go: u64,
    pub go_to: ActDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum UiAction {
    /// Somebody looks at this page. Said again every few seconds, or it is forgotten.
    Look {
        page: String,
        #[serde(default)]
        args: Value,
    },
    /// `run` is that of an `ActDto`. `tracks`: songs of the shown list it is about. `list`: the playlist.
    Press {
        run: String,
        #[serde(default)]
        value: Value,
        #[serde(default)]
        tracks: Vec<String>,
        #[serde(default)]
        list: String,
    },
    /// Shows songs of a page as a list, and plays the one at `index`.
    Songs {
        title: String,
        songs: Vec<Value>,
        #[serde(default)]
        index: Option<usize>,
    },
}

/// Steps of the way to something: `歌词 › 时间` or `歌词 > 时间`.
pub fn way(what: &str) -> Vec<&str> {
    what.split(['›', '>']).map(str::trim).filter(|p| !p.is_empty()).collect()
}
/// `pattern` may have `*` for anything.
pub fn fits(pattern: &str, name: &str) -> bool {
    let name = name.trim();
    let Some((first, rest)) = pattern.split_once('*') else { return pattern == name };
    let Some(mut left) = name.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or_default();
    for part in parts {
        let Some(at) = left.find(part) else { return false };
        left = &left[at + part.len()..];
    }
    left.ends_with(last)
}
impl ChangeDto {
    /// Whether this means what is called `name` and stands in `inside`: the page, the group, the menu.
    pub fn means(&self, name: &str, inside: &[&str]) -> bool {
        let mut steps = way(&self.what);
        steps.pop().is_some_and(|last| fits(last, name)) && steps.iter().all(|s| inside.iter().any(|i| fits(s, i)))
    }
    /// Whether this means whatever gives the command `cmd`.
    pub fn means_command(&self, cmd: &str) -> bool {
        self.what.strip_prefix("command:").is_some_and(|c| c.trim() == cmd)
    }
}

#[test]
fn names_and_ways() {
    assert_eq!(way("设置 › 外观>歌词"), ["设置", "外观", "歌词"]);
    for (pattern, name, is) in [("时间", " 时间 ", true), ("-*", "-0.5", true), ("*秒", "+0.5 秒", true), ("*0*秒", "+0.5 秒", true), ("a*a", "a", false), ("时间", "时", false), ("*", "", true)] {
        assert_eq!(fits(pattern, name), is, "{pattern} {name}");
    }
    let change = ChangeDto { what: "歌词 › 时*".into(), ..Default::default() };
    assert!(change.means("时间", &["歌词"]) && !change.means("时间", &["设置"]));
}
