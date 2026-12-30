//! Folia on this computer. `link` is the server Folia uses to search, read the lists and control
//! playback here; `stage` sends the playing song and its lyrics to Folia's lyric stage. Both speak
//! the protocols of the original application, so Folia needs no change.
//!
//! The plugin runtime publishes what plays with `Hub::publish` and answers `Hub::next_ask`.
mod cover;
mod link;
mod lyric;
mod ops;
mod stage;

pub use link::{Link, LinkState};
pub use lyric::{compose, Verse, Word};
pub use stage::{Stage, StageState};

use crate::account::Accounts;
use crate::catalog;
use crate::library::{Song, View};
use crate::sync::wire::{unchunk, Head};
use crate::{pulse, store, Result};
use serde_json::{json, Value};
use std::io::{BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Names of the play modes in the order of `player::MODES`.
pub fn mode_name(index: usize) -> &'static str {
    ops::MODES.get(index).copied().unwrap_or("list")
}
/// How far playback may be from where it should be before Folia hears of a jump.
const JUMP: u64 = 1500;

/// What plays now.
#[derive(Clone, Default)]
pub struct Playing {
    pub song: Option<Arc<Song>>,
    /// The list in the ids of the runtime, such as `native:default`.
    pub list: String,
    /// The song came from the queue and not from the list.
    pub later: bool,
    /// Songs waiting in the queue.
    pub waiting: usize,
    /// False when nothing was started yet or the list is over.
    pub active: bool,
    pub playing: bool,
    pub loading: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// 1.0 is normal speed.
    pub rate: f64,
    pub volume: u8,
    pub muted: bool,
    pub mode: &'static str,
    pub quality: String,
    /// The lyrics as an LX container. `None` while they load.
    pub lyric: Option<Arc<str>>,
}
/// What the link may use while it answers.
#[derive(Clone, Default)]
pub struct Access {
    /// Enabled platforms.
    pub sources: Vec<String>,
    /// Custom sources can resolve addresses on every platform.
    pub scripts: bool,
    /// `None` when the library plugin is off.
    pub db: Option<PathBuf>,
    pub accounts: Option<Accounts>,
    /// The songs of the list that plays.
    pub view: Option<View>,
}

/// A request for the player. The runtime answers through `Ask::done`.
pub enum Order {
    Play { view: View, index: usize, list: String },
    /// Go to the queued songs, `only_idle` when nothing plays.
    Later { only_idle: bool },
    Control(Control),
    /// The link changed the lists.
    Edited,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Pause(bool),
    Toggle,
    Next,
    Previous,
    Seek(u64),
    Volume(u8),
    Mute(bool),
    Speed(u16),
    Mode(usize),
    Quality(String),
}
pub struct Ask {
    pub order: Order,
    answer: Sender<std::result::Result<(), String>>,
}
impl Ask {
    pub fn done(self, result: std::result::Result<(), String>) {
        let _ = self.answer.send(result);
    }
}

/// An error with the code Folia knows.
#[derive(Debug)]
struct Fail {
    code: &'static str,
    message: String,
}
fn fail<T>(code: &'static str, message: impl Into<String>) -> std::result::Result<T, Fail> {
    Err(Fail { code, message: message.into() })
}
impl<E: Into<Box<dyn std::error::Error>>> From<E> for Fail {
    fn from(e: E) -> Self {
        Self { code: "failed", message: e.into().to_string() }
    }
}

struct Board {
    now: Playing,
    info: Arc<Value>,
    id: Option<String>,
    at: Instant,
    /// Grows with every change Folia should hear of at once.
    turn: u64,
    queue: u64,
    lists: u64,
    love: u64,
    later: u64,
    access: Access,
    streams: usize,
    client: Option<Instant>,
}
impl Board {
    /// Where playback is by now.
    fn position(&self) -> u64 {
        let n = &self.now;
        if !n.playing || n.loading {
            return n.position_ms;
        }
        let at = n.position_ms + (self.at.elapsed().as_millis() as f64 * n.rate) as u64;
        if n.duration_ms > 0 { at.min(n.duration_ms) } else { at }
    }
    fn client(&self) -> bool {
        self.streams > 0 || self.client.is_some_and(|t| t.elapsed() < Duration::from_secs(10))
    }
    fn state(&self) -> Value {
        let n = &self.now;
        json!({
            "musicId": self.id, "musicInfo": *self.info,
            "listId": self.id.is_some().then(|| shown_list(&n.list)),
            "isTempPlay": n.later, "playLaterCount": n.waiting, "isPlay": n.playing, "loading": n.loading,
            "positionMs": self.position(), "durationMs": n.duration_ms, "rate": n.rate,
            "volume": f64::from(n.volume) / 100., "mute": n.muted, "playMode": n.mode,
            "quality": { "wanted": n.quality, "current": self.id.as_ref().map_or("", |_| &n.quality), "actual": "" },
            "queueRev": self.queue, "listsRev": self.lists, "loveRev": self.love,
            "at": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
        })
    }
}
struct Shared {
    board: Mutex<Board>,
    changed: Condvar,
    asks: Mutex<Option<Sender<Ask>>>,
    lists: Mutex<Vec<(String, Instant, Arc<catalog::Shared>)>>,
}
impl Shared {
    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(|e| e.into_inner())
    }
}
/// Shared by the plugin runtime, the link and the stage.
pub struct Hub {
    shared: Arc<Shared>,
    asks: Receiver<Ask>,
}
impl Default for Hub {
    fn default() -> Self {
        let (tx, asks) = mpsc::channel();
        let board = Board {
            now: Playing { rate: 1., ..Default::default() },
            info: Arc::new(Value::Null),
            id: None,
            at: Instant::now(),
            turn: 1,
            queue: 1,
            lists: store::revision(),
            love: store::love_revision(),
            later: store::queue_revision(),
            access: Access::default(),
            streams: 0,
            client: None,
        };
        let shared = Shared { board: Mutex::new(board), changed: Condvar::new(), asks: Mutex::new(Some(tx)), lists: Mutex::default() };
        Self { shared: Arc::new(shared), asks }
    }
}
impl Hub {
    /// Called on every turn of the runtime. `at` is when the position was measured.
    pub fn publish(&self, now: Playing, at: Instant) {
        let mut b = self.shared.board();
        let expected = b.position();
        let old = &b.now;
        let same_song = match (&old.song, &now.song) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.key() == b.key(),
            (None, None) => true,
            _ => false,
        };
        let queue = old.list != now.list || old.later != now.later || old.waiting != now.waiting;
        let facts = |p: &Playing| {
            (p.active, p.playing, p.loading, p.duration_ms, p.rate.to_bits(), p.volume, p.muted, p.mode, p.quality.clone())
        };
        let mut changed = !same_song || queue || facts(old) != facts(&now);
        let lyric = match (&old.lyric, &now.lyric) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        };
        if !same_song {
            let info = now.song.as_ref().and_then(|s| crate::backup::public_info(s).ok());
            b.id = info.as_ref().and_then(|v| v["id"].as_str().map(str::to_owned));
            b.info = Arc::new(info.unwrap_or_default());
        }
        b.now = now;
        b.at = at;
        changed |= b.position().abs_diff(expected) > JUMP;
        let (lists, love, later) = (store::revision(), store::love_revision(), store::queue_revision());
        if queue || later != b.later {
            b.queue += 1;
            changed = true;
        }
        let listed = (lists, love) != (b.lists, b.love);
        (b.lists, b.love, b.later) = (lists, love, later);
        if changed {
            b.turn += 1;
        }
        if changed || listed || lyric {
            self.shared.changed.notify_all();
        }
    }
    /// The songs of the playing list changed.
    pub fn list_changed(&self) {
        let mut board = self.shared.board();
        board.queue += 1;
        board.turn += 1;
        drop(board);
        self.shared.changed.notify_all();
    }
    /// Before `publish`: Folia asks for the songs as soon as it hears that the list is another one, and only then.
    pub fn set_view(&self, view: Option<View>) {
        self.shared.board().access.view = view;
    }
    pub fn set_access(&self, access: Access) {
        self.shared.board().access = access;
    }
    pub fn next_ask(&self) -> Option<Ask> {
        self.asks.try_recv().ok()
    }
}
impl Shared {
    /// Let the runtime do something and wait for it.
    fn order(&self, order: Order) -> std::result::Result<(), Fail> {
        let (answer, wait) = mpsc::channel();
        let sender = self.asks.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let gone = || Fail { code: "unavailable", message: "The player is not running".into() };
        sender.ok_or_else(gone)?.send(Ask { order, answer }).map_err(|_| gone())?;
        pulse::wake();
        match wait.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(message)) => fail("not-playable", message),
            Err(mpsc::RecvTimeoutError::Timeout) => fail("timeout", "The player did not answer in time"),
            Err(_) => Err(gone()),
        }
    }
}

/// Names of lists as other LX programs know them. Lists they do not have count as the temporary one.
fn shown_list(id: &str) -> &str {
    match id.strip_prefix("native:") {
        Some(store::LOVE) => "love",
        Some(store::HISTORY | store::QUEUE) | None => "temp",
        Some(id) => id,
    }
}

fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| cfg!(target_os = "linux") && p.is_absolute())
}
/// Port and token from a connection file. Only this computer is ever contacted.
fn read_connection(raw: &[u8]) -> Option<(u16, String, Value)> {
    let v: Value = serde_json::from_slice(raw).ok()?;
    let port = u16::try_from(v["port"].as_u64()?).ok().filter(|p| *p > 0)?;
    let token = v["token"].as_str().filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()))?.to_owned();
    let address = v["baseUrl"].as_str().is_none_or(|u| u == format!("http://127.0.0.1:{port}"));
    (v["version"] == 1 && address).then_some((port, token, v))
}
/// A request to another program on this computer.
fn call(port: u16, token: &str, method: &str, path: &str, headers: &str, body: Option<&Value>, limit: Duration) -> Result<(u16, Value)> {
    let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), limit.min(Duration::from_secs(1)))?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    let data = body.map(Value::to_string).unwrap_or_default();
    let kind = if body.is_some() { "Content-Type: application/json; charset=utf-8\r\n" } else { "" };
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n{kind}{headers}Content-Length: {}\r\n\r\n",
        data.len()
    );
    stream.write_all(head.as_bytes())?;
    // The other side may refuse a large body before all of it was sent; its answer still counts.
    let sent = stream.write_all(data.as_bytes());
    let mut input = BufReader::new(stream);
    let head = match Head::read(&mut input) {
        Ok(head) => head,
        Err(e) => return Err(sent.err().map_or(e, Into::into)),
    };
    let status = head.first.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or("unexpected answer")?;
    let mut raw = Vec::new();
    const MAX: u64 = 4 * 1024 * 1024;
    if let Ok(length) = head.get("content-length").parse::<u64>() {
        input.take(length.min(MAX)).read_to_end(&mut raw)?;
    } else {
        input.take(MAX).read_to_end(&mut raw)?;
        if head.get("transfer-encoding").eq_ignore_ascii_case("chunked") {
            raw = unchunk(&raw).unwrap_or_default();
        }
    }
    Ok((status, serde_json::from_slice(&raw).unwrap_or_default()))
}
