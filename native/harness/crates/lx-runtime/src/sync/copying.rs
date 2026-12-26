//! Taking everything from one device to the other once: which way the user wants it, and the settings, which are only
//! copied this way. Afterwards each device keeps its own settings, while lists stay the same on both.
use super::data::Mode;
use super::extras::{ask, seal_answer, PLUGIN, SOURCE};
use super::session::Session;
use super::{lock, Core, Kept, Role};
use crate::{pulse, Result};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const SETTINGS: &str = "settings";
const ASK: &str = "copy_sync_settings";
const DONE: &str = "copy_sync_done";
/// How long the other device may need to say what it has.
const PATIENCE: Duration = Duration::from_secs(10);
const LARGEST: usize = 2 * 1024 * 1024;

/// Which way everything goes once, seen from this device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Toward {
    Take,
    Give,
    Both,
}
impl Toward {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "take" => Self::Take,
            "give" => Self::Give,
            "both" => Self::Both,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Self::Take => "take",
            Self::Give => "give",
            Self::Both => "both",
        }
    }
    /// The same seen from the other device.
    fn there(self) -> Self {
        match self {
            Self::Take => Self::Give,
            Self::Give => Self::Take,
            Self::Both => Self::Both,
        }
    }
    pub fn mode(self) -> Mode {
        match self {
            Self::Take => Mode::OverwriteLocalFull,
            Self::Give => Mode::OverwriteRemoteFull,
            Self::Both => Mode::MergeLocal,
        }
    }
    /// One side becomes like the other, whatever both had before.
    pub fn one_way(self) -> bool {
        self != Self::Both
    }
}
/// What is done with the sources and plugins of the other device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Look {
    /// What is new or newer.
    #[default]
    Usual,
    /// All that differ.
    Take,
    /// None. They count as seen, so they do not come later either.
    Leave,
}
#[derive(Default)]
pub(super) struct Copying {
    pub looks: [Look; 2],
    /// How many of them came.
    came: [usize; 2],
    settings: bool,
    since: Option<Instant>,
}

/// Settings that came from another device, or from a backup if `from` is empty.
pub struct NewSettings {
    pub from: String,
    pub text: String,
}
#[derive(Default)]
pub(super) struct Settings {
    /// A device waits for those of this one.
    wanted: bool,
    own: Option<String>,
    new: Vec<NewSettings>,
    /// What the user should know.
    notes: Vec<String>,
}

fn short(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().into()
}
/// How the system calls this device.
pub(super) fn system_name() -> Option<String> {
    let name = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).ok().filter(|n| !n.is_empty());
    name.or_else(inner_name).map(|n| short(&n)).filter(|n| !n.is_empty() && n != "localhost")
}
#[cfg(unix)]
fn text_of(read: impl FnOnce(*mut std::ffi::c_char, usize) -> bool) -> Option<String> {
    let mut text = [0u8; 256];
    // One byte stays, so that there is always an end.
    let ok = read(text.as_mut_ptr().cast(), text.len() - 1);
    let end = text.iter().position(|b| *b == 0)?;
    ok.then(|| String::from_utf8_lossy(&text[..end]).into_owned())
}
#[cfg(target_os = "android")]
fn inner_name() -> Option<String> {
    extern "C" {
        fn __system_property_get(name: *const std::ffi::c_char, value: *mut std::ffi::c_char) -> std::ffi::c_int;
    }
    // SAFETY: a value has at most 92 bytes with its end.
    let get = |name: &std::ffi::CStr| text_of(|to, _| unsafe { __system_property_get(name.as_ptr(), to) } > 0).filter(|t| !t.trim().is_empty());
    let model = get(c"ro.product.marketname").or_else(|| get(c"ro.product.model"))?;
    let brand = get(c"ro.product.brand").unwrap_or_default();
    Some(if model.to_lowercase().starts_with(&brand.to_lowercase()) { model } else { format!("{brand} {model}") })
}
#[cfg(target_os = "ios")]
fn inner_name() -> Option<String> {
    Some(match std::env::var("SIMULATOR_MODEL_IDENTIFIER").ok().or_else(machine) {
        Some(m) if m.starts_with("iPad") => "iPad",
        _ => "iPhone",
    }.into())
}
#[cfg(target_os = "ios")]
fn machine() -> Option<String> {
    extern "C" {
        fn sysctlbyname(name: *const std::ffi::c_char, old: *mut std::ffi::c_void, size: *mut usize, new: *mut std::ffi::c_void, new_size: usize) -> std::ffi::c_int;
    }
    // SAFETY: it writes no more than `size` bytes.
    text_of(|to, mut size| unsafe { sysctlbyname(c"hw.machine".as_ptr(), to.cast(), &mut size, std::ptr::null_mut(), 0) } == 0)
}
#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
fn inner_name() -> Option<String> {
    extern "C" {
        fn gethostname(name: *mut std::ffi::c_char, size: usize) -> std::ffi::c_int;
    }
    // SAFETY: it writes no more than `size` bytes.
    text_of(|to, size| unsafe { gethostname(to, size) } == 0).map(|n| n.trim_end_matches(".local").to_owned())
}
#[cfg(not(unix))]
fn inner_name() -> Option<String> {
    None
}

impl Core {
    pub(super) fn name(&self) -> String {
        let own = lock(&self.config).name.clone();
        if own.is_empty() { system_name().unwrap_or("LX Music".into()) } else { own }
    }
    /// What the user wants with this device the next time they meet. A client has only one, called "".
    fn wish(&self, id: &str) -> Option<Toward> {
        lock(&self.wishes).get(id).copied()
    }
    pub(super) fn granted(&self, id: &str) {
        lock(&self.wishes).remove(id);
    }
    fn note(&self, text: String) {
        lock(&self.settings).notes.push(text);
        pulse::wake();
    }
    /// The settings of this device as the plugin host writes them down.
    fn own_settings(&self) -> Option<String> {
        {
            let mut settings = lock(&self.settings);
            (settings.wanted, settings.own) = (true, None);
        }
        pulse::wake();
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(40));
            if let Some(text) = lock(&self.settings).own.clone() {
                return Some(text);
            }
        }
        None
    }
}

impl Session {
    /// What this device says about itself and the way, when they meet.
    pub(super) fn card(&self, core: &Core, way: Option<Toward>) -> Value {
        json!({ "way": way.map_or("", Toward::name), "name": core.name(), "kind": *lock(&core.kind) })
    }
    /// The way this device wants, before it knows what the other one wants.
    pub(super) fn wish(&self, core: &Core, server: bool) -> Option<Toward> {
        core.wish(if server { &self.id } else { "" })
    }
    /// The other side can copy, and this is its card. What the server wants goes first.
    pub(super) fn meet(&self, core: &Core, card: &Value, server: bool) -> Option<Toward> {
        let (own, theirs) = (self.wish(core, server), card["way"].as_str().and_then(Toward::parse).map(Toward::there));
        let way = if server { own.or(theirs) } else { theirs.or(own) };
        if card.is_object() {
            self.copies.store(true, Ordering::Release);
            let text = |key: &str| short(card[key].as_str().unwrap_or_default());
            let (name, kind) = (text("name"), text("kind"));
            core.configure(|c| {
                if let Some(d) = c.devices.get_mut(&self.id) {
                    d.kind = kind.clone();
                    if !name.is_empty() {
                        d.name = name.clone();
                    }
                } else if let Some(s) = self.id.strip_prefix("server:").and_then(|id| c.servers.get_mut(id)) {
                    s.kind = kind;
                    if !name.is_empty() {
                        s.name = name.clone();
                    }
                }
            });
            if !server && !name.is_empty() {
                lock(&core.status).server = name;
            }
        }
        *lock(&self.toward) = way;
        let look = match way {
            Some(Toward::Take) => Look::Take,
            Some(Toward::Give) => Look::Leave,
            _ => Look::Usual,
        };
        *lock(&self.copying) = Copying { looks: [look; 2], settings: way == Some(Toward::Take) && card.is_object(), ..Default::default() };
        way
    }
    /// How sources (0) or plugins (1) of the other side are looked at now.
    pub(super) fn how(&self, kind: usize) -> Look {
        lock(&self.copying).looks[kind]
    }
    pub(super) fn looked(&self, kind: usize, came: usize) {
        let mut copying = lock(&self.copying);
        if std::mem::take(&mut copying.looks[kind]) == Look::Take {
            copying.came[kind] = came;
        }
    }
    /// Sources and plugins come first: the settings may name a theme among them.
    pub(super) fn follow_copying(&self, core: &Core) {
        let (came, settings) = {
            let mut copying = lock(&self.copying);
            let since = *copying.since.get_or_insert_with(Instant::now);
            if copying.looks != [Look::Usual; 2] {
                if since.elapsed() < PATIENCE {
                    return;
                }
                // Not shared over there.
                copying.looks = Default::default();
            }
            if !std::mem::take(&mut copying.settings) {
                return;
            }
            (copying.came, core.shares(SETTINGS))
        };
        let got = if settings { ask(self, ASK, SETTINGS, "") } else { Ok(None) };
        let here = match got {
            Ok(Some(text)) if text.len() <= LARGEST => {
                lock(&core.settings).new.push(NewSettings { from: self.name(core), text });
                pulse::wake();
                true
            }
            Ok(Some(_)) => false,
            Ok(None) => {
                if settings {
                    core.note(format!("「{}」没有打开「设置」的同步，只同步了其他内容", self.name(core)));
                }
                false
            }
            Err(e) => {
                if !self.peer.is_closed() {
                    core.note(format!("没有取得「{}」的设置：{e}", self.name(core)));
                }
                return;
            }
        };
        let _ = self.peer.call(DONE, json!([{ SETTINGS: here, SOURCE: came[0], PLUGIN: came[1] }]));
    }
    /// The newest name, which may have changed since they were paired.
    fn name(&self, core: &Core) -> String {
        let config = lock(&core.config);
        let new = config.devices.get(&self.id).map(|d| &d.name).or_else(|| config.servers.get(self.id.strip_prefix("server:")?).map(|s| &s.name));
        new.unwrap_or(&self.name).clone()
    }
    /// Calls about copying. The outer `None` is for others, the inner one for an answer that comes later.
    pub(super) fn answer_copying(self: &Arc<Self>, core: &Arc<Core>, call: &str, name: &str, args: &[Value]) -> Option<super::wire::Answer> {
        match name {
            DONE => {
                let of = |key: &str| args.first().and_then(|a| a[key].as_u64()).unwrap_or(0);
                let mut news = vec![];
                if args.first().is_some_and(|a| a[SETTINGS] == true) {
                    news.push("设置".to_owned());
                }
                for (key, what) in [(SOURCE, "个音源"), (PLUGIN, "个插件")] {
                    if of(key) > 0 {
                        news.push(format!("{} {what}", of(key)));
                    }
                }
                if !news.is_empty() {
                    core.note(format!("「{}」已换成这台设备的{}", self.name(core), news.join("、")));
                }
                Some(Some(Ok(Value::Null)))
            }
            ASK if !core.shares(SETTINGS) => Some(Some(Ok(Value::Null))),
            ASK => {
                let id = args.first().and_then(Value::as_str).unwrap_or_default().to_owned();
                let (session, core, call) = (self.clone(), core.clone(), call.to_owned());
                std::thread::spawn(move || {
                    let sealed = core.own_settings().map_or(Ok(Value::Null), |text| seal_answer(&session, &text, ASK, &id, SETTINGS, ""));
                    session.peer.answer(&call, sealed.map_err(|e| e.to_string()));
                });
                Some(None)
            }
            _ => None,
        }
    }
}

impl super::Sync {
    /// Remembers which way everything goes when they meet. `None` leaves the question open.
    pub(super) fn aim(&self, id: &str, way: Option<&str>) -> Result<()> {
        let way = way.map(|w| Toward::parse(w).ok_or("同步方向只能是 take、give 或 both")).transpose()?;
        let mut wishes = lock(&self.core.wishes);
        match way {
            Some(way) => wishes.insert(id.into(), way),
            None => wishes.remove(id),
        };
        Ok(())
    }
    /// Makes this device like a connected one, or the other way round. They meet again for that.
    pub fn copy(&self, id: &str, way: &str) -> Result<()> {
        let session = lock(&self.core.sessions).iter().find(|s| s.id == id && s.ready.load(Ordering::Acquire) && !s.peer.is_closed()).cloned();
        let session = session.ok_or("这台设备现在没有连接")?;
        if !session.copies.load(Ordering::Acquire) {
            return Err("这台设备上的播放器只能同步歌单".into());
        }
        let (role, host) = {
            let c = lock(&self.core.config);
            (c.role, c.host.clone())
        };
        if role == Role::Client {
            return self.connect(&host, "", Some(way));
        }
        self.aim(id, Some(way))?;
        session.save(&self.core);
        session.peer.close(super::wire::AWAY);
        Ok(())
    }
    /// How other devices call this one. An empty name is that of the system.
    pub fn set_name(&self, name: &str) {
        let name = short(name);
        self.core.configure(|c| c.name = if system_name().is_some_and(|n| n == name) { String::new() } else { name });
    }
    pub fn name(&self) -> String {
        self.core.name()
    }
    /// computer, phone, tablet, car, or mobile where nobody knows which of phone and car.
    pub fn set_kind(&self, kind: &'static str) {
        let kind = if cfg!(target_os = "ios") && system_name().is_some_and(|n| n == "iPad") { "tablet" } else { kind };
        *lock(&self.core.kind) = kind;
    }
    /// A connected device waits for the settings of this one.
    pub fn settings_wanted(&self) -> bool {
        lock(&self.core.settings).wanted
    }
    /// There is something to do about settings: a device waits, some came, or the user should know something.
    pub fn settings_waiting(&self) -> bool {
        let s = lock(&self.core.settings);
        s.wanted || !s.new.is_empty() || !s.notes.is_empty()
    }
    pub fn set_settings(&self, text: String) {
        let mut settings = lock(&self.core.settings);
        (settings.wanted, settings.own) = (false, Some(text));
    }
    /// Settings to put in place here, once, after the sources and plugins that came with them.
    pub fn new_settings(&self) -> Option<NewSettings> {
        let mut settings = lock(&self.core.settings);
        if settings.new.is_empty() || !lock(&self.core.new_things).is_empty() {
            return None;
        }
        Some(settings.new.remove(0))
    }
    pub fn notes(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.core.settings).notes)
    }
    /// A copy of the settings of this device, to go back to.
    pub fn keep_settings(&self, reason: &str, text: &str) -> Result<()> {
        self.core.record(&json!({ SETTINGS: text }), Kept { reason: reason.into(), settings: true, ..Default::default() })
    }
    pub(super) fn restore_settings(&self, saved: &Value) -> Result<()> {
        let text = saved[SETTINGS].as_str().ok_or("这个备份已损坏")?.to_owned();
        lock(&self.core.settings).new.push(NewSettings { from: String::new(), text });
        pulse::wake();
        Ok(())
    }
}
