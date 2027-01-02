//! The bus. Whatever can be replaced has a name here, and so has whatever plugins add. The user's
//! plugins answer first, in the order of their ids; what none of them takes goes the usual way.
//! A plugin that fails never takes a function away: the next one, or the player itself, does it.
use crate::Result;
use serde_json::{json, Map, Value};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex, RwLock,
    },
    time::Duration,
};

mod forms;
pub mod ui;
pub mod usual;
pub use forms::{list_id, lists_out, place_in, song_in, song_out, tracks_in, tracks_out};
pub(crate) use forms::{comments_in, lists_in, list_text, page_in, shared_in, tags_in, words_in};

/// How long a plugin may take for something the user waits for.
pub const PATIENCE: Duration = Duration::from_secs(45);
/// Calls to one plugin that are not answered yet. More means that plugins call each other in a circle.
const OPEN: usize = 48;

pub enum Said {
    Answer(std::result::Result<Value, String>),
    /// Not for this one after all.
    Pass,
}
/// One question to a plugin.
pub struct Call {
    pub offer: u64,
    pub args: Value,
    pub origin: Origin,
    reply: mpsc::Sender<Said>,
}
impl Call {
    pub fn answer(&self, said: Said) {
        let _ = self.reply.send(said);
    }
}
/// Where a question comes from, so that the usual way does not lead back to the same plugin.
#[derive(Clone, Default)]
pub struct Origin {
    passed: Vec<u64>,
    went: Arc<Went>,
}
/// What became of a question so far.
#[derive(Default)]
struct Went {
    /// How the usual way failed, when the plugin tried it.
    failed: Mutex<Option<String>>,
    /// The plugin went the usual way.
    usual: AtomicBool,
    /// Nobody waits for the answer any more.
    late: AtomicBool,
}
type Send = Arc<dyn Fn(Call) -> bool + std::marker::Send + Sync>;
#[derive(Clone)]
struct Offer {
    id: u64,
    plugin: String,
    name: String,
    /// Only for questions with these values.
    when: Map<String, Value>,
    about: String,
    send: Send,
    open: Arc<AtomicU64>,
}
/// A music platform of a plugin.
#[derive(Clone, Debug, PartialEq)]
pub struct Platform {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub plugin: String,
    /// Number and name.
    pub charts: Vec<(u64, String)>,
    pub sorts: &'static [(&'static str, &'static str)],
    /// Servers whose addresses belong to it.
    pub links: Vec<String>,
}
/// A way to choose the next song.
#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    /// `plugin/id`
    pub id: String,
    pub name: String,
}
#[derive(Default)]
struct Bus {
    offers: Vec<Offer>,
    platforms: Vec<Platform>,
    modes: Vec<Mode>,
}
static BUS: RwLock<Bus> = RwLock::new(Bus { offers: Vec::new(), platforms: Vec::new(), modes: Vec::new() });
static VERSION: AtomicU64 = AtomicU64::new(0);
/// Plugins that run their first lines.
pub(crate) static STARTING: AtomicU64 = AtomicU64::new(0);
static NEXT: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static ORIGIN: RefCell<Origin> = RefCell::default();
}

fn read() -> std::sync::RwLockReadGuard<'static, Bus> {
    BUS.read().unwrap_or_else(|e| e.into_inner())
}
fn change<T>(change: impl FnOnce(&mut Bus) -> T) -> T {
    let out = change(&mut BUS.write().unwrap_or_else(|e| e.into_inner()));
    VERSION.fetch_add(1, Ordering::Relaxed);
    crate::pulse::wake();
    out
}
/// Grows with every change.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}
/// Names stay for as long as the player runs: there are few, and they are shown everywhere.
pub fn fixed(text: &str) -> &'static str {
    static ALL: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = all.iter().find(|t| **t == text) {
        return known;
    }
    let new: &'static str = Box::leak(text.to_owned().into_boxed_str());
    all.push(new);
    new
}

/// A plugin answers questions of this name from now on.
pub fn offer(plugin: &str, name: &str, when: Map<String, Value>, about: &str, send: Send) -> std::result::Result<u64, String> {
    let fine = !name.is_empty() && name.chars().count() <= 120 && !name.chars().any(|c| c.is_control() || c.is_whitespace());
    if !fine {
        return Err("接口名要写 1 到 120 个字，不能有空格".into());
    }
    if let Some(command) = name.strip_prefix("command:") {
        if !crate::scripts::may_take(command) {
            return Err(format!("「{command}」只归用户自己，不能接管"));
        }
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let offer = Offer { id, plugin: plugin.into(), name: name.into(), when, about: about.into(), send, open: Arc::default() };
    change(|bus| {
        if bus.offers.iter().filter(|o| o.plugin == plugin).count() >= 300 {
            return Err("接口太多了".to_owned());
        }
        bus.offers.retain(|o| (&o.plugin, &o.name, &o.when) != (&offer.plugin, &offer.name, &offer.when));
        bus.offers.push(offer);
        bus.offers.sort_by(|a, b| a.plugin.cmp(&b.plugin));
        Ok(id)
    })
}
/// The plugin stopped.
pub fn withdraw(plugin: &str) {
    if ui::withdraw(plugin) {
        change(|_| ());
    }
    let here = |bus: &Bus| bus.offers.iter().any(|o| o.plugin == plugin) || bus.platforms.iter().any(|p| p.plugin == plugin) || bus.modes.iter().any(|m| mode_of(&m.id) == plugin);
    if !here(&read()) {
        return;
    }
    change(|bus| {
        bus.offers.retain(|o| o.plugin != plugin);
        bus.platforms.retain(|p| p.plugin != plugin);
        bus.modes.retain(|m| mode_of(&m.id) != plugin);
    });
}
fn mode_of(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |x| x.0)
}

pub const BUILT_IN: [&str; 8] = ["wy", "tx", "kg", "kw", "mg", "qs", "bili", "git"];
pub fn add_platform(platform: Platform) -> std::result::Result<(), String> {
    let id = platform.id;
    if !(2..=20).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return Err("平台代号要用 2 到 20 个小写字母、数字或短横线".into());
    }
    if BUILT_IN.contains(&id) || ["all", "local", "http", "https", "native", "user"].contains(&id) {
        return Err(format!("平台代号「{id}」已经有了。要改内置的平台，用 lx.provide 接管它的接口"));
    }
    change(|bus| {
        if bus.platforms.iter().any(|p| p.id == id && p.plugin != platform.plugin) {
            return Err(format!("另一个插件已经加了平台「{id}」"));
        }
        bus.platforms.retain(|p| p.id != id);
        bus.platforms.push(platform);
        bus.platforms.sort_by(|a, b| a.id.cmp(b.id));
        Ok(())
    })
}
pub fn platforms() -> Vec<Platform> {
    read().platforms.clone()
}
pub fn platform(id: &str) -> Option<Platform> {
    read().platforms.iter().find(|p| p.id == id).cloned()
}
pub fn add_mode(mode: Mode) {
    change(|bus| {
        bus.modes.retain(|m| m.id != mode.id);
        bus.modes.push(mode);
        bus.modes.sort_by(|a, b| a.id.cmp(&b.id));
    });
}
pub fn modes() -> Vec<Mode> {
    read().modes.clone()
}

/// What is offered, for people: name, plugin, condition, description.
pub fn offers() -> Vec<(String, String, String, String)> {
    let when = |o: &Offer| o.when.iter().map(|(k, v)| format!("{k}={}", v.as_str().map_or_else(|| v.to_string(), str::to_owned))).collect::<Vec<_>>().join(" ");
    read().offers.iter().map(|o| (o.name.clone(), o.plugin.clone(), when(o), o.about.clone())).collect()
}

impl Offer {
    fn fits(&self, name: &str, args: &Value, passed: &[u64]) -> bool {
        self.name == name && !passed.contains(&self.id) && self.when.iter().all(|(k, v)| args[k] == *v)
    }
}
/// Whether a plugin would be asked.
pub fn takes(name: &str, args: &Value) -> bool {
    let bus = read();
    !bus.offers.is_empty() && ORIGIN.with_borrow(|from| bus.offers.iter().any(|o| o.fits(name, args, &from.passed)))
}
/// Runs something as the usual way of a question.
pub fn within<T>(origin: Origin, run: impl FnOnce() -> T) -> T {
    let before = ORIGIN.replace(origin);
    let out = run();
    ORIGIN.set(before);
    out
}
/// What the plugins say. `None` when none of them takes it. Blocks.
pub fn ask(name: &str, args: &Value, patience: Duration) -> Option<std::result::Result<Value, String>> {
    ask_from(name, args, patience, |_| {})
}
// A page name alone isn't proof of ownership. Another script can also answer it.
fn ask_from(name: &str, args: &Value, patience: Duration, answered: impl FnOnce(&str)) -> Option<std::result::Result<Value, String>> {
    let from = ORIGIN.with_borrow(Clone::clone);
    // Only for reading: a plugin may add another one while it is asked.
    let offers: Vec<Offer> = read().offers.iter().filter(|o| o.fits(name, args, &from.passed)).cloned().collect();
    let mut failed = None;
    let mut passed = from.passed.clone();
    for offer in offers {
        passed.push(offer.id);
        let origin = Origin { passed: passed.clone(), went: Arc::default() };
        if offer.open.fetch_add(1, Ordering::Relaxed) >= OPEN as u64 {
            offer.open.fetch_sub(1, Ordering::Relaxed);
            failed = Some("接口互相调用，转不出来了".to_owned());
            continue;
        }
        let (reply, answer) = mpsc::channel();
        let sent = (offer.send)(Call { offer: offer.id, args: args.clone(), origin: origin.clone(), reply });
        let said = if sent { answer.recv_timeout(patience) } else { Err(mpsc::RecvTimeoutError::Disconnected) };
        offer.open.fetch_sub(1, Ordering::Relaxed);
        let error = match said {
            Ok(Said::Answer(Ok(v))) => {
                answered(&offer.plugin);
                return Some(Ok(v));
            }
            Ok(Said::Pass) => continue,
            Ok(Said::Answer(Err(e))) => e,
            // It is done, only the plugin has not finished what it does afterwards.
            Err(mpsc::RecvTimeoutError::Timeout) if name.starts_with("command:") && origin.went.usual.load(Ordering::Relaxed) => return Some(Ok(Value::Null)),
            Err(mpsc::RecvTimeoutError::Timeout) => format!("插件 {} 秒没有回答", patience.as_secs()),
            Err(_) => "插件已停止".to_owned(),
        };
        origin.went.late.store(true, Ordering::Relaxed);
        // The usual way failed already. Going it again would fail once more.
        let usual = origin.went.failed.lock().unwrap_or_else(|e| e.into_inner()).take();
        if usual.is_some_and(|u| u == error) {
            return Some(Err(format!("{SETTLED}{error}")));
        }
        crate::scripts::complain(&offer.plugin, &format!("接口「{name}」出错，改用下一个：{error}"));
        failed = Some(error);
    }
    failed.map(Err)
}
const SETTLED: &str = "\u{1}";
fn settled(error: String) -> std::result::Result<String, String> {
    match error.strip_prefix(SETTLED) {
        Some(plain) => Ok(plain.to_owned()),
        None => Err(error),
    }
}
/// The answer of a plugin, or the usual one.
pub fn or<T>(name: &str, args: impl FnOnce() -> Value, read: impl FnOnce(Value) -> Result<T>, usual: impl FnOnce() -> Result<T>) -> Result<T> {
    if self::read().offers.is_empty() {
        return usual();
    }
    let args = args();
    let error = match ask(name, &args, PATIENCE) {
        None => return usual(),
        Some(Ok(v)) => match read(v) {
            Ok(out) => return Ok(out),
            // A complete-list provider answered, but committing its data
            // would lose tracks. Do not hide that behind a fallback request.
            Err(e) if e.is::<crate::catalog::IncompletePlaylist>() => return Err(e),
            Err(e) => {
                let e = e.to_string();
                for (.., plugin, _, _) in offers().into_iter().filter(|o| o.0 == name) {
                    crate::scripts::complain(&plugin, &format!("接口「{name}」的回答用不了：{e}"));
                }
                e
            }
        },
        Some(Err(e)) => match settled(e) {
            Ok(plain) => return Err(plain.into()),
            Err(e) => e,
        },
    };
    // Nobody else knows the platform of a plugin, so what the plugin says counts.
    let own = args["source"].as_str().is_some_and(|s| platform(s).is_some());
    if own { Err(error.into()) } else { usual() }
}
/// Where a plugin stands that asks for something it can do itself: past its own way.
pub fn beside(plugin: &str, name: &str) -> Origin {
    Origin { passed: read().offers.iter().filter(|o| o.plugin == plugin && o.name == name).map(|o| o.id).collect(), went: Arc::default() }
}
/// A command as the user gave it. `false` when no plugin takes it. What the plugins do goes on by itself.
pub fn command(cmd: &Value, origin: Origin) -> bool {
    let name = format!("command:{}", cmd["cmd"].as_str().unwrap_or_default());
    if crate::scripts::is_secret(cmd) || !within(origin.clone(), || takes(&name, cmd)) {
        return false;
    }
    let cmd = cmd.clone();
    std::thread::spawn(move || {
        let said = within(origin, || ask(&name, &cmd, Duration::from_secs(8)));
        let past = || Origin { passed: read().offers.iter().filter(|o| o.name == name).map(|o| o.id).collect(), went: Arc::default() };
        let text = match said {
            Some(Ok(v)) => v.as_str().unwrap_or_default().to_owned(),
            Some(Err(e)) if e.starts_with(SETTLED) => e[SETTLED.len()..].to_owned(),
            _ => crate::scripts::command(cmd, past()).err().unwrap_or_default(),
        };
        if !text.trim().is_empty() {
            crate::scripts::tell_user(&text);
        }
    });
    true
}
/// Something for the log of a plugin.
pub fn complain(plugin: &str, text: &str) {
    crate::scripts::complain(plugin, text);
}
pub fn any_command() -> bool {
    read().offers.iter().any(|o| o.name.starts_with("command:"))
}
/// Any function by its name: of a plugin, or the usual one. Blocks.
pub fn call(name: &str, args: Value) -> std::result::Result<Value, String> {
    if let Some(answer) = usual::run(name, &args) {
        return answer.map_err(|e| e.to_string());
    }
    // Plugins start side by side: the one that has it may not be there yet.
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while STARTING.load(Ordering::Relaxed) > 0 && !takes(name, &args) && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    match ask(name, &args, PATIENCE) {
        Some(answer) => answer.map_err(|e| settled(e).unwrap_or_else(|e| e)),
        None => Err(format!("没有「{name}」这个接口")),
    }
}
/// The usual way of a question that a plugin was asked.
pub fn usual_of(origin: &Origin, name: &str, args: Value) -> std::result::Result<Value, String> {
    if origin.went.late.load(Ordering::Relaxed) {
        return Err("太晚了，播放器已经用了别的办法".into());
    }
    origin.went.usual.store(true, Ordering::Relaxed);
    let answer = match name.strip_prefix("command:") {
        // Whatever the plugin changed, it stays the same kind of command.
        Some(command) => {
            let mut cmd = args.as_object().cloned().unwrap_or_default();
            cmd.insert("cmd".into(), command.into());
            crate::scripts::command(cmd.into(), origin.clone()).map(|text| text.map_or(Value::Null, Value::String))
        }
        None => within(origin.clone(), || call(name, args)),
    };
    if let Err(e) = &answer {
        *origin.went.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.clone());
    }
    answer
}
fn about_song(song: &crate::library::Song) -> Value {
    let song = song_out(song);
    json!({ "source": song["source"], "song": song })
}
/// The lyrics of a song as a plugin has them.
pub fn lyrics(song: &crate::library::Song) -> Option<Result<[String; 4]>> {
    if read().offers.is_empty() {
        return None;
    }
    let answer = ask("lyrics", &about_song(song), PATIENCE)?;
    Some(answer.map_err(|e| settled(e).unwrap_or_else(|e| e).into()).and_then(|v| tracks_in(&v)))
}
pub(crate) fn song_lyrics(info: &Value) -> Result<[String; 4]> {
    lyrics(&crate::library::Song::from_info(info.clone())?).unwrap_or_else(|| Err("没有找到歌词".into()))
}
/// The same for the address of the cover.
pub(crate) fn cover(info: &Value) -> Option<String> {
    if read().offers.is_empty() {
        return None;
    }
    let song = crate::library::Song::from_info(info.clone()).ok()?;
    ask("cover", &about_song(&song), PATIENCE)?.ok()?.as_str().filter(|u| u.starts_with("http")).map(str::to_owned)
}
/// The same for where it plays from.
pub(crate) fn place(song: &crate::library::Song, quality: &str, playing: bool) -> Option<Result<crate::transfer::Place>> {
    if read().offers.is_empty() {
        return None;
    }
    let mut args = about_song(song);
    (args["quality"], args["playing"]) = (quality.into(), playing.into());
    let answer = ask("url", &args, PATIENCE)?;
    Some(answer.map_err(|e| settled(e).unwrap_or_else(|e| e).into()).and_then(|v| place_in(&v)))
}
/// For the platforms of plugins: whether they do this.
pub fn does(name: &str, source: &str) -> bool {
    takes(name, &json!({ "source": source }))
}
/// Texts that stand for numbers given to playlists, kept for the next start.
static IDS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

#[cfg(test)]
mod tests;
