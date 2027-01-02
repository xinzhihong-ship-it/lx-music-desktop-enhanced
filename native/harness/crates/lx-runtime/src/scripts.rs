//! Plugins the user writes in JavaScript. Each runs in an engine of its own on its own thread, hears
//! what the player does and asks it to do things. What it may ask is up to whoever reads `wishes`.
use crate::{
    bus::{self, Call, Origin, Said},
    lx_source::engine::{Engine, Response, STACK},
    pulse, Result,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant, SystemTime},
};

const CODE: u64 = 2_000_000;
const KEPT: usize = 256 * 1024;
const LINES: usize = 30;

#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    /// Servers it may talk to, with those below them.
    pub domains: Vec<String>,
    /// Commands it may give besides the usual ones.
    pub commands: Vec<String>,
    /// Programs of this computer it wants to run.
    pub programs: Vec<String>,
    /// What the user agreed to, see `program::seal`.
    pub seal: String,
    /// The folder of the plugins.
    pub home: PathBuf,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Starting,
    Running,
    /// Ended by itself. It starts again when its file changes.
    Failed(String),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub phase: Phase,
    /// What it printed last.
    pub log: Vec<String>,
    /// Things it offers to do.
    pub actions: Vec<String>,
}
/// Something a script asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Notice { name: String, text: String },
    /// For the other plugins.
    Say { name: String, data: Value },
}
/// Commands that belong to the user alone: they say what plugins may do. `ui` is how plugins hear of their buttons.
const ALONE: [&str; 13] = [
    "save-user-plugin", "create-user-plugin", "remove-user-plugin", "toggle-plugin", "activate-plugin", "reload-user-plugins", "fork-plugin-for-edit", "reset-plugin-override",
    "reveal-plugin", "allow-program", "script", "ui", "apply-preset",
];
/// A plugin may do these in its own way when the user gives them, but not give them: they read and write files,
/// start programs or let others in.
const CLOSED: [&str; 15] = [
    "export-source", "market", "account", "sync", "cloud", "folia", "mpv", "vst3", "sources", "import-lx-source-script", "import-lx-source-online", "export-backup", "import-backup", "moving",
    "import-local-paths",
];
pub fn may_take(command: &str) -> bool {
    !ALONE.contains(&command)
}
/// With a password, a login or a code to connect in it. These never reach a plugin, whatever it takes over.
pub fn is_secret(cmd: &Value) -> bool {
    let op = cmd["action"]["op"].as_str().unwrap_or_default();
    match cmd["cmd"].as_str().unwrap_or_default() {
        "account" => op == "cookie",
        "sync" => op == "connect",
        "cloud" => op == "configure",
        _ => false,
    }
}
/// Playing, lists and lyrics. Nothing here reads or writes files the user did not name.
const USUAL: [&str; 42] = [
    "toggle-play", "play-all", "next-track", "prev-track", "seek", "seek-ms", "set-volume", "set-muted", "set-playback-mode", "set-speed", "set-sleep-timer",
    "play-track", "search-online", "open-playlist", "open-chart", "open-songlist", "load-related", "load-album", "toggle-like", "add-to-play-queue", "add-track-to-playlist",
    "create-playlist", "toggle-lyric-translation", "toggle-lyric-roman", "toggle-desktop-lyrics", "adjust-lyric-offset", "set-eq-preset", "lists", "sound",
    "queue", "plaza", "comments", "lyric-finder", "song-key", "desktop-lyric", "search", "video", "filter-current-playlist", "set-preferred-quality", "open-link", "recognize", "sing",
];
/// Whether a script may give this command. `more`: what its manifest names.
pub fn may_run(cmd: &Value, more: &[String]) -> std::result::Result<(), String> {
    let name = cmd["cmd"].as_str().unwrap_or_default();
    let op = cmd["action"]["op"].as_str().unwrap_or_default();
    let gone = name == "sound" && op.starts_with("remove") || name == "queue" && op == "clear";
    let closed = ALONE.contains(&name) || CLOSED.contains(&name) || name == "heard" || name == "record" && !["start", "stop", "toggle"].contains(&op);
    let usual = USUAL.contains(&name) && !gone && (name != "lists" || ["add", "play", "queue"].contains(&op));
    if usual || !closed && more.iter().any(|m| m == name) {
        return Ok(());
    }
    let what = format!("插件不能执行「{name}{}{op}」", if op.is_empty() { "" } else { " " });
    Err(if closed || name.is_empty() { what } else { format!("{what}，要用就把「{name}」写进插件清单的 permissions：{{ \"kind\": \"commands\", \"scope\": [\"{name}\"] }}") })
}
/// The servers every script may ask.
static REACH: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());
/// Whether a video of this plugin may come from there: encrypted, and from a server its manifest names.
pub fn may_show(plugin: &str, url: &str) -> std::result::Result<(), String> {
    if !url.starts_with("https://") {
        return Err("视频地址要以 https:// 开头".into());
    }
    let reach = REACH.lock().unwrap_or_else(|e| e.into_inner());
    let own = reach.iter().find(|r| r.0 == plugin).map(|r| r.1.as_slice()).unwrap_or_default();
    match crate::lx_source::engine::servers(own) {
        Some(own) => crate::lx_source::engine::among(&own, url).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}
/// A command on its way to the player.
pub struct Order {
    pub cmd: Value,
    pub origin: Origin,
    reply: mpsc::Sender<std::result::Result<Option<String>, String>>,
}
impl Order {
    pub fn answer(&self, result: std::result::Result<Option<String>, String>) {
        let _ = self.reply.send(result);
    }
}
/// Tests that give orders take turns: there is one player for all of them.
#[cfg(test)]
pub(crate) static TURN: Mutex<()> = Mutex::new(());
static ORDERS: Mutex<Vec<Order>> = Mutex::new(Vec::new());
pub fn orders() -> Vec<Order> {
    std::mem::take(&mut *ORDERS.lock().unwrap_or_else(|e| e.into_inner()))
}
/// Lets the player do a command and waits until it is done.
pub fn command(cmd: Value, origin: Origin) -> std::result::Result<Option<String>, String> {
    let (reply, answer) = mpsc::channel();
    ORDERS.lock().unwrap_or_else(|e| e.into_inner()).push(Order { cmd, origin, reply });
    pulse::wake();
    answer.recv_timeout(Duration::from_secs(60)).map_err(|_| "播放器没有回答".to_owned())?
}
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// A line for the user.
pub(crate) fn tell_user(text: &str) {
    SAID.lock().unwrap_or_else(|e| e.into_inner()).push(text.chars().take(200).collect());
    pulse::wake();
}
pub fn said() -> Vec<String> {
    std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()))
}
static COMPLAINTS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// Something for the log of a plugin that somebody else noticed.
pub(crate) fn complain(plugin: &str, text: &str) {
    COMPLAINTS.lock().unwrap_or_else(|e| e.into_inner()).push((plugin.into(), text.into()));
    pulse::wake();
}
#[derive(Default)]
struct Shared {
    status: HashMap<String, Status>,
    wishes: VecDeque<Wish>,
    version: u64,
}
type Board = Arc<Mutex<Shared>>;
fn lock(board: &Board) -> MutexGuard<'_, Shared> {
    board.lock().unwrap_or_else(|e| e.into_inner())
}
enum Msg {
    Tell(Value),
    /// A question of the bus for the function with this number.
    Ask(u64, Call),
    Response(Response),
    Close,
}
type Stamp = Option<(u64, SystemTime)>;
fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}
struct Session {
    script: Script,
    stamp: Stamp,
    send: mpsc::Sender<Msg>,
    closing: Arc<AtomicBool>,
    /// Ends once nothing is written any more, so that a new run finds what the last one kept.
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        #[cfg(any(target_os = "ios", test))]
        crate::inline_video::withdraw(&self.closing);
        let _ = self.send.send(Msg::Close);
    }
}
#[derive(Default)]
pub struct Host {
    sessions: HashMap<String, Session>,
    board: Board,
    /// When the files were looked at.
    seen: Option<Instant>,
}
impl Host {
    /// Runs exactly these scripts. True when one began, which knows nothing of the player yet.
    pub fn sync(&mut self, scripts: &[Script], data: &Path) -> bool {
        let look = self.seen.is_none_or(|at| at.elapsed() > Duration::from_secs(1));
        let same = scripts.len() == self.sessions.len() && scripts.iter().all(|s| self.sessions.get(&s.id).is_some_and(|o| o.script == *s));
        if same && !look {
            return false;
        }
        self.seen = Some(Instant::now());
        let old = std::mem::take(&mut self.sessions);
        let mut began = false;
        let mut ended = HashMap::new();
        for (id, session) in old {
            let stays = scripts.iter().any(|s| *s == session.script) && stamp(&session.script.path) == session.stamp;
            if stays {
                self.sessions.insert(id, session);
            } else {
                ended.insert(id, session);
            }
        }
        *REACH.lock().unwrap_or_else(|e| e.into_inner()) = scripts.iter().map(|s| (s.id.clone(), s.domains.clone())).collect();
        for script in scripts {
            if self.sessions.contains_key(&script.id) {
                continue;
            }
            let before = ended.remove(&script.id).and_then(|mut s| s.thread.take());
            self.sessions.insert(script.id.clone(), open(script, data, before, self.board.clone()));
            began = true;
        }
        let mut board = lock(&self.board);
        let count = board.status.len();
        board.status.retain(|id, _| self.sessions.contains_key(id));
        if board.status.len() != count {
            board.version += 1;
        }
        began
    }
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }
    /// `track`, `state` or `line`, with what is true now.
    pub fn tell(&self, event: &str, data: &Value) {
        for session in self.sessions.values() {
            let _ = session.send.send(Msg::Tell(json!({ "event": event, "data": data })));
        }
    }
    /// The same for something a plugin said.
    pub fn pass_on(&self, name: &str, data: &Value) {
        for session in self.sessions.values() {
            let _ = session.send.send(Msg::Tell(json!({ "event": name, "own": true, "data": data })));
        }
    }
    pub fn act(&self, id: &str, name: &str) -> std::result::Result<(), String> {
        let session = self.sessions.get(id).ok_or("这个插件没有运行")?;
        if !lock(&self.board).status.get(id).is_some_and(|s| s.actions.iter().any(|a| a == name)) {
            return Err(format!("插件没有「{name}」这个操作"));
        }
        session.send.send(Msg::Tell(json!({ "act": name }))).map_err(|_| "这个插件已停止".into())
    }
    pub fn wishes(&self) -> Vec<Wish> {
        for (id, text) in std::mem::take(&mut *COMPLAINTS.lock().unwrap_or_else(|e| e.into_inner())) {
            if self.sessions.contains_key(&id) {
                say(&self.board, &id, &text);
            }
        }
        lock(&self.board).wishes.drain(..).collect()
    }
    pub fn version(&self) -> u64 {
        lock(&self.board).version
    }
    pub fn status(&self) -> HashMap<String, Status> {
        lock(&self.board).status.clone()
    }
}

fn edit(board: &Board, id: &str, change: impl FnOnce(&mut Status)) {
    let mut board = lock(board);
    let status = board.status.entry(id.to_owned()).or_default();
    let before = status.clone();
    change(status);
    if *status != before {
        board.version += 1;
        drop(board);
        pulse::wake();
    }
}
fn say(board: &Board, id: &str, text: &str) {
    let text = text.chars().take(300).collect::<String>();
    edit(board, id, |s| {
        s.log.push(text);
        let extra = s.log.len().saturating_sub(LINES);
        s.log.drain(..extra);
    });
}
fn open(script: &Script, data: &Path, before: Option<std::thread::JoinHandle<()>>, board: Board) -> Session {
    let (send, receive) = mpsc::channel();
    let closing = Arc::new(AtomicBool::new(false));
    let (own, ending, back) = (script.clone(), closing.clone(), send.clone());
    let safe: String = script.id.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    let kept = data.join("scripts").join(format!("{safe}.json"));
    lock(&board).status.insert(script.id.clone(), Status::default());
    let (told, id) = (board.clone(), script.id.clone());
    // A caller can ask for the page immediately after sync(). Include the time
    // before the OS schedules this thread and before the script is read.
    let starting = Starting::new();
    let thread = std::thread::Builder::new().name("lx-script".into()).stack_size(STACK).spawn(move || {
        if let Some(before) = before {
            let _ = before.join();
        }
        let end = serve(&own, &kept, back, &receive, ending.clone(), &board, starting);
        #[cfg(any(target_os = "ios", test))]
        crate::inline_video::withdraw(&ending);
        bus::withdraw(&own.id);
        crate::foreign::withdraw(&own.id);
        // Another run of it has its own say.
        if let (Err(e), false) = (end, ending.load(Ordering::Relaxed)) {
            let e = advised(&e.to_string());
            say(&board, &own.id, &format!("已停止：{e}"));
            edit(&board, &own.id, |s| (s.phase, s.actions) = (Phase::Failed(e), vec![]));
        }
    });
    let thread = match thread {
        Ok(thread) => Some(thread),
        Err(e) => {
            edit(&told, &id, |s| s.phase = Phase::Failed(e.to_string()));
            None
        }
    };
    Session { script: script.clone(), stamp: stamp(&script.path), send, closing, thread }
}
struct Starting;
impl Starting {
    fn new() -> Self {
        bus::STARTING.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for Starting {
    fn drop(&mut self) {
        bus::STARTING.fetch_sub(1, Ordering::Relaxed);
    }
}
/// What to take in place of something that only Node.js or a browser has: said where its author looks first.
fn advised(error: &str) -> String {
    const ELSEWHERE: &[(&str, &str)] = &[
        ("require", "把需要的代码写进这一个文件，或用 esbuild 打成一个文件"),
        ("module", "插件是一个文件，直接写在最外层，不用导出"),
        ("exports", "插件是一个文件，直接写在最外层，不用导出"),
        ("process", "设置用 lx.store，运行程序用 lx.program"),
        ("fetch", "用 lx.fetch"),
        ("XMLHttpRequest", "用 lx.fetch"),
        ("WebSocket", "用 lx.fetch 定时去问"),
        ("localStorage", "用 lx.store"),
        ("document", "界面用 lx.page 和 lx.add"),
        ("navigator", "这里没有浏览器"),
        ("alert", "用 lx.notice"),
        ("Worker", "把工作分成几段，中间用 await 让一让"),
        ("WebAssembly", "用 JavaScript 来写"),
    ];
    let what = error.split(" is not defined").next().filter(|w| w.len() < error.len()).map(|w| w.rsplit(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).unwrap_or_default());
    match ELSEWHERE.iter().find(|(name, _)| Some(*name) == what) {
        Some((name, instead)) => format!("{error}。插件不在 Node.js 或浏览器里运行，没有 {name}：{instead}"),
        None => error.to_owned(),
    }
}
fn serve(script: &Script, kept: &Path, send: mpsc::Sender<Msg>, receive: &mpsc::Receiver<Msg>, closing: Arc<AtomicBool>, board: &Board, starting: Starting) -> Result<()> {
    if std::fs::metadata(&script.path)?.len() > CODE {
        return Err("脚本太大".into());
    }
    let code = std::fs::read(&script.path)?;
    // Looked at here, in what really runs.
    let allowed = !script.programs.is_empty() && crate::program::seal(&script.programs, &code, &script.home) == script.seal;
    let mut programs: HashMap<u64, crate::program::Program> = HashMap::new();
    let code = String::from_utf8_lossy(&code);
    let mut starting = Some(starting);
    let store: Value = std::fs::read(kept).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_else(|| json!({}));
    let about = json!({ "plugin": true, "id": script.id, "name": script.name, "version": script.version, "store": store });
    #[cfg(any(target_os = "ios", test))]
    let about = { let mut v = about; v["inlineVideo"] = true.into(); v };
    let own = send.clone();
    let mut asked: HashMap<u64, (String, Call)> = HashMap::new();
    let mut names: HashMap<u64, String> = HashMap::new();
    let mut count = 0;
    // Work for others, away from the engine: `run` may take its time.
    let busy = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let work = |key: Value, run: Box<dyn FnOnce() -> std::result::Result<Value, String> + Send>| {
        let (send, busy) = (own.clone(), busy.clone());
        let tell = move |result: std::result::Result<Value, String>| {
            let message = match result {
                Ok(value) => json!({ "done": key, "value": value }),
                Err(error) => json!({ "done": key, "error": error }),
            };
            let _ = send.send(Msg::Tell(message));
        };
        if busy.fetch_add(1, Ordering::Relaxed) >= 64 {
            busy.fetch_sub(1, Ordering::Relaxed);
            return tell(Err("同时做的事太多".into()));
        }
        std::thread::spawn(move || {
            tell(run());
            busy.fetch_sub(1, Ordering::Relaxed);
        });
    };
    let mut engine = Engine::new(&about, closing.clone(), move || {
        let send = send.clone();
        Box::new(move |response| {
            let _ = send.send(Msg::Response(response));
        })
    })?;
    engine.only(script.domains.clone());
    engine.run(code.trim_start_matches('\u{feff}')).map_err(|e| -> Box<dyn std::error::Error> {
        // The engine only says that it did not expect the word that follows.
        match code.lines().map(str::trim_start).find(|l| l.starts_with("import ") || l.starts_with("export ")) {
            Some(line) => format!("{e}。插件是一个文件，不能用 import 和 export：{}", line.chars().take(60).collect::<String>()).into(),
            None => e,
        }
    })?;
    edit(board, &script.id, |s| s.phase = Phase::Running);
    loop {
        let mut store = None;
        let first = starting.take();
        while let Some(event) = engine.event() {
            let text = || event["text"].as_str().unwrap_or_default();
            match event["kind"].as_str() {
                Some("run") => {
                    let (cmd, allowed) = (event["cmd"].clone(), may_run(&event["cmd"], &script.commands));
                    // Its own way of doing a command does not count for what it asks for itself.
                    let origin = bus::beside(&script.id, &format!("command:{}", cmd["cmd"].as_str().unwrap_or_default()));
                    work(event["key"].clone(), Box::new(move || allowed.and_then(|()| command(cmd, origin)).map(|text| text.map_or(Value::Null, Value::String))));
                }
                Some("offer") => {
                    let (n, name) = (event["n"].as_u64().unwrap_or_default(), event["name"].as_str().unwrap_or_default());
                    let back = Mutex::new(own.clone());
                    let send = move |call: Call| back.lock().unwrap_or_else(|e| e.into_inner()).send(Msg::Ask(n, call)).is_ok();
                    match bus::offer(&script.id, name, event["when"].as_object().cloned().unwrap_or_default(), event["about"].as_str().unwrap_or_default(), Arc::new(send)) {
                        Ok(_) => _ = names.insert(n, name.to_owned()),
                        Err(e) => say(board, &script.id, &format!("没有接管：{e}")),
                    }
                }
                Some("reply") => {
                    if let Some((_, call)) = event["of"].as_u64().and_then(|of| asked.remove(&of)) {
                        call.answer(match event["error"].as_str() {
                            Some(e) => Said::Answer(Err(advised(e))),
                            None if event["pass"] == true => Said::Pass,
                            None => Said::Answer(Ok(event["value"].clone())),
                        });
                    }
                }
                Some("usual") => {
                    let found = event["of"].as_u64().and_then(|of| asked.get(&of)).map(|(name, call)| (name.clone(), call.origin.clone()));
                    let args = event["args"].clone();
                    work(event["key"].clone(), Box::new(move || {
                        let (name, origin) = found.ok_or("已经回答过了，不能再用 usual")?;
                        bus::usual_of(&origin, &name, args)
                    }));
                }
                Some("call") => {
                    let (name, args) = (event["name"].as_str().unwrap_or_default().to_owned(), event["args"].clone());
                    work(event["key"].clone(), Box::new(move || if name.starts_with("command:") { Err("命令用 lx.run".into()) } else { bus::call(&name, args) }));
                }
                Some("say") => {
                    let name = event["name"].as_str().unwrap_or_default().chars().take(120).collect::<String>();
                    if ["track", "state", "line"].contains(&name.as_str()) || name.is_empty() {
                        say(board, &script.id, &format!("事件不能叫「{name}」"));
                    } else {
                        lock(board).wishes.push_back(Wish::Say { name, data: event["data"].clone() });
                        pulse::wake();
                    }
                }
                Some("platform") => {
                    let short = |v: &Value| v.as_str().unwrap_or_default().trim().chars().take(16).collect::<String>();
                    let id = bus::fixed(&short(&event["id"]));
                    let pairs = |v: &Value| v.as_array().into_iter().flatten().take(200).map(|c| (c["id"].clone(), short(&c["name"]))).collect::<Vec<_>>();
                    let sorts = pairs(&event["sorts"]).into_iter().filter_map(|(id, name)| Some((bus::fixed(id.as_str()?), bus::fixed(&name)))).collect::<Vec<_>>();
                    let sorts = if sorts.is_empty() { vec![("recommend", "推荐")] } else { sorts };
                    let platform = bus::Platform {
                        id,
                        name: bus::fixed(&short(&event["name"])),
                        short: bus::fixed(&short(&event["short"]).chars().take(4).collect::<String>()),
                        plugin: script.id.clone(),
                        charts: pairs(&event["charts"]).into_iter().map(|(n, name)| (bus::list_id(id, &n), name)).collect(),
                        sorts: Box::leak(sorts.into_boxed_slice()),
                        links: event["links"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|l| l.trim().to_ascii_lowercase()).filter(|l| l.contains('.')).collect(),
                    };
                    if let Err(e) = bus::add_platform(platform) {
                        say(board, &script.id, &format!("没有加上平台：{e}"));
                    }
                }
                Some("mode") => {
                    let name = event["name"].as_str().unwrap_or_default().chars().take(12).collect();
                    bus::add_mode(bus::Mode { id: event["id"].as_str().unwrap_or_default().to_owned(), name });
                }
                Some("ui") => {
                    let mut style = event["style"].as_str().unwrap_or_default().to_owned();
                    if let Err(e) = bus::ui::plain_style(&style) {
                        say(board, &script.id, &format!("没有使用 lx.style：{e}"));
                        style.clear();
                    }
                    let mut player = event["player"].clone();
                    if player["html"].as_str().is_some_and(|html| html.len() > 1_000_000) {
                        say(board, &script.id, "没有使用 lx.videoPlayer：网页太大，最多 1 MB");
                        player = Value::Null;
                    }
                    bus::ui::set(bus::ui::Part { plugin: script.id.clone(), entries: event["entries"].clone(), changes: event["changes"].clone(), style, player });
                }
                #[cfg(any(target_os = "ios", test))]
                Some("inline-register") => {
                    let send = own.clone();
                    crate::inline_video::register(script, &closing, move |request| send.send(Msg::Tell(request)).is_ok());
                }
                Some("engine") => {
                    let back = Mutex::new(own.clone());
                    crate::foreign::add(&script.id, Arc::new(move |what| _ = back.lock().unwrap_or_else(|e| e.into_inner()).send(Msg::Tell(json!({ "engine": what })))));
                }
                Some("playing") => crate::foreign::say(&script.id, event["report"].clone()),
                Some("start") => {
                    let (n, name) = (event["n"].as_u64().unwrap_or_default(), event["name"].as_str().unwrap_or_default());
                    let args = event["args"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
                    let back = Mutex::new(own.clone());
                    let tell = move |mut what: Value| {
                        what["program"] = n.into();
                        let _ = back.lock().unwrap_or_else(|e| e.into_inner()).send(Msg::Tell(what));
                    };
                    let started = if !script.programs.iter().any(|p| p == name) {
                        Err(format!("清单里没有写要运行「{name}」：{{ \"kind\": \"programs\", \"scope\": [\"{name}\"] }}").into())
                    } else if !allowed {
                        Err(format!("还没有允许这个插件运行「{name}」，请在插件中心点「允许」").into())
                    } else if programs.len() >= 8 {
                        Err("同时运行的程序太多".into())
                    } else {
                        crate::program::Program::start(name, &args, &script.home, Arc::new(tell))
                    };
                    match started {
                        Ok(program) => _ = programs.insert(n, program),
                        Err(e) => {
                            say(board, &script.id, &e.to_string());
                            let _ = own.send(Msg::Tell(json!({ "program": n, "exit": null, "error": e.to_string() })));
                        }
                    }
                }
                Some("write") => {
                    if let Some(program) = event["n"].as_u64().and_then(|n| programs.get(&n)) {
                        program.write(text());
                    }
                }
                Some("stop") => _ = event["n"].as_u64().and_then(|n| programs.remove(&n)),
                Some("fresh") => bus::ui::refresh(&script.id, event["page"].as_str().unwrap_or_default()),
                Some("go") => bus::ui::go(event["page"].as_str().unwrap_or_default(), event["args"].clone()),
                Some("notice") => {
                    let text = text().chars().take(200).collect();
                    lock(board).wishes.push_back(Wish::Notice { name: script.name.clone(), text });
                    pulse::wake();
                }
                Some("log") => say(board, &script.id, text()),
                Some("error") => say(board, &script.id, &format!("出错：{}", advised(event["message"].as_str().unwrap_or_default()))),
                Some("actions") => {
                    let names = event["names"].as_array().into_iter().flatten().filter_map(Value::as_str).take(12);
                    let names = names.map(|n| n.chars().take(30).collect()).collect();
                    edit(board, &script.id, |s| s.actions = names);
                }
                Some("store") => store = Some(event["data"].clone()),
                _ => {}
            }
        }
        // What it offers is known now.
        drop(first);
        if let Some(store) = store {
            if let Err(e) = keep(kept, &store) {
                say(board, &script.id, &format!("没有保存数据：{e}"));
            }
        }
        let now = Instant::now();
        let wait = engine.next_timer().map_or(Duration::from_secs(3600), |at| at.saturating_duration_since(now) + Duration::from_millis(1));
        match receive.recv_timeout(wait) {
            Ok(Msg::Tell(message)) => engine.ask(&message)?,
            Ok(Msg::Ask(n, mut call)) => {
                count += 1;
                let args = std::mem::take(&mut call.args);
                asked.insert(count, (names.get(&n).cloned().unwrap_or_default(), call));
                engine.ask(&json!({ "ask": count, "n": n, "args": args }))?;
            }
            Ok(Msg::Response(response)) => engine.respond(response)?,
            Ok(Msg::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        // Many messages must not hold up the timers.
        engine.tick()?;
        if closing.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
}
fn keep(path: &Path, store: &Value) -> Result<()> {
    let text = serde_json::to_vec(store)?;
    if text.len() > KEPT {
        return Err("超过 256 KB".into());
    }
    std::fs::create_dir_all(path.parent().ok_or("没有数据目录")?)?;
    let fresh = path.with_extension("new");
    std::fs::write(&fresh, text)?;
    std::fs::rename(fresh, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lx-scripts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn until<T>(what: &str, mut test: impl FnMut() -> Option<T>) -> T {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(found) = test() {
                return found;
            }
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[test]
    fn what_other_surroundings_have_is_explained() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        assert!(advised("ReferenceError: require is not defined").ends_with("esbuild 打成一个文件"));
        assert_eq!(advised("song is not defined"), "song is not defined");
        let dir = folder("elsewhere");
        for (n, code, says) in [
            (0, "const http = require('http')", "没有 require"),
            (1, "import fs from 'fs'", "不能用 import"),
            (4, "const a = 1\nexport default a", "不能用 import"),
            (5, "import { b } from './b.js'", "不能用 import"),
            (2, "setTimeout(() => localStorage.setItem('a', 1))", "用 lx.store"),
            (3, "for (const n of ['Buffer', 'URL', 'URLSearchParams', 'TextEncoder', 'TextDecoder', 'atob', 'btoa', 'crypto', 'setTimeout', 'setInterval', 'console']) if (typeof globalThis[n] === 'undefined') throw new Error('missing ' + n)\nfor (const n of ['require', 'process', 'document', 'fetch', 'XMLHttpRequest', 'WebSocket', 'localStorage', 'Worker', 'WebAssembly']) if (typeof globalThis[n] !== 'undefined') throw new Error('has ' + n)\nconsole.log('as the guide says')", "as the guide says"),
        ] {
            let path = dir.join(format!("{n}.js"));
            std::fs::write(&path, code).unwrap();
            let id = format!("user.elsewhere{n}");
            let script = Script { id: id.clone(), name: "甲".into(), version: "1".into(), path, domains: vec![], commands: vec![], programs: vec![], seal: String::new(), home: PathBuf::new() };
            let mut host = Host::default();
            host.sync(&[script], &dir);
            let log = until("the script says something", || host.status().remove(&id).map(|s| s.log).filter(|l| !l.is_empty()));
            println!("{log:?}");
            assert!(log.iter().any(|l| l.contains(says)), "{log:?}");
        }
    }
    #[test]
    fn inline_video_is_private_and_belongs_to_one_script_run() {
        use crate::inline_video::{self as video, Reply};
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("inline-video");
        let plugin = |id: &str, source: &str, domains: &[&str]| {
            let path = dir.join(format!("{id}.js"));
            std::fs::write(&path, source).unwrap();
            Script { id: id.into(), name: "inline".into(), version: "1".into(), path, domains: domains.iter().map(|d| d.to_string()).collect(), commands: vec![], programs: vec![], seal: String::new(), home: PathBuf::new() }
        };
        let script = plugin("user.inline", r#"
            let secondVisit = false
            lx.page({ id:'show', show: args => {
                if (args.broken && secondVisit) throw new Error('cannot refresh')
                if (args.broken) secondVisit = true
                return {html:'<div data-lx-native-video></div>'}
            } })
            lx.page({ id:'plain', show: () => ({html:'<div></div>'}) })
            lx.nativeVideo(async (ref, onCancel) => {
                if (ref === 'error') {
                    setTimeout(() => { throw new Error('private-marker') }, 5)
                    lx.request('https://?bad', {}, () => { throw new Error('private-marker') })
                    throw new Error('private-marker')
                }
                if (ref === 'slow') {
                    onCancel(() => { console.log('aborted'); throw new Error('private-marker') })
                    await new Promise(done => setTimeout(done, 100))
                }
                const url = 'https://media.example/private-marker'
                return ref === 'clear' ? { url } : { url, key: new Uint8Array([0, 97, 0, 254]) }
            })
        "#, &["*.Media.Example", "*"]);
        let other = plugin("user.fake", r#"
            lx.provide('page:user.inline/forged', () => ({blocks:[{kind:'html',name:'<div data-lx-native-video>'}]}))
            lx.page({ id:'test', show: () => ({html:'<div data-lx-native-video>'}) })
            lx.nativeVideo(() => {})
        "#, &["*"]);
        let mut host = Host::default();
        host.sync(&[script, other], &dir);
        const PAGE: &str = "user.inline/show";
        const CONTEXT: &str = r#"["user.inline/show",{}]"#;
        const FIRST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const SECOND: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        for page in [PAGE, "user.inline/plain", "user.inline/forged", "user.fake/test"] {
            bus::ui::look(page, &json!({}));
            until("page ready", || bus::ui::pages().into_iter().find(|p| p.id == page && !p.loading && p.error.is_empty()));
            assert_eq!(video::available(&json!([page, {}]).to_string()), page == PAGE);
        }
        assert!(!video::available(PAGE));
        let args = json!({"broken": true});
        let context = json!([PAGE, args]).to_string();
        assert!(!video::available(&context));
        bus::ui::look(PAGE, &args);
        until("separate page ready", || video::available(&context).then_some(()));
        bus::ui::refresh("user.inline", PAGE);
        until("only one page failed", || bus::ui::pages().into_iter().find(|p| p.id == PAGE && p.args == args && !p.error.is_empty()));
        assert!(!video::available(&context));
        assert!(video::available(CONTEXT));
        let (send, recv) = mpsc::channel();
        let start = |id, reference, protected| {
            let send = send.clone();
            video::open(CONTEXT, id, reference, protected, move |id, result| {
                let answer = match result {
                    Reply::Source(url, key) if url.ends_with("private-marker") && key == [0, 97, 0, 254] => "bytes",
                    Reply::Source(_, []) => "clear",
                    Reply::Source(..) => "wrong",
                    Reply::Revoked => "revoked",
                    Reply::Failed => "failed",
                };
                let _ = send.send((id.to_string(), answer));
            })
        };
        let next = |id: &str, event| assert_eq!(recv.recv_timeout(Duration::from_secs(3)).unwrap(), (id.to_owned(), event));
        assert!(!start(FIRST, "https://media.example", true));
        assert!(start(FIRST, "slow", true));
        assert!(start(SECOND, "new", true));
        next(FIRST, "revoked");
        next(SECOND, "bytes");
        assert!(video::allows(SECOND, "FiLm.Media.Example"));
        assert!(video::allows(SECOND, "media.example"));
        for host in ["unlisted.example", "badmedia.example", "media.example.com", "media.example.", ".media.example", "127.0.0.1", "media.example:80"] {
            assert!(!video::allows(SECOND, host));
        }
        video::close(FIRST);
        assert!(!video::allows(FIRST, "media.example"));
        video::close(SECOND);
        assert!(!video::allows(SECOND, "media.example"));
        assert!(start(FIRST, "error", true));
        next(FIRST, "failed");
        assert!(!video::allows(FIRST, "media.example"));
        video::close(FIRST);
        assert!(start(SECOND, "clear", true));
        next(SECOND, "failed");
        video::close(SECOND);
        assert!(start(FIRST, "clear", false));
        next(FIRST, "clear");
        std::thread::sleep(Duration::from_millis(180));
        assert!(recv.try_recv().is_err());
        let log = host.status().remove("user.inline").unwrap().log;
        assert!(log.iter().any(|s| s == "aborted"));
        assert_eq!(log.iter().filter(|s| s.contains("已隐藏详情")).count(), 2, "{log:?}");
        assert!(log.iter().all(|s| !s.contains("private-marker")));
        assert!(bus::ui::pages().iter().all(|p| !p.data.to_string().contains("private-marker")));
        assert!(!dir.join("scripts/user.inline.json").exists());
        host.sync(&[], &dir);
        next(FIRST, "revoked");
        assert!(!video::available(CONTEXT));
        assert!(!video::allows(FIRST, "media.example"));
    }
    #[test]
    fn scripts_hear_and_ask() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir = folder("talk");
        let path = dir.join("a.js");
        std::fs::write(&path, r#"
            let count = lx.store.get('count', 0)
            lx.on('track', track => { lx.store.set('count', ++count); console.log(track.name, count) })
            lx.on('line', line => { if (line && line.text === '跳过') lx.run({ cmd: 'next-track' }).then(m => console.log('done', m), e => console.log('refused', e.message)) })
            lx.on('state', () => { throw new Error('oops') })
            lx.action('问好', () => lx.notice('你好，' + lx.now.track.name))
            lx.fetch('https://other.example/').catch(error => console.log(error.message))
        "#).unwrap();
        let script = Script { id: "user.a".into(), name: "甲".into(), version: "1".into(), path: path.clone(), domains: vec!["allowed.example".into()], commands: vec![], programs: vec![], seal: String::new(), home: PathBuf::new() };
        let mut host = Host::default();
        assert!(host.sync(&[script.clone()], &dir));
        assert!(!host.sync(&[script.clone()], &dir));
        let log = |host: &Host, text: &str| {
            let status = host.status().remove("user.a").unwrap();
            status.log.iter().any(|l| l.contains(text)).then_some(())
        };
        until("the request is refused", || log(&host, "没有访问 other.example 的权限"));
        host.tell("track", &json!({ "name": "晴天" }));
        until("the song arrives", || log(&host, "晴天 1"));
        host.tell("state", &json!({ "playing": true }));
        until("an error is told", || log(&host, "出错：oops"));
        host.tell("line", &json!({ "text": "跳过" }));
        let order = until("an order", || orders().pop());
        assert_eq!(order.cmd, json!({ "cmd": "next-track" }));
        order.answer(Err("没有下一首".into()));
        until("the answer", || log(&host, "refused 没有下一首"));
        assert!(host.act("user.a", "不存在").is_err());
        host.act("user.a", "问好").unwrap();
        assert_eq!(until("a notice", || host.wishes().pop()), Wish::Notice { name: "甲".into(), text: "你好，晴天".into() });
        assert_eq!(host.status()["user.a"].phase, Phase::Running);

        // A new file runs in its place and finds what was kept.
        std::fs::write(&path, "console.log('second', lx.store.get('count')); while (lx.store.get('count') === 7);").unwrap();
        host.seen = None;
        assert!(host.sync(&[script.clone()], &dir));
        until("the second run", || log(&host, "second 1"));
        std::fs::write(&path, "lx.nothing()").unwrap();
        host.seen = None;
        host.sync(&[script], &dir);
        until("a failure", || matches!(host.status()["user.a"].phase, Phase::Failed(_)).then_some(()));
        assert!(host.status()["user.a"].actions.is_empty());
        host.sync(&[], &dir);
        assert!(host.is_empty() && host.status().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
