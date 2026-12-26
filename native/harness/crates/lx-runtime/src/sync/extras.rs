//! What only native versions share: custom sources and the plugins of the user. The original does not know these calls
//! and never gets them.
//!
//! Each side looks at what the other one has and takes what it lacks, so both do the same. What is removed here stays
//! removed here, and is not removed there. Sources can contain keys and plugins are programs, so unlike the lists they
//! are sealed with the key both devices got when they were paired.
use super::copying::{Look, SETTINGS};
use super::session::Session;
use super::wire::random;
use super::{lock, Core, Role};
use crate::{pulse, Result};
use aes_gcm::{aead::{Aead, KeyInit, Payload}, Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub const SOURCE: &str = "source";
pub const PLUGIN: &str = "plugin";
/// Everything that can be left out, the parts of the original first.
pub const KINDS: [&str; 5] = ["list", "dislike", SOURCE, PLUGIN, SETTINGS];
/// Tells the other side that something changed here.
const CHANGED: &str = "extra_sync_changed";
const LIST: &str = "extra_sync_list";
const TEXT: &str = "extra_sync_text";
const MOST: usize = 500;
/// After an error both sides look once more.
const AGAIN: Duration = Duration::from_secs(5);
/// Of the files of a plugin, which can be a font.
const LARGEST: u64 = 24 * 1024 * 1024;

/// What is shared with other devices.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Kinds(BTreeSet<String>);
impl Default for Kinds {
    /// Plugins change how the player looks and what it does, so somebody has to want them everywhere.
    fn default() -> Self {
        Self(["list", "dislike", SOURCE].map(String::from).into())
    }
}

/// A source or plugin of this device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    pub kind: String,
    /// The name of a source, the id of a plugin.
    pub key: String,
    pub name: String,
    pub version: String,
    pub url: String,
    /// It is offered to others, and a new version from them is welcome.
    pub enabled: bool,
    /// The name in the package, and where it lies.
    pub files: Vec<(String, PathBuf)>,
    pub hash: String,
}
impl Thing {
    /// All of it in one piece, always the same for the same files.
    pub fn text(&self) -> Result<String> {
        if self.kind == SOURCE {
            return Ok(std::fs::read_to_string(&self.files.first().ok_or("没有文件")?.1)?);
        }
        let mut size = 0;
        let mut all = BTreeMap::new();
        for (name, path) in &self.files {
            size += std::fs::metadata(path)?.len();
            if size > LARGEST {
                return Err("插件太大".into());
            }
            all.insert(name, STANDARD.encode(std::fs::read(path)?));
        }
        Ok(serde_json::to_string(&all)?)
    }
    /// Knows itself by what is in it. `None` if it cannot be read or is too large.
    pub fn hashed(mut self) -> Option<Self> {
        self.hash = hash(self.text().ok()?.as_bytes());
        Some(self)
    }
}
/// A source or plugin that came from another device.
#[derive(Clone, Debug, PartialEq)]
pub struct NewThing {
    pub from: String,
    pub kind: String,
    pub key: String,
    pub name: String,
    pub url: String,
    pub text: String,
}
impl NewThing {
    /// The files of a plugin.
    pub fn files(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let all: BTreeMap<String, String> = serde_json::from_str(&self.text)?;
        all.into_iter().map(|(name, data)| Ok((name, STANDARD.decode(data)?))).collect()
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Offer {
    kind: String,
    key: String,
    name: String,
    version: String,
    url: String,
    hash: String,
}
#[derive(Debug, PartialEq)]
enum Step {
    Same,
    Take,
    Leave,
}
/// What one side has told the other, and when to ask again after an error.
#[derive(Default)]
pub(super) struct Told {
    state: Option<u64>,
    again: Option<Instant>,
}
/// Key and hash of what both devices had when they last agreed.
type Base = BTreeMap<String, String>;

fn hash(text: &[u8]) -> String {
    Sha256::digest(text).iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether version `a` comes after `b`.
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| {
        let mut all: Vec<u64> = v.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(|n| n.parse().unwrap_or(0)).collect();
        while all.last() == Some(&0) {
            all.pop();
        }
        all
    };
    parts(a) > parts(b)
}

fn decide(own: &[Thing], offer: &Offer, base: &Base) -> Step {
    if own.iter().any(|s| s.kind == offer.kind && s.hash == offer.hash) {
        return Step::Same;
    }
    let base = base.get(&offer.key);
    let here = own.iter().filter(|s| s.kind == offer.kind && s.key == offer.key).max_by_key(|s| s.enabled);
    let take = match here {
        // It was here once: removed on purpose.
        None => base.is_none(),
        Some(s) if !s.enabled => false,
        // Nothing new there; the other device takes the one from here.
        Some(_) if base == Some(&offer.hash) => false,
        Some(s) => base == Some(&s.hash) || newer(&offer.version, &s.version),
    };
    if take { Step::Take } else { Step::Leave }
}

fn cipher(key: &str) -> Result<Aes256Gcm> {
    let key = STANDARD.decode(key).ok().filter(|k| k.len() >= 16).ok_or("无效的同步密钥")?;
    let key = Sha256::new().chain_update(b"lx-music extras").chain_update(key).finalize();
    Ok(Aes256Gcm::new(&key))
}
/// `about` says what the text answers, so that an old answer cannot be used again.
fn seal(text: &str, key: &str, about: &str) -> Result<String> {
    let nonce: [u8; 12] = random();
    let sealed = cipher(key)?.encrypt(Nonce::from_slice(&nonce), Payload { msg: text.as_bytes(), aad: about.as_bytes() }).map_err(|_| "无法加密同步内容")?;
    Ok(STANDARD.encode([&nonce[..], &sealed].concat()))
}
fn unseal(text: &str, key: &str, about: &str) -> Result<String> {
    let data = STANDARD.decode(text)?;
    let (nonce, data) = data.split_at_checked(12).ok_or("无效的同步数据")?;
    let open = cipher(key)?.decrypt(Nonce::from_slice(nonce), Payload { msg: data, aad: about.as_bytes() }).map_err(|_| "无效的同步数据")?;
    Ok(String::from_utf8(open)?)
}

/// Asks the other side for something it seals. `None` if it does not share that or has not read it yet.
pub(super) fn ask(session: &Session, what: &str, kind: &str, about: &str) -> Result<Option<String>> {
    let id = hash(&random::<16>());
    let reply = session.peer.call(what, json!([id, kind, about]))?;
    reply.as_str().map(|t| unseal(t, &session.key, &format!("{what} {id} {kind} {about}"))).transpose()
}
pub(super) fn seal_answer(session: &Session, text: &str, what: &str, id: &str, kind: &str, about: &str) -> Result<Value> {
    seal(text, &session.key, &format!("{what} {id} {kind} {about}")).map(Value::from)
}

impl Core {
    pub(super) fn shares(&self, kind: &str) -> bool {
        let config = lock(&self.config);
        if kind == SETTINGS { !config.no_settings } else { config.kinds.0.contains(kind) }
    }
    fn left_out(&self, kind: &str, key: &str) -> bool {
        lock(&self.config).left_out.contains(&format!("{kind}:{key}"))
    }
}

impl Session {
    /// The other side knows these calls.
    pub(super) fn with_extras(&self) {
        self.extras.store(true, Ordering::Release);
        self.look.store(true, Ordering::Release);
        // What this device has is only known while somebody asks for it.
        pulse::wake();
    }
    /// Called again and again while the devices are connected.
    pub(super) fn follow_extras(&self, core: &Core, told: &mut Told) {
        if !self.extras.load(Ordering::Acquire) {
            return;
        }
        let now = core.things_changed.load(Ordering::Acquire);
        // Also at first: it may have asked before this device knew its own.
        if told.again.is_some_and(|t| t.elapsed() >= AGAIN) {
            *told = Told::default();
        }
        if told.state.replace(now) != Some(now) {
            self.look.store(true, Ordering::Release);
            // It has to hear of it, or it would wait for the next change.
            if self.peer.call(CHANGED, json!([])).is_err() {
                told.again = Some(Instant::now());
            }
        }
        if self.look.swap(false, Ordering::AcqRel) {
            for (i, kind) in [SOURCE, PLUGIN].into_iter().enumerate() {
                match self.look_at(core, kind, self.how(i)) {
                    Ok(Some(came)) => self.looked(i, came),
                    Ok(None) => {}
                    Err(_) if self.peer.is_closed() => {}
                    Err(e) => {
                        let what = if kind == SOURCE { "音源" } else { "插件" };
                        core.message(&format!("与「{}」同步{what}失败：{e}", self.name));
                        told.again = Some(Instant::now());
                    }
                }
            }
        }
    }
    /// How many of them come here, or `None` if the other side has not said yet what it has.
    fn look_at(&self, core: &Core, kind: &str, how: Look) -> Result<Option<usize>> {
        if !core.shares(kind) {
            return Ok(Some(0));
        }
        let Some(own) = lock(&core.things).clone() else {
            self.look.store(true, Ordering::Release);
            return Ok(None);
        };
        // Switched off there, or not read yet; it says when that changes.
        let Some(list) = ask(self, LIST, kind, "")? else { return Ok(None) };
        let offers: Vec<Offer> = serde_json::from_str(&list)?;
        let place = core.snapshot(&self.id, kind);
        let mut base: Base = core.open(place.clone()).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let before = base.clone();
        let (mut result, mut came) = (Ok(()), 0);
        for offer in offers.into_iter().take(MOST).filter(|o| o.kind == kind && !core.left_out(kind, &o.key)) {
            let step = match (decide(&own, &offer, &base), how) {
                (Step::Same, _) | (_, Look::Leave) => Step::Same,
                (_, Look::Take) => Step::Take,
                (step, Look::Usual) => step,
            };
            match step {
                Step::Leave => continue,
                Step::Same => {}
                Step::Take => {
                    let text = match ask(self, TEXT, kind, &offer.hash) {
                        Ok(Some(text)) if hash(text.as_bytes()) == offer.hash => text,
                        // Gone or changed since it was offered; it says so.
                        Ok(_) => continue,
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    };
                    let new = NewThing { from: self.name.clone(), kind: offer.kind, key: offer.key.clone(), name: offer.name, url: offer.url, text };
                    lock(&core.new_things).push(new);
                    came += 1;
                    pulse::wake();
                }
            }
            base.insert(offer.key, offer.hash);
        }
        if base != before {
            core.write(place, &json!(base))?;
        }
        result.map(|()| Some(came))
    }
    /// What the other side asks; `None` for calls that are not about these.
    pub(super) fn answer_extras(&self, core: &Core, name: &str, args: &[Value]) -> Option<Result<Value>> {
        let text = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or_default();
        let (id, kind, about) = (text(0), text(1), text(2));
        let fits = |t: &&Thing| t.enabled && t.kind == kind && !core.left_out(kind, &t.key);
        let answer = match name {
            CHANGED => {
                self.look.store(true, Ordering::Release);
                return Some(Ok(Value::Null));
            }
            _ if !matches!(name, LIST | TEXT) => return None,
            _ if !matches!(kind, SOURCE | PLUGIN) || !core.shares(kind) => return Some(Ok(Value::Null)),
            LIST => lock(&core.things).as_ref().map(|own| {
                let offer = |t: &Thing| Offer { kind: t.kind.clone(), key: t.key.clone(), name: t.name.clone(), version: t.version.clone(), url: t.url.clone(), hash: t.hash.clone() };
                json!(own.iter().filter(fits).map(offer).collect::<Vec<_>>()).to_string()
            }),
            _ => {
                let thing = lock(&core.things).iter().flatten().filter(fits).find(|t| t.hash == about).cloned();
                thing.and_then(|t| t.text().ok())
            }
        };
        Some(answer.map_or(Ok(Value::Null), |t| seal_answer(self, &t, name, id, kind, about)))
    }
}

impl super::Sync {
    /// Whether a connected device asks for the sources or plugins of this one.
    pub fn wants(&self, kind: &str) -> bool {
        self.core.shares(kind) && lock(&self.core.sessions).iter().any(|s| s.extras.load(Ordering::Acquire))
    }
    /// The kinds that are shared, and `kind:key` of single things that are not.
    pub fn shared(&self) -> (Vec<String>, Vec<String>) {
        let config = lock(&self.core.config);
        let settings = (!config.no_settings).then(|| SETTINGS.to_owned());
        (config.kinds.0.iter().cloned().chain(settings).collect(), config.left_out.iter().cloned().collect())
    }
    /// Every source and plugin of this device; `None` while nobody needs them.
    pub fn set_things(&self, own: Option<Vec<Thing>>) {
        let mut now = lock(&self.core.things);
        if *now != own {
            *now = own;
            self.core.things_changed.fetch_add(1, Ordering::AcqRel);
        }
    }
    /// Switching sources or plugins on also brings back what was removed here.
    pub fn share(&self, kind: &str, on: bool) -> Result<()> {
        if !KINDS.contains(&kind) {
            return Err("没有这种同步内容".into());
        }
        if kind == SETTINGS {
            self.core.configure(|c| c.no_settings = !on);
            return Ok(());
        }
        let (changed, ids, role) = self.core.configure(|c| {
            let changed = if on { c.kinds.0.insert(kind.into()) } else { c.kinds.0.remove(kind) };
            let ids: Vec<String> = c.devices.keys().cloned().chain(c.servers.keys().map(|id| format!("server:{id}"))).collect();
            (changed, ids, c.role)
        });
        if !changed {
            return Ok(());
        }
        if matches!(kind, SOURCE | PLUGIN) {
            if on {
                ids.iter().for_each(|id| drop(std::fs::remove_file(self.core.snapshot(id, kind))));
            }
            self.changed();
        } else if role == Role::Server {
            // Which lists are shared is agreed on when devices meet. The end of the service would keep them away.
            for session in lock(&self.core.sessions).clone() {
                session.save(&self.core);
                session.peer.close(super::wire::AWAY);
            }
        } else if role == Role::Client {
            self.start(None);
        }
        Ok(())
    }
    /// One source or plugin of a kind that is shared.
    pub fn pick(&self, kind: &str, key: &str, on: bool) {
        let one = format!("{kind}:{key}");
        self.core.configure(|c| if on { c.left_out.remove(&one) } else { c.left_out.insert(one) });
        self.changed();
    }
    fn changed(&self) {
        self.core.things_changed.fetch_add(1, Ordering::AcqRel);
        pulse::wake();
    }
    /// What arrived, once.
    pub fn new_things(&self) -> Vec<NewThing> {
        std::mem::take(&mut lock(&self.core.new_things))
    }
}

#[test]
fn what_is_taken_from_the_other_device() {
    let own = |hash: &str, version: &str, enabled| vec![Thing { kind: SOURCE.into(), key: "源".into(), hash: hash.into(), version: version.into(), enabled, ..Default::default() }];
    let offer = |hash: &str, version: &str| Offer { kind: SOURCE.into(), key: "源".into(), hash: hash.into(), version: version.into(), ..Default::default() };
    let base = |hash: &str| Base::from([("源".to_owned(), hash.to_owned())]);
    let none = Base::new();
    for (step, here, there, base, why) in [
        (Step::Take, vec![], offer("a", "1"), &none, "new"),
        (Step::Leave, vec![], offer("a", "1"), &base("a"), "removed here"),
        (Step::Leave, vec![], offer("b", "2"), &base("a"), "removed here, then changed there"),
        (Step::Same, own("a", "1", true), offer("a", "1"), &none, "both have it"),
        (Step::Take, own("a", "1", true), offer("b", "1"), &base("a"), "changed there"),
        (Step::Leave, own("b", "2", true), offer("a", "1"), &base("a"), "changed here"),
        (Step::Take, own("a", "1.2", true), offer("b", "1.10"), &none, "newer there"),
        (Step::Leave, own("a", "1.10", true), offer("b", "1.2"), &none, "newer here"),
        (Step::Leave, own("a", "1", true), offer("b", "1"), &none, "nobody knows which is newer"),
        (Step::Leave, own("a", "1", false), offer("b", "2"), &base("a"), "switched off here"),
    ] {
        assert_eq!(decide(&here, &there, base), step, "{why}");
    }
    // What it is called says nothing, and a source is not the plugin of the same name.
    let named = |mut all: Vec<Thing>| { all[0].name = "另一个名称".into(); all };
    assert_eq!(decide(&named(own("a", "2", true)), &offer("b", "1"), &none), Step::Leave);
    assert_eq!(decide(&own("a", "2", true), &Offer { kind: PLUGIN.into(), ..offer("b", "1") }, &none), Step::Take);
}
#[test]
fn sealed_sources_open_only_with_the_key_and_the_question() {
    let key = STANDARD.encode([7; 16]);
    let sealed = seal("源 key=1", &key, "a").unwrap();
    assert_eq!(unseal(&sealed, &key, "a").unwrap(), "源 key=1");
    assert!(unseal(&sealed, &key, "b").is_err() && unseal(&sealed, &STANDARD.encode([8; 16]), "a").is_err());
    assert!(unseal("", &key, "a").is_err() && unseal("AAAA", &key, "a").is_err() && seal("", "", "a").is_err());
}
