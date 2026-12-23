//! Plugins the user writes in JavaScript. Each runs in an engine of its own on its own thread, hears
//! what the player does and asks it to do things. What it may ask is up to whoever reads `wishes`.
use crate::{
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
    Run { id: String, key: u64, cmd: Value },
    Notice { name: String, text: String },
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
    /// How a wish went.
    pub fn answer(&self, id: &str, key: u64, result: std::result::Result<Option<String>, String>) {
        if let Some(session) = self.sessions.get(id) {
            let (message, error) = match result {
                Ok(message) => (message, None),
                Err(error) => (None, Some(error)),
            };
            let _ = session.send.send(Msg::Tell(json!({ "done": key, "message": message, "error": error })));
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
    let thread = std::thread::Builder::new().name("lx-script".into()).stack_size(STACK).spawn(move || {
        if let Some(before) = before {
            let _ = before.join();
        }
        let end = serve(&own, &kept, back, &receive, ending.clone(), &board);
        // Another run of it has its own say.
        if let (Err(e), false) = (end, ending.load(Ordering::Relaxed)) {
            say(&board, &own.id, &format!("已停止：{e}"));
            edit(&board, &own.id, |s| (s.phase, s.actions) = (Phase::Failed(e.to_string()), vec![]));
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
fn serve(script: &Script, kept: &Path, send: mpsc::Sender<Msg>, receive: &mpsc::Receiver<Msg>, closing: Arc<AtomicBool>, board: &Board) -> Result<()> {
    if std::fs::metadata(&script.path)?.len() > CODE {
        return Err("脚本太大".into());
    }
    let code = std::fs::read(&script.path)?;
    let code = String::from_utf8_lossy(&code);
    let store: Value = std::fs::read(kept).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_else(|| json!({}));
    let about = json!({ "plugin": true, "id": script.id, "name": script.name, "version": script.version, "store": store });
    let mut engine = Engine::new(&about, closing.clone(), move || {
        let send = send.clone();
        Box::new(move |response| {
            let _ = send.send(Msg::Response(response));
        })
    })?;
    engine.only(script.domains.clone());
    engine.run(code.trim_start_matches('\u{feff}'))?;
    edit(board, &script.id, |s| s.phase = Phase::Running);
    loop {
        let mut store = None;
        while let Some(event) = engine.event() {
            let text = || event["text"].as_str().unwrap_or_default();
            match event["kind"].as_str() {
                Some("run") => {
                    let wish = Wish::Run { id: script.id.clone(), key: event["key"].as_u64().unwrap_or_default(), cmd: event["cmd"].clone() };
                    lock(board).wishes.push_back(wish);
                    pulse::wake();
                }
                Some("notice") => {
                    let text = text().chars().take(200).collect();
                    lock(board).wishes.push_back(Wish::Notice { name: script.name.clone(), text });
                    pulse::wake();
                }
                Some("log") => say(board, &script.id, text()),
                Some("error") => say(board, &script.id, &format!("出错：{}", event["message"].as_str().unwrap_or_default())),
                Some("actions") => {
                    let names = event["names"].as_array().into_iter().flatten().filter_map(Value::as_str).take(12);
                    let names = names.map(|n| n.chars().take(30).collect()).collect();
                    edit(board, &script.id, |s| s.actions = names);
                }
                Some("store") => store = Some(event["data"].clone()),
                _ => {}
            }
        }
        if let Some(store) = store {
            if let Err(e) = keep(kept, &store) {
                say(board, &script.id, &format!("没有保存数据：{e}"));
            }
        }
        let now = Instant::now();
        let wait = engine.next_timer().map_or(Duration::from_secs(3600), |at| at.saturating_duration_since(now) + Duration::from_millis(1));
        match receive.recv_timeout(wait) {
            Ok(Msg::Tell(message)) => engine.ask(&message)?,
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
    fn scripts_hear_and_ask() {
        let dir = folder("talk");
        let path = dir.join("a.js");
        std::fs::write(&path, r#"
            let count = lx.store.get('count', 0)
            lx.on('track', track => { lx.store.set('count', ++count); console.log(track.name, count) })
            lx.on('line', line => { if (line.text === '跳过') lx.run({ cmd: 'next-track' }).then(m => console.log('done', m), e => console.log('refused', e.message)) })
            lx.on('state', () => { throw new Error('oops') })
            lx.action('问好', () => lx.notice('你好，' + lx.now.track.name))
            lx.fetch('https://other.example/').catch(error => console.log(error.message))
        "#).unwrap();
        let script = Script { id: "user.a".into(), name: "甲".into(), version: "1".into(), path: path.clone(), domains: vec!["allowed.example".into()] };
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
        let wish = until("a wish", || host.wishes().pop());
        let Wish::Run { id, key, cmd } = wish else { panic!() };
        assert_eq!((id.as_str(), &cmd), ("user.a", &json!({ "cmd": "next-track" })));
        host.answer(&id, key, Err("没有下一首".into()));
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
