use serde::{Deserialize, Serialize};

/// An enabled plugin of the user that is a script.
#[derive(Debug, Clone, PartialEq)]
pub struct UserScript {
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: std::path::PathBuf,
    pub domains: Vec<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScriptDto {
    /// Id of the plugin.
    pub id: String,
    /// `starting`, `running` or `failed`.
    pub state: String,
    pub error: String,
    pub log: Vec<String>,
    pub actions: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum ScriptAction {
    /// Does one of the things the plugin offers.
    Act { id: String, name: String },
}
