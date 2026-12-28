//! New versions of the user's sources, from the address they were imported from. Looked for twice a day, and
//! at once when the server of a script says that it is too old.
use super::sources::ID;
use lx_contract::{newer, seal_of, FetchedSource, ScriptInfo};
use lx_runtime::lx_source::{self, State};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::mpsc,
    time::{Duration, Instant},
};

const FIRST: Duration = Duration::from_secs(60);
const OFTEN: Duration = Duration::from_secs(12 * 3600);
const AGAIN: Duration = Duration::from_secs(3600);
/// A script that keeps failing does not ask its author all the time.
const REST: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, PartialEq)]
enum Why {
    Time,
    /// Its server refused it, or its author announced something.
    Refused,
    Announced,
    /// The user wants to know, or wants it in place.
    Asked,
    Wanted,
}
struct Look {
    why: Why,
    answers: mpsc::Receiver<Vec<(String, String, Result<String, String>)>>,
}
struct New {
    version: String,
    text: String,
    url: String,
    /// The user changed the script, or something of another name stands at the address: never by itself.
    care: &'static str,
}
#[derive(Default)]
pub(super) struct Renewal {
    /// Addresses the user gave, by id.
    pub addresses: BTreeMap<String, String>,
    found: BTreeMap<String, New>,
    look: Option<Look>,
    looked: HashMap<String, Instant>,
    /// The address still had the version that is here.
    same: HashSet<String>,
    next: Option<Instant>,
    /// On their way into their place, and whether their server refused the old one.
    going: HashMap<String, (bool, Instant)>,
    out: Vec<FetchedSource>,
    told: HashSet<String>,
    /// The song that stopped because of an old script can be tried again.
    pub again: bool,
}

/// What differs between the script here and the text from its address. `None` if there is nothing new.
fn compare(s: &ScriptInfo, here: &[u8], text: &str) -> Result<Option<(String, &'static str)>, String> {
    let body = text.trim_start_matches('\u{feff}').trim_start();
    if !body.starts_with("/*") {
        return Err("这个网址上不是音源脚本".into());
    }
    if here == text.as_bytes() {
        return Ok(None);
    }
    let there = lx_source::parse_script_meta(&s.path, body);
    if newer(&s.version, &there.version) {
        return Ok(None);
    }
    let care = if !there.name.starts_with(s.name.trim_end_matches('…')) {
        "网址上是另一个音源"
    } else if !s.seal.is_empty() && s.seal != seal_of(here) {
        "你改过这个脚本，更新会换掉你的修改"
    } else {
        ""
    };
    Ok(Some((there.version, care)))
}

impl Renewal {
    pub fn open(addresses: BTreeMap<String, String>) -> Self {
        Self { addresses, ..Default::default() }
    }
    pub fn address(&self, s: &ScriptInfo) -> String {
        self.addresses.get(&s.id).cloned().unwrap_or_else(|| s.url.clone())
    }
    fn go(&mut self, scripts: &[&ScriptInfo], why: Why) -> bool {
        let wanted: Vec<(String, String)> = scripts.iter().map(|s| (s.id.clone(), self.address(s))).filter(|s| !s.1.is_empty()).collect();
        if wanted.is_empty() || self.look.is_some() {
            return false;
        }
        wanted.iter().for_each(|(id, _)| _ = self.looked.insert(id.clone(), Instant::now()));
        let (send, answers) = mpsc::channel();
        std::thread::spawn(move || {
            let all = wanted.into_iter().map(|(id, url)| { let got = lx_source::download(&url).map_err(|e| e.to_string()); (id, url, got) }).collect();
            let _ = send.send(all);
            lx_runtime::pulse::wake();
        });
        self.look = Some(Look { why, answers });
        true
    }
    pub fn check(&mut self, all: &[ScriptInfo], id: &str) -> Result<String, String> {
        let chosen: Vec<&ScriptInfo> = all.iter().filter(|s| if id.is_empty() { s.enabled } else { s.id == id }).filter(|s| !self.address(s).is_empty()).collect();
        if chosen.is_empty() {
            return Err(if id.is_empty() { "没有从网址导入的音源，从文件导入的可以填写更新网址" } else { "这个音源是从文件导入的，请先填写更新网址" }.into());
        }
        if !self.go(&chosen, Why::Asked) {
            return Err("正在检查，请稍等".into());
        }
        Ok("正在检查音源的新版本…".into())
    }
    pub fn update(&mut self, s: &ScriptInfo) -> Result<String, String> {
        if let Some(new) = self.found.remove(&s.id) {
            self.put(s, new.url, new.text);
        } else if self.address(s).is_empty() {
            return Err("这个音源是从文件导入的，请先填写更新网址".into());
        } else if !self.go(&[s], Why::Wanted) {
            return Err("正在检查，请稍等".into());
        }
        Ok(format!("正在更新音源「{}」…", s.name))
    }
    fn put(&mut self, s: &ScriptInfo, url: String, text: String) {
        self.going.insert(s.id.clone(), (lx_source::state(&s.path).stale.is_some(), Instant::now()));
        self.out.push(FetchedSource { name: s.name.clone(), text, url, renews: s.id.clone(), ..Default::default() });
    }
    pub fn take(&mut self) -> Vec<FetchedSource> {
        std::mem::take(&mut self.out)
    }
    /// The script starts: if a new version stands there, nothing known about the old one holds.
    pub fn started(&mut self, s: &ScriptInfo) {
        if let Some((refused, _)) = self.going.remove(&s.id) {
            lx_source::renewed(&s.path);
            self.same.remove(&s.id);
            self.again |= refused;
        }
    }
    pub fn readdressed(&mut self, id: &str) {
        self.found.remove(id);
        self.same.remove(id);
        self.looked.remove(id);
        self.told.retain(|t| !t.starts_with(id));
    }
    /// An announcement of the author waits until the address was looked at.
    pub fn may_hear(&self, s: &ScriptInfo, way: &str) -> bool {
        way == "off" || self.address(s).is_empty() || self.look.is_none() && self.same.contains(&s.id)
    }

    /// What to tell the user, if anything.
    pub fn poll(&mut self, gate: &dyn lx_contract::PluginGate, quiet: &HashSet<String>, way: &str) -> Option<String> {
        if !gate.is_plugin_enabled(ID) {
            return None;
        }
        // One that could not be put in place was told about.
        self.going.retain(|_, g| g.1.elapsed() < Duration::from_secs(30));
        if let Some(answer) = self.look.as_ref().map(|l| l.answers.try_recv()) {
            match answer {
                Ok(all) => {
                    let why = self.look.take()?.why;
                    return self.heard(gate, quiet, way, why, all);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.look = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            return None;
        }
        let waits = |path: &std::path::PathBuf| { let s = lx_source::state(path); s.stale.is_some() || s.update.is_some() };
        let troubled: Vec<_> = lx_source::active_scripts().into_iter().filter(waits).collect();
        if !troubled.is_empty() {
            let all = gate.lx_scripts();
            for s in all.iter().filter(|s| troubled.contains(&s.path)) {
                if self.going.contains_key(&s.id) {
                    continue;
                }
                let refused = lx_source::state(&s.path).stale.is_some();
                let rested = self.looked.get(&s.id).is_none_or(|at| at.elapsed() > REST);
                if self.address(s).is_empty() || way == "off" {
                    let what = if self.address(s).is_empty() { "它是从文件导入的，请在「音源」页填写更新网址，或者导入新的脚本" } else { "请在「音源」页检查更新" };
                    if refused && self.told.insert(format!("{}#old", s.id)) {
                        return Some(format!("音源「{}」的脚本太旧，它的服务器不再接受。{what}", s.name));
                    }
                } else if rested && self.go(&[s], if refused { Why::Refused } else { Why::Announced }) {
                    return None;
                }
            }
        }
        let next = *self.next.get_or_insert_with(|| if std::env::var_os("LX_UPDATE_SOON").is_some() { Instant::now() } else { Instant::now() + FIRST });
        if way != "off" && Instant::now() >= next {
            self.next = Some(Instant::now() + OFTEN);
            let all = gate.lx_scripts();
            self.go(&all.iter().filter(|s| s.enabled).collect::<Vec<_>>(), Why::Time);
        }
        None
    }
    fn heard(&mut self, gate: &dyn lx_contract::PluginGate, quiet: &HashSet<String>, way: &str, why: Why, all: Vec<(String, String, Result<String, String>)>) -> Option<String> {
        let scripts = gate.lx_scripts();
        let (mut news, mut trouble, mut same) = (Vec::new(), Vec::new(), Vec::new());
        let asked = matches!(why, Why::Asked | Why::Wanted);
        for (id, url, got) in all {
            let Some(s) = scripts.iter().find(|s| s.id == id) else { continue };
            let here = std::fs::read(&s.path).unwrap_or_default();
            let text = match got.and_then(|text| compare(s, &here, &text).map(|new| (text, new))) {
                Err(e) => {
                    self.next = self.next.map(|n| n.min(Instant::now() + AGAIN));
                    trouble.push(format!("没有查到音源「{}」的新版本：{e}", s.name));
                    continue;
                }
                Ok((_, None)) => {
                    self.found.remove(&id);
                    self.same.insert(id);
                    same.push(s);
                    continue;
                }
                Ok((text, Some((version, care)))) => (text, version, care),
            };
            let (text, version, care) = text;
            self.same.remove(&id);
            if why == Why::Wanted || way == "auto" && care.is_empty() && why != Why::Asked {
                self.found.remove(&id);
                self.put(s, url, text);
                continue;
            }
            // Some servers write every answer anew. Without another version that is no news.
            let other = version != s.version;
            if (asked || why == Why::Refused || other && !quiet.contains(&id)) && (self.told.insert(format!("{id}#{version}")) || asked) {
                news.push(s.name.clone());
            }
            self.found.insert(id, New { version, text, url, care });
        }
        if !news.is_empty() {
            return Some(format!("音源「{}」有新版本，可以在「音源」页更新", news.join("」「")));
        }
        if asked || why == Why::Refused {
            if !trouble.is_empty() {
                return Some(trouble.join("；"));
            }
            if why == Why::Refused {
                return same.first().filter(|s| self.told.insert(format!("{}#none", s.id))).map(|s| format!("音源「{}」的脚本太旧，它的服务器不再接受，原来的网址上也还没有新版本。请向作者要新的网址，在「音源」页填写", s.name));
            }
            return match same[..] {
                _ if !self.out.is_empty() => None,
                [one] => Some(format!("音源「{}」已经是最新的", one.name)),
                [] => None,
                _ => Some("音源都已经是最新的".into()),
            };
        }
        None
    }
    /// One line about the version of a script, and what helps.
    pub fn note(&self, s: &ScriptInfo, state: &State) -> (String, &'static str) {
        if self.going.contains_key(&s.id) {
            return ("正在更新…".into(), "");
        }
        if let Some(new) = self.found.get(&s.id) {
            let version = new.version.trim_start_matches(['v', 'V']);
            let what = if version.is_empty() || new.version == s.version { "有新版本".into() } else { format!("有新版本 {version}") };
            return (if new.care.is_empty() { what } else { format!("{what}。{}", new.care) }, "update");
        }
        if state.stale.is_some() {
            return if self.address(s).is_empty() {
                ("脚本太旧，它的服务器不再接受。填写更新网址，或者导入新的脚本".into(), "address")
            } else if self.same.contains(&s.id) {
                ("脚本太旧，它的服务器不再接受，更新网址上还没有新版本".into(), "address")
            } else {
                ("脚本太旧，它的服务器不再接受".into(), "check")
            };
        }
        match &state.update {
            Some((log, url)) => {
                let log = log.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("  ");
                (if log.is_empty() { "作者发布了新版本".into() } else { format!("新版本：{log}") }, if url.starts_with("http") { "open" } else if self.address(s).is_empty() { "address" } else { "check" })
            }
            None => Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_real_new_version_counts() {
        let old = "/**\n * @name 甲\n * @version 1.2\n */ a";
        let s = ScriptInfo { name: "甲".into(), version: "1.2".into(), seal: seal_of(old.as_bytes()), path: "a.js".into(), ..Default::default() };
        let see = |s: &ScriptInfo, here: &str, text: &str| compare(s, here.as_bytes(), text);
        assert_eq!(see(&s, old, old), Ok(None));
        assert_eq!(see(&s, old, &old.replace("1.2", "1.1")), Ok(None));
        assert_eq!(see(&s, old, &old.replace("1.2", "1.10")), Ok(Some(("1.10".into(), ""))));
        assert!(see(&s, old, &old.replace("甲", "乙")).unwrap().unwrap().1.contains("另一个"));
        assert!(see(&s, &old.replace(" a", " b"), &old.replace("1.2", "2")).unwrap().unwrap().1.contains("你改过"));
        assert!(see(&s, old, "<html>").is_err());
    }
}
