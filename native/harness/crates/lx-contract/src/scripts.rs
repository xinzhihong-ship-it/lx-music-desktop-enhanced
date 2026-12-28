use serde::{Deserialize, Serialize};

/// An enabled plugin of the user that is a script.
#[derive(Debug, Clone, PartialEq)]
pub struct UserScript {
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: std::path::PathBuf,
    pub domains: Vec<String>,
    /// Commands it may give besides the usual ones.
    pub commands: Vec<String>,
    /// Programs of this computer it wants to run, the folder of the plugins and what the user agreed to.
    pub programs: Vec<String>,
    pub home: std::path::PathBuf,
    pub seal: String,
}
/// What a new script can begin with, a line each: id, name, what it is.
pub const STARTERS: &str = include_str!("../assets/starters.tsv");
/// Whether new plugins of this group are scripts that begin with one of these.
pub fn has_starters(group: &str) -> bool {
    !["theme", "layout", "language", "font", "source", "audio-engine", "video-engine", "video-player"].contains(&group)
}
/// What the user agrees to when a plugin wants to run programs: these programs, for this script and no other.
/// A program that came with the plugin is part of it, so another one in its place is asked about again.
pub fn seal(programs: &[String], code: &[u8], home: &std::path::Path) -> String {
    use sha2::{Digest, Sha256};
    let mut all = Sha256::new();
    all.update(serde_json::to_vec(programs).unwrap_or_default());
    all.update([0]);
    all.update(code);
    for path in programs.iter().filter_map(|name| brought(name, home)) {
        let mut one = Sha256::new();
        if std::fs::File::open(path).and_then(|mut f| std::io::copy(&mut f, &mut one)).is_ok() {
            all.update([1]);
            all.update(one.finalize());
        }
    }
    all.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
/// `folder/name` is a program in the folder of the plugins.
pub fn brought(name: &str, home: &std::path::Path) -> Option<std::path::PathBuf> {
    let clean = name.replace('\\', "/");
    if std::path::Path::new(name).is_absolute() || !clean.contains('/') || clean.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return None;
    }
    let path = home.join(&clean);
    Some(if cfg!(windows) && path.extension().is_none() { path.with_extension("exe") } else { path })
}
/// A function that a plugin takes over or adds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OfferDto {
    pub name: String,
    /// When it is asked, empty for always: `source=demo`
    pub when: String,
    pub about: String,
}
/// A function that other programs can ask, see `Caller`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InterfaceDto {
    pub name: String,
    /// Empty for those the player comes with.
    pub plugin: String,
    /// When the plugin is asked, empty for always: `source=demo`
    pub when: String,
    pub about: String,
    pub takes: String,
    pub gives: String,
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
    pub offers: Vec<OfferDto>,
    /// What it adds and changes, in a few words for people.
    #[serde(default)]
    pub does: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum ScriptAction {
    /// Does one of the things the plugin offers.
    Act { id: String, name: String },
}

/// What to say to an AI that is to write a plugin. It stands in the guide; `mcp` is the address of this player.
pub fn ai_request(mcp: Option<&str>) -> String {
    let guide = crate::PLUGIN_GUIDE;
    let part = guide.split("### 让 AI 来写").nth(1).and_then(|p| p.split("```text").nth(1)).and_then(|p| p.split("```").next()).unwrap_or_default();
    part.trim_start().replace("http://127.0.0.1:19520/mcp", mcp.unwrap_or("http://127.0.0.1:19520/mcp"))
}
#[cfg(test)]
mod ai {
    #[test]
    fn the_request_stands_in_the_guide() {
        let said = super::ai_request(Some("http://127.0.0.1:1/mcp"));
        assert!(said.contains("http://127.0.0.1:1/mcp") && said.contains("lx_plugin_dev") && said.trim_end().ends_with("我要的功能："), "{said}");
    }
}
