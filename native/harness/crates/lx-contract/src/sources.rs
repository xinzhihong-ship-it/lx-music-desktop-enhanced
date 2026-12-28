//! Custom sources (`.js` scripts of the user), shared by every shell.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A script the plugin host has installed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScriptInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// Where it was imported from, empty for a file.
    pub url: String,
    /// `seal_of` the text that came from there. Another one now means the user changed the script.
    pub seal: String,
    pub path: std::path::PathBuf,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceAbilityDto {
    pub platform: String,
    pub label: String,
    /// Names of the qualities, best first.
    pub qualities: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceScriptDto {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub url: String,
    pub enabled: bool,
    /// off, unknown (not started yet), starting, ready or failed
    pub phase: String,
    pub error: String,
    pub platforms: Vec<SourceAbilityDto>,
    /// The script also has lyrics or covers for local songs.
    pub local: bool,
    /// Its author announced a new version.
    pub update: Option<String>,
    pub update_url: String,
    /// Whether to say so.
    pub alerts: bool,
    /// What there is to say about its version, and what helps: `update`, `check`, `address`, `open` or nothing.
    pub note: String,
    pub remedy: String,
    /// Its engine is in memory now.
    pub running: bool,
    pub memory_kb: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceTestRowDto {
    pub level: String,
    /// pass, less, unknown, unsupported or failed
    pub kind: String,
    /// The quality that came back.
    pub got: String,
    pub detail: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceTestBlockDto {
    pub script: String,
    pub platform: String,
    pub label: String,
    pub song: String,
    /// ok, warn, fail or empty while it is running
    pub state: String,
    pub best: String,
    pub summary: String,
    pub rows: Vec<SourceTestRowDto>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceTestDto {
    pub running: bool,
    pub stopped: bool,
    pub done: usize,
    pub total: usize,
    pub now: String,
    pub blocks: Vec<SourceTestBlockDto>,
    /// The words used last, by platform.
    pub words: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourcesDto {
    /// False when custom sources are switched off in the plugin center.
    pub enabled: bool,
    /// In the order in which they are asked.
    pub scripts: Vec<SourceScriptDto>,
    pub test: SourceTestDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SourceAction {
    /// Run a script now to learn what it can do.
    Start { id: String },
    /// Earlier or later in the order.
    Move { id: String, delta: i32 },
    Alerts { id: String, enabled: bool },
    /// Look for a new version where it came from. Without an id: of all of them.
    Check {
        #[serde(default)]
        id: String,
    },
    /// Put the new version in its place.
    Update { id: String },
    /// Where new versions come from, empty for the address it was imported from.
    Address { id: String, url: String },
    /// Ask for every quality of the platforms with words, and look at the files.
    Test {
        #[serde(default)]
        scripts: Vec<String>,
        #[serde(default)]
        words: BTreeMap<String, String>,
    },
    StopTest,
}

/// A script that arrived over the network.
#[derive(Debug, Clone, Default)]
pub struct FetchedSource {
    pub name: String,
    pub text: String,
    /// Empty when it came from the user's cloud.
    pub url: String,
    /// The connected device that shared it.
    pub from: String,
    /// The id of the source it is a new version of.
    pub renews: String,
}
pub fn seal_of(text: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text).iter().map(|b| format!("{b:02x}")).collect()
}

/// A plugin of the user, for other devices.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    /// Names in the folder of the plugins, and where they are.
    pub files: Vec<(String, std::path::PathBuf)>,
}
/// One that came from another device.
#[derive(Debug, Clone, Default)]
pub struct FetchedPlugin {
    pub id: String,
    pub name: String,
    pub from: String,
    pub files: Vec<crate::PackageFile>,
}
