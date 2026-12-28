//! The market of plugins, and packages that bring some: what is offered, and what waits for the user's yes.
use crate::{LineDto, Shared};
use serde::{Deserialize, Serialize};

pub const MARKET: &str = "integration.plugin-market";
/// The ending of a package. It is a zip with the files as they lie in the folder of the plugins.
pub const PACKAGE_ENDING: &str = "lxplugin";

/// What a market says about one plugin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub group: String,
    /// The package, as seen from the index.
    pub file: String,
    pub sha256: String,
    pub size: u64,
    /// The day of this version.
    pub updated: String,
    /// Optional marketplace-wide package counts. Missing is distinct from zero.
    pub downloads: Option<u64>,
    pub downloads_7d: Option<u64>,
    /// What is new in it.
    pub news: String,
    pub homepage: String,
    pub license: String,
    /// The servers it asks.
    pub hosts: Vec<String>,
    pub programs: Vec<String>,
    /// The oldest player it works with.
    pub player: String,
}

/// The file every market has.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketIndex {
    pub format: u32,
    pub name: String,
    /// Where a package is handed in, for a browser.
    pub submit: String,
    /// When it was written, in seconds since 1970. Markets made with older tools do not say.
    pub made: u64,
    pub plugins: Vec<MarketItem>,
}
impl MarketIndex {
    /// Whether this one was written after `other`, which is the same list by another line. Without the time
    /// only a higher version tells: what one of them lacks may have been added or taken away.
    pub fn after(&self, other: &Self) -> bool {
        if self.made > 0 && other.made > 0 {
            return self.made > other.made;
        }
        let ahead = |a: &Self, b: &Self| a.plugins.iter().any(|x| b.plugins.iter().any(|y| x.id == y.id && newer(&x.version, &y.version)));
        ahead(self, other) && !ahead(other, self)
    }
}
#[test]
fn the_later_list_is_known() {
    let list = |made: u64, all: &[(&str, &str)]| MarketIndex { made, plugins: all.iter().map(|(id, v)| MarketItem { id: (*id).into(), version: (*v).into(), ..Default::default() }).collect(), ..Default::default() };
    let (old, new) = (list(0, &[("a", "2.1.18"), ("b", "1.0")]), list(0, &[("a", "2.1.22"), ("b", "1.0")]));
    assert!(new.after(&old) && !old.after(&new) && !old.after(&old));
    // Taken out of the market: a list that still has it is not a later one.
    assert!(!old.after(&list(0, &[("b", "1.0")])));
    assert!(list(9, &[]).after(&list(8, &[("a", "3")])) && !list(8, &[("a", "3")]).after(&list(9, &[])));
    assert!(list(9, &[("a", "2")]).after(&list(0, &[("a", "1")])));
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MarketEntryDto {
    #[serde(flatten)]
    pub item: MarketItem,
    pub kind: String,
    /// The version that is here, empty if there is none.
    pub installed: String,
    pub update: bool,
    /// The player is too old for it.
    pub too_old: bool,
}

/// A plugin in a package that waits.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArrivedPluginDto {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub kind: String,
    /// The version it takes the place of.
    pub replaces: String,
    pub hosts: Vec<String>,
    /// Those the version that is here does not ask.
    pub new_hosts: Vec<String>,
    /// Commands besides the usual ones.
    pub commands: Vec<String>,
    pub programs: Vec<String>,
    /// Only one of its kind is in use: this one waits until it is chosen.
    pub chosen_later: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArrivedDto {
    /// The file or address it came from.
    pub from: String,
    /// From the market, and the same as the market says.
    pub checked: bool,
    pub size: u64,
    pub files: usize,
    pub plugins: Vec<ArrivedPluginDto>,
    /// What is unusual about it, such as a whole program inside.
    #[serde(default)]
    pub notes: Vec<String>,
}
/// What the maker of a plugin should know before it is given to others.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginCheck {
    /// It does not work like this.
    pub problems: Vec<String>,
    /// It works, but it could be better.
    pub advice: Vec<String>,
    pub active: bool,
    /// Bytes of all files, and how many there are.
    pub size: u64,
    pub files: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketDto {
    pub name: String,
    /// Where the index lies.
    pub address: String,
    pub submit: String,
    /// `""` before anything was asked, `loading`, `ready` or `failed`.
    pub state: String,
    pub error: String,
    pub items: Shared<MarketEntryDto>,
    /// A market without counters uses only downloads verified on this device.
    pub local_stats: bool,
    pub updates: usize,
    /// The plugin that is fetched now, or the address of a package.
    pub busy: String,
    /// How many of the new versions are still to come.
    pub updating: usize,
    pub waiting: Option<ArrivedDto>,
    /// The ways to files on GitHub, and the name of the one the list came by.
    pub lines: Vec<LineDto>,
    pub by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum MarketAction {
    /// `quiet`: only if there is nothing yet, or it is old.
    Refresh {
        #[serde(default)]
        quiet: bool,
    },
    /// Another market. Empty for the usual one.
    Address { url: String },
    /// Another way to files on GitHub.
    AddLine { address: String },
    RemoveLine { address: String },
    SwitchLine { address: String, on: bool },
    /// The one to ask first. Empty for the one that answered last.
    FirstLine { address: String },
    /// How fast each of them is, off or not.
    TestLines,
    /// Fetches a plugin of the market. It waits for `confirm` then.
    Install { id: String },
    /// Looks for new versions of the plugins that are here and says what it found.
    Check,
    /// Installs all of them, one after another. One that wants more than before waits for `confirm`.
    UpdateAll,
    /// Not the versions that are new now. They stay in the market, but nobody is asked about them again.
    Later,
    /// A package or the file of a single plugin, by address or as a file of this computer.
    Import {
        #[serde(default)]
        url: String,
        #[serde(default)]
        path: String,
    },
    Confirm,
    Cancel,
    /// Writes a plugin as a package.
    Pack { plugin_id: String, target_path: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackageFile {
    pub path: String,
    pub data: Vec<u8>,
}
/// What the runtime should fetch for the market.
#[derive(Debug, Clone)]
pub enum MarketWant {
    /// The latest of what these addresses give.
    Index(Vec<String>),
    Package { urls: Vec<String>, sha256: String },
    /// Lines, each with the address of an index there.
    Lines(Vec<(String, String)>),
}
#[derive(Debug, Clone)]
pub enum MarketArrival {
    /// With the address that answered.
    Index(Result<(String, MarketIndex), String>),
    Package(Result<Vec<PackageFile>, String>),
    /// A line, and its milliseconds.
    Line(String, Result<u32, String>),
}

/// Whether version `a` comes after version `b`. Numbers count as numbers, and `1.0-beta` comes before `1.0`.
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| {
        let v = v.trim().trim_start_matches(['v', 'V']).to_owned();
        let (main, early) = v.split_once('-').map_or((v.as_str(), None), |(m, e)| (m, Some(e.to_owned())));
        let mut numbers: Vec<u64> = main.split('.').map(|n| n.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect();
        while numbers.last() == Some(&0) {
            numbers.pop();
        }
        (numbers, early.is_none(), early.unwrap_or_default())
    };
    parts(a) > parts(b)
}
#[test]
fn versions_have_an_order() {
    for (a, b) in [("1.0.1", "1.0.0"), ("1.10", "1.9.9"), ("v2", "1.99"), ("1.0", "1.0-beta"), ("1.0-beta", "0.9"), ("0.1", "")] {
        assert!(newer(a, b), "{a} {b}");
        assert!(!newer(b, a), "{b} {a}");
    }
    assert!(!newer("1.0", "1.0.0") && !newer("1.0.0", "1.0"));
}
