//! Custom sources: the user's LX Music `.js` scripts (API 2.0.0). Every script runs in an engine of its
//! own on its own thread, starts when it is first needed and ends after a while without work.
pub mod check;
mod codec;
pub(crate) mod engine;
#[cfg(test)]
mod tests;

use crate::Result;
use engine::{Engine, Response};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant, SystemTime},
};

/// The original waits as long for an answer.
fn patience() -> Duration {
    crate::limits::SCRIPT_ANSWER.seconds()
}
fn idle() -> Duration {
    crate::limits::SCRIPT_IDLE.seconds()
}
/// A script that failed is not started again before this.
const RETRY: Duration = Duration::from_secs(20);
/// Best first. Both names of 24-bit FLAC are one level.
const LEVELS: [&[&str]; 8] = [&["master"], &["atmos_plus"], &["atmos"], &["hires", "flac24bit"], &["flac"], &["320k"], &["192k"], &["128k"]];

static SCRIPTS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static QUALITY: Mutex<String> = Mutex::new(String::new());
static FIRST: Mutex<String> = Mutex::new(String::new());
static SESSIONS: Mutex<Option<HashMap<PathBuf, Session>>> = Mutex::new(None);
static STATES: Mutex<BTreeMap<PathBuf, State>> = Mutex::new(BTreeMap::new());

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What one platform of a script can do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Support {
    pub actions: Vec<String>,
    pub qualities: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    /// Not started yet.
    #[default]
    Unknown,
    Starting,
    Ready,
    Failed(String),
}
/// What is known about a script, also while it is not running.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub phase: Phase,
    pub platforms: BTreeMap<String, Support>,
    /// A new version its author announced: text and address.
    pub update: Option<(String, String)>,
    /// Its server does not answer such an old script any more: what it said.
    pub stale: Option<String>,
    pub running: bool,
    /// Bytes the script held when it was last looked at.
    pub memory: usize,
}
/// An address to play.
#[derive(Clone, Debug)]
pub struct Found {
    pub url: String,
    pub quality: String,
}

/// `auto`, `public` (no scripts) or the file name of the script to ask first.
pub fn set_preferred_script_stem(stem: &str) {
    *locked(&FIRST) = stem.to_owned();
}
pub fn set_preferred_quality(q: &str) {
    *locked(&QUALITY) = q.to_owned();
}
pub fn preferred_quality() -> String {
    let q = locked(&QUALITY).clone();
    if q.is_empty() { "320k".into() } else { q }
}
/// The enabled scripts. Others stop at once.
pub fn set_active_scripts(paths: Vec<PathBuf>) {
    if let Some(sessions) = locked(&SESSIONS).as_mut() {
        sessions.retain(|path, session| paths.contains(path) || { session.close(); false });
    }
    locked(&STATES).retain(|path, _| paths.contains(path));
    *locked(&SCRIPTS) = paths;
}
pub fn active_scripts() -> Vec<PathBuf> {
    locked(&SCRIPTS).clone()
}
pub fn has_active_scripts() -> bool {
    *locked(&FIRST) != "public" && !locked(&SCRIPTS).is_empty()
}
pub fn state(path: &Path) -> State {
    locked(&STATES).get(path).cloned().unwrap_or_default()
}
fn change(path: &Path, edit: impl FnOnce(&mut State)) {
    let mut states = locked(&STATES);
    let state = states.entry(path.to_owned()).or_default();
    let before = state.clone();
    edit(state);
    if *state != before {
        drop(states);
        crate::pulse::wake();
    }
}

/// Metadata parsed from standard LX Music JS source header comments (`@name`, `@version`, `@author`, `@description`).
#[derive(Debug, Clone)]
pub struct LxScriptMeta {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub homepage: String,
}

pub fn parse_script_meta(path: &Path, raw: &str) -> LxScriptMeta {
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("自定义落雪源")
        .to_string();
    let mut meta = LxScriptMeta {
        name: fallback_name,
        version: "1.0.0".into(),
        author: "Community".into(),
        description: "已导入的自定义落雪 JS 音源脚本（安全沙箱运行）".into(),
        homepage: String::new(),
    };
    for line in raw.lines().take(40) {
        let t = line.trim().trim_start_matches(['*', '/', ' ']);
        if let Some(v) = t.strip_prefix("@name").map(str::trim).filter(|s| !s.is_empty()) {
            meta.name = v.to_string();
        } else if let Some(v) = t.strip_prefix("@version").map(str::trim).filter(|s| !s.is_empty()) {
            meta.version = v.to_string();
        } else if let Some(v) = t.strip_prefix("@author").map(str::trim).filter(|s| !s.is_empty()) {
            meta.author = v.to_string();
        } else if let Some(v) = t.strip_prefix("@description").map(str::trim).filter(|s| !s.is_empty()) {
            meta.description = v.to_string();
        } else if let Some(v) = t.strip_prefix("@homepage").map(str::trim).filter(|s| !s.is_empty()) {
            meta.homepage = v.to_string();
        }
    }
    meta
}

enum Msg {
    Response(Response),
    Ask { ask: Value, reply: mpsc::Sender<std::result::Result<Value, String>> },
    Close,
}
struct Session {
    send: mpsc::Sender<Msg>,
    stamp: Stamp,
    closing: Arc<AtomicBool>,
}
type Stamp = Option<(u64, SystemTime)>;
fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}
impl Session {
    fn open(path: &Path) -> Result<Self> {
        let (send, receive) = mpsc::channel();
        let closing = Arc::new(AtomicBool::new(false));
        let session = Self { send: send.clone(), stamp: stamp(path), closing: closing.clone() };
        let path = path.to_owned();
        std::thread::Builder::new().name("lx-source".into()).stack_size(engine::STACK).spawn(move || {
            change(&path, |s| (s.running, s.phase) = (true, Phase::Starting));
            let mut worker = Worker { path, asks: HashMap::new(), waiting: Vec::new(), watching: Vec::new(), ready: false, next: 0 };
            let end = worker.serve(send, &receive, closing.clone());
            let closed = closing.load(Ordering::Relaxed);
            let error = end.err().map(|e| e.to_string());
            if !closed {
                change(&worker.path, |s| {
                    s.running = false;
                    if let Some(error) = &error {
                        s.phase = Phase::Failed(error.clone());
                    }
                });
            }
            let late = receive.try_iter().filter_map(|m| if let Msg::Ask { reply, .. } = m { Some(reply) } else { None });
            for reply in worker.asks.drain().map(|(_, ask)| ask.reply).chain(worker.watching.drain(..)).chain(late) {
                let _ = reply.send(Err(error.clone().unwrap_or_else(|| "音源已停止".into())));
            }
        })?;
        Ok(session)
    }
    fn close(&self) {
        self.closing.store(true, Ordering::Relaxed);
        let _ = self.send.send(Msg::Close);
    }
}
struct Ask {
    reply: mpsc::Sender<std::result::Result<Value, String>>,
    until: Instant,
}
struct Worker {
    path: PathBuf,
    asks: HashMap<u64, Ask>,
    /// Came before the script was ready.
    waiting: Vec<Value>,
    /// Only want to know when it is ready.
    watching: Vec<mpsc::Sender<std::result::Result<Value, String>>>,
    ready: bool,
    next: u64,
}
impl Worker {
    fn serve(&mut self, send: mpsc::Sender<Msg>, receive: &mpsc::Receiver<Msg>, closing: Arc<AtomicBool>) -> Result<()> {
        let raw = std::fs::read(&self.path)?;
        let raw = String::from_utf8_lossy(&raw);
        let code = raw.trim_start_matches('\u{feff}');
        let meta = parse_script_meta(&self.path, code);
        let about = json!({"name": meta.name, "description": meta.description, "version": meta.version, "author": meta.author, "homepage": meta.homepage, "rawScript": code});
        let mut engine = Engine::new(&about, closing, move || {
            let send = send.clone();
            Box::new(move |response| {
                let _ = send.send(Msg::Response(response));
            })
        })?;
        let started = Instant::now();
        let mut used = started;
        // The original reports an error only when the script has not said it is ready.
        let mut trouble = engine.run(code).err().map(|e| e.to_string());
        loop {
            while let Some(event) = engine.event() {
                match event["kind"].as_str() {
                    Some("inited") if !self.ready => {
                        let platforms = platforms(&event["data"])?;
                        let memory = engine.memory();
                        change(&self.path, |s| (s.phase, s.platforms, s.memory) = (Phase::Ready, platforms, memory));
                        self.ready = true;
                    }
                    Some("update") => {
                        let part = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
                        change(&self.path, |s| s.update = Some((part("log"), part("url"))));
                    }
                    Some("answer") => {
                        used = Instant::now();
                        if let Some(ask) = event["key"].as_u64().and_then(|key| self.asks.remove(&key)) {
                            let _ = ask.reply.send(match event["error"].as_str() {
                                Some(error) => Err(error.to_owned()),
                                None => Ok(event["value"].clone()),
                            });
                        }
                    }
                    Some("error") => trouble = trouble.or(event["message"].as_str().map(str::to_owned)),
                    _ => {}
                }
            }
            if !self.ready {
                if let Some(error) = trouble.take() {
                    return Err(error.into());
                }
                if started.elapsed() > patience() {
                    return Err(SILENT[0].into());
                }
            }
            if self.ready {
                self.watching.drain(..).for_each(|reply| { let _ = reply.send(Ok(Value::Null)); });
            }
            if self.ready && !self.waiting.is_empty() {
                for ask in std::mem::take(&mut self.waiting) {
                    engine.ask(&ask)?;
                }
                continue;
            }
            trouble = None;
            let now = Instant::now();
            self.asks.retain(|_, ask| ask.until > now || { let _ = ask.reply.send(Err(SILENT[1].into())); false });
            if self.ready && self.asks.is_empty() && used.elapsed() > idle() {
                return Ok(());
            }
            let ends = self.asks.values().map(|a| a.until).chain([if self.ready { used + idle() } else { started + patience() }]);
            let next = ends.chain(engine.next_timer()).min().unwrap_or(now) + Duration::from_millis(1);
            let result = match receive.recv_timeout(next.saturating_duration_since(now)) {
                Ok(Msg::Response(response)) => engine.respond(response),
                Ok(Msg::Ask { ask: Value::Null, reply }) => {
                    self.watching.push(reply);
                    Ok(())
                }
                Ok(Msg::Ask { mut ask, reply }) => {
                    used = Instant::now();
                    self.next += 1;
                    ask["key"] = self.next.into();
                    self.asks.insert(self.next, Ask { reply, until: used + patience() });
                    self.waiting.push(ask);
                    Ok(())
                }
                Ok(Msg::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let memory = engine.memory();
                    change(&self.path, |s| s.memory = memory);
                    engine.tick()
                }
            };
            if let Err(error) = result {
                trouble = Some(error.to_string());
            }
        }
    }
}
/// What a script says it can do, limited to what this player knows, as in the original.
fn platforms(info: &Value) -> Result<BTreeMap<String, Support>> {
    if !info.is_object() {
        return Err("Missing required parameter init info".into());
    }
    let sources = info["sources"].as_object().ok_or("音源没有声明支持的平台")?;
    let mut out = BTreeMap::new();
    for (name, qualities) in [("wy", "128k 320k flac hires atmos master"), ("tx", "128k 320k flac hires atmos atmos_plus master"),
        ("kg", "128k 320k flac hires atmos master"), ("kw", "128k 320k flac hires atmos atmos_plus master"), ("mg", "128k 320k flac hires"),
        ("qs", "128k 320k flac hires"), ("local", "")] {
        let Some(spec) = sources.get(name).filter(|s| s["type"] == "music") else { continue };
        let list = |key: &str| spec[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        let (said, actions) = (list("qualitys"), list("actions"));
        let known: &[&str] = if name == "local" { &["musicUrl", "lyric", "pic"] } else { &["musicUrl"] };
        out.insert(name.to_owned(), Support {
            actions: actions.into_iter().filter(|a| known.contains(&a.as_str())).collect(),
            qualities: said.into_iter().filter(|q| q == "flac24bit" || qualities.split(' ').any(|k| k == q)).collect(),
        });
    }
    Ok(out)
}

/// What is said when a script did not answer in time.
const SILENT: [&str; 3] = ["音源初始化超时", "音源请求超时", "音源没有回应"];
pub(crate) fn was_silent(error: &str) -> bool {
    SILENT.iter().any(|s| error.ends_with(s))
}

/// Asks a script and waits for its answer. Starts it when needed.
fn ask(path: &Path, source: &str, action: &str, info: Value) -> Result<Value> {
    send(path, json!({"source": source, "action": action, "info": info}))
}
fn send(path: &Path, ask: Value) -> Result<Value> {
    let (reply, answer) = mpsc::channel();
    let mut message = Msg::Ask { ask, reply };
    {
        let mut sessions = locked(&SESSIONS);
        let sessions = sessions.get_or_insert_with(HashMap::new);
        if sessions.get(path).is_some_and(|s| s.stamp != stamp(path)) {
            sessions.remove(path).unwrap().close();
        }
        if let Some(session) = sessions.get(path) {
            match session.send.send(message) {
                Ok(()) => message = Msg::Close,
                Err(back) => message = back.0,
            }
        }
        if !matches!(message, Msg::Close) {
            let session = Session::open(path)?;
            session.send.send(message).map_err(|_| "音源无法启动")?;
            sessions.insert(path.to_owned(), session);
        }
    }
    answer.recv_timeout(patience() * 2 + Duration::from_secs(5)).map_err(|_| SILENT[2])?.map_err(Into::into)
}
/// Starts a script and waits until its abilities are known. Blocks.
pub fn probe(path: &Path) -> Result<State> {
    send(path, Value::Null)?;
    Ok(state(path))
}

/// Fetches a script from the address the user gave. Blocks.
pub fn download(url: &str) -> Result<String> {
    const LIMIT: u64 = 9_000_000;
    let mut data = Vec::new();
    let response = crate::net::get_media(url.trim(), None, true)?;
    std::io::Read::read_to_end(&mut std::io::Read::take(response, LIMIT + 1), &mut data)?;
    if data.len() as u64 > LIMIT {
        return Err("脚本超过 9MB 大小限制".into());
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

/// The song in the older form that scripts receive. Fields of other platforms stay out: scripts
/// choose with `hash ?? songmid`.
fn old_form(source: &str, v: &Value) -> Value {
    let meta = &v["meta"];
    let mut id = meta["songId"].clone();
    if id.is_null() {
        id = meta["songmid"].as_str().or(v["id"].as_str().and_then(|s| Some(s.split_once('_')?.1))).unwrap_or_default().into();
    }
    let mut out = json!({
        "name": v["name"], "singer": v["singer"], "source": source, "songmid": id, "interval": v["interval"],
        "albumName": meta["albumName"].as_str().unwrap_or(""), "img": meta["picUrl"].as_str().unwrap_or(""), "typeUrl": {}
    });
    let mut put = |key: &str, from: &str| {
        if !meta[from].is_null() {
            out[key] = meta[from].clone();
        }
    };
    if source == "local" {
        put("filePath", "filePath");
        put("ext", "ext");
        out["albumId"] = "".into();
        out["types"] = json!([]);
        out["_types"] = json!({});
        return out;
    }
    put("albumId", "albumId");
    put("platformData", "platformData");
    match source {
        "kg" => put("hash", "hash"),
        "tx" => {
            put("strMediaMid", "strMediaMid");
            put("albumMid", "albumMid");
            put("songId", "id");
        }
        "mg" => ["copyrightId", "lrcUrl", "mrcUrl", "trcUrl"].iter().for_each(|k| put(k, k)),
        _ => {}
    }
    out["types"] = meta.get("qualitys").filter(|v| v.is_array()).cloned().unwrap_or_else(|| json!([]));
    out["_types"] = meta.get("_qualitys").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
    out
}
/// Qualities to try for a song, best first and none above `wanted`. Songs and scripts may use either
/// name of 24-bit FLAC.
fn qualities(wanted: &str, song: &Map<String, Value>, source: &[String]) -> Vec<String> {
    let first = LEVELS.iter().position(|l| l.contains(&wanted)).unwrap_or(LEVELS.len() - 1);
    let mut out = Vec::new();
    for level in &LEVELS[first..] {
        let in_song = level.iter().any(|q| song.contains_key(*q)) || song.is_empty();
        if in_song {
            let said = |q: &&&str| source.iter().any(|s| s == **q);
            // The name of the song's own data comes first.
            let best = level.iter().find(|q| said(q) && song.contains_key(**q)).or_else(|| level.iter().find(said));
            out.extend(best.map(|q| q.to_string()));
        }
    }
    if out.is_empty() {
        out.push("128k".into());
    }
    out
}
/// The scripts to ask, the chosen one first. None when only public songs are wanted.
pub(crate) fn in_order() -> Vec<PathBuf> {
    if !has_active_scripts() {
        return Vec::new();
    }
    let mut scripts = active_scripts();
    let first = locked(&FIRST).clone();
    scripts.sort_by_key(|p| p.file_stem().and_then(|s| s.to_str()) != Some(first.as_str()));
    scripts
}
/// Whether a script may have songs of a platform. Scripts that have not run yet count.
pub fn covers(source: &str) -> bool {
    has_active_scripts() && active_scripts().iter().any(|path| {
        let state = state(path);
        state.phase != Phase::Ready || state.platforms.get(source).is_some_and(|s| s.actions.iter().any(|a| a == "musicUrl"))
    })
}
/// How many qualities there are from `wanted` down.
pub(crate) fn levels(wanted: &str) -> usize {
    LEVELS.len() - LEVELS.iter().position(|l| l.contains(&wanted)).unwrap_or(LEVELS.len() - 1)
}
/// Whether a script is not known to lack a platform.
pub(crate) fn has_platform(path: &Path, source: &str) -> bool {
    let state = state(path);
    state.phase != Phase::Ready || state.platforms.contains_key(source)
}
/// Asks one script for one quality: the `level`th from `wanted` down, or without a level the best
/// it has. `None` when the song or the script does not have it. Blocks.
pub(crate) fn link(path: &Path, source: &str, song: &Value, wanted: &str, level: Option<usize>) -> Result<Option<Found>> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut known = state(path);
    if let Phase::Failed(error) = &known.phase {
        if failed_lately(path) {
            return Err(format!("音源「{name}」：{error}").into());
        }
    }
    if known.phase != Phase::Ready {
        known = probe(path).map_err(|e| {
            FAILED.lock().map(|mut f| f.insert(path.to_owned(), Instant::now())).ok();
            heard(path, &e.to_string());
            format!("音源「{name}」：{e}")
        })?;
    }
    let support = known.platforms.get(source).filter(|s| s.actions.iter().any(|a| a == "musicUrl"));
    let support = support.ok_or_else(|| format!("音源「{name}」不支持{}", crate::catalog::platform_label(source)))?;
    let info = old_form(source, song);
    let own = info["_types"].as_object().cloned().unwrap_or_default();
    let all = qualities(wanted, &own, &support.qualities);
    let quality = match level {
        None => all.into_iter().next(),
        Some(level) => {
            let names = LEVELS[LEVELS.len() - levels(wanted) + level];
            all.into_iter().find(|q| names.contains(&q.as_str()))
        }
    };
    let Some(quality) = quality else { return Ok(None) };
    let url = ask(path, source, "musicUrl", json!({"type": quality, "musicInfo": info})).map_err(|e| {
        heard(path, &e.to_string());
        format!("音源「{name}」：{e}")
    })?;
    let url = url.as_str().unwrap_or_default();
    if crate::net::address_with_http(url, true).is_err() {
        return Err(format!("音源「{name}」：没有返回有效的播放地址").into());
    }
    if state(path).stale.is_some() {
        change(path, |s| s.stale = None);
    }
    Ok(Some(Found { url: url.into(), quality }))
}
/// Whether an error means that the script itself is too old.
fn too_old(error: &str) -> bool {
    let e = error.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if any(&["播放器", "软件", "客户端", "app"]) {
        return false;
    }
    any(&["版本", "脚本", "音源"]) && (any(&["过低", "太低", "过旧", "太旧", "过期", "不再支持", "已停用"]) || e.contains("更新") && any(&["请", "需要", "尽快", "及时"]))
        || any(&["script is outdated", "update your script", "update the script", "script version"])
}
fn heard(path: &Path, error: &str) {
    if too_old(error) {
        change(path, |s| s.stale = Some(error.chars().take(200).collect()));
    }
}
/// Another version stands in its place now: nothing known about the old one holds.
pub fn renewed(path: &Path) {
    locked(&FAILED).remove(path);
    change(path, |s| (s.stale, s.update, s.phase) = (None, None, Phase::Unknown));
}
#[test]
fn old_scripts_are_known_by_what_their_server_says() {
    for yes in ["音源脚本协议版本过低，请更新脚本，访问 a.example 获取", "当前版本已过期", "请更新音源", "Script is outdated"] {
        assert!(too_old(yes), "{yes}");
    }
    for no in ["播放器版本过低，请更新", "no 320k", "请求过于频繁", "版权限制", "歌曲更新中", "音源请求超时"] {
        assert!(!too_old(no), "{no}");
    }
}
static FAILED: std::sync::LazyLock<Mutex<HashMap<PathBuf, Instant>>> = std::sync::LazyLock::new(Default::default);
fn failed_lately(path: &Path) -> bool {
    locked(&FAILED).get(path).is_some_and(|at| at.elapsed() < RETRY)
}
/// Lyrics or the picture address for a file on this computer, from a script that offers them. Blocks.
pub(crate) fn for_local(song: &Value, action: &str) -> Option<Value> {
    if !has_active_scripts() {
        return None;
    }
    in_order().iter().find_map(|path| {
        // Never started only for this: most scripts do not have it.
        state(path).platforms.get("local")?.actions.iter().find(|a| *a == action)?;
        ask(path, "local", action, json!({"type": null, "musicInfo": old_form("local", song)})).ok().filter(|v| !v.is_null())
    })
}
