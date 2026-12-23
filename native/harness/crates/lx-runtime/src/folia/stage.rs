//! Pushes the playing song, its lyrics and the clock to the lyric stage of Folia. The stage has its
//! own address and token in a file that Folia writes. While Folia is connected through the link it
//! already follows playback, so nothing is pushed.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum StageState {
    #[default]
    Off,
    Waiting,
    Connected,
    /// Folia follows playback through the link.
    Paused,
}
#[derive(Clone, Copy, Default, PartialEq)]
struct Status {
    state: StageState,
    port: u16,
    detached: bool,
}
pub struct Stage {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    shared: Arc<Shared>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Stage {
    pub fn start(hub: &Hub) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Status { state: StageState::Waiting, ..Default::default() }));
        let mut pusher = Pusher {
            shared: hub.shared.clone(),
            status: status.clone(),
            conn: None,
            refused: None,
            checked: None,
            song: None,
            session: None,
            detached: false,
        };
        let end = stop.clone();
        let worker = std::thread::spawn(move || {
            while !end.load(Ordering::Acquire) {
                pusher.turn();
                let board = pusher.shared.board();
                drop(pusher.shared.changed.wait_timeout(board, Duration::from_millis(250)));
            }
            pusher.clear();
        });
        Self { stop, status, shared: hub.shared.clone(), worker: Some(worker) }
    }
    fn status(&self) -> Status {
        *self.status.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn state(&self) -> StageState {
        self.status().state
    }
    pub fn port(&self) -> u16 {
        self.status().port
    }
    /// Something else took the stage over; the next song goes there again.
    pub fn detached(&self) -> bool {
        self.status().detached
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.shared.changed.notify_all();
        // The stage is emptied on the way out, but nobody waits long for a program that hangs.
        let end = Instant::now() + Duration::from_millis(1500);
        while self.worker.as_ref().is_some_and(|w| !w.is_finished()) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

const CHECK: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(5);
/// How long a new song waits for its lyrics and cover.
const SETTLE: Duration = Duration::from_millis(800);
const LIMIT: Duration = Duration::from_secs(4);

fn location() -> Option<PathBuf> {
    match runtime_dir() {
        Some(dir) => Some(dir.join("folia").join("stage.json")),
        None => Some(crate::store::system_data()?.join("Folia").join("stage").join("connection.json")),
    }
}
#[derive(Clone, PartialEq)]
struct Connection {
    port: u16,
    token: String,
}
/// The song that plays and what is known about it.
struct Current {
    key: String,
    since: Instant,
    /// The outer `None` while it is looked for.
    cover: Arc<Mutex<Option<Option<Value>>>>,
}
#[derive(PartialEq, Clone, Copy)]
struct Clock {
    position: u64,
    duration: u64,
    paused: bool,
    rate: u64,
}
struct Session {
    /// What was pushed, to push again only when it changed.
    content: Value,
    updated: Value,
    clock: Clock,
    sent: Instant,
}
struct Pusher {
    shared: Arc<Shared>,
    status: Arc<Mutex<Status>>,
    conn: Option<Connection>,
    /// A connection not to use before some moment, `None` for never.
    refused: Option<(Connection, Option<Instant>)>,
    checked: Option<Instant>,
    song: Option<Current>,
    session: Option<Session>,
    detached: bool,
}
impl Pusher {
    fn publish(&self, state: StageState) {
        let status = Status { state, port: self.conn.as_ref().map_or(0, |c| c.port), detached: self.detached };
        let mut old = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if *old != status {
            *old = status;
            drop(old);
            pulse::wake();
        }
    }
    fn lose(&mut self, until: Option<Instant>) {
        self.session = None;
        self.refused = self.conn.take().map(|c| (c, until));
    }
    /// `None` when the connection is gone.
    fn send(&mut self, method: &str, path: &str, body: Option<&Value>) -> Option<(u16, Value)> {
        let conn = self.conn.clone()?;
        match call(conn.port, &conn.token, method, path, "", body, LIMIT) {
            Ok((401, _)) => self.lose(None),
            Ok((503, _)) | Err(_) => self.lose(Some(Instant::now() + RETRY)),
            Ok(answer) => return Some(answer),
        }
        None
    }
    fn clear(&mut self) {
        if self.session.take().is_some() {
            self.send("DELETE", "/stage/state", None);
        }
    }
    fn find(&mut self) {
        if self.checked.is_some_and(|t| t.elapsed() < CHECK) {
            return;
        }
        self.checked = Some(Instant::now());
        let found = location().and_then(|p| std::fs::read(p).ok()).and_then(|raw| read_connection(&raw));
        let found = found.map(|(port, token, _)| Connection { port, token });
        if found == self.conn {
            return;
        }
        self.session = None;
        self.conn = None;
        let Some(found) = found else { return };
        let refused = self.refused.as_ref().filter(|r| r.0 == found);
        if refused.is_some_and(|r| r.1.is_none_or(|t| t > Instant::now())) {
            return;
        }
        self.conn = Some(found);
        match self.send("GET", "/stage/status", None) {
            Some((200, _)) => self.detached = false,
            Some(_) => self.lose(Some(Instant::now() + RETRY)),
            None => {}
        }
    }
    fn turn(&mut self) {
        let (now, position, linked) = {
            let b = self.shared.board();
            (b.now.clone(), b.position(), b.client())
        };
        if linked {
            self.clear();
            self.detached = false;
            return self.publish(StageState::Paused);
        }
        self.find();
        self.show(&now, position);
        self.publish(if self.conn.is_some() { StageState::Connected } else { StageState::Waiting });
    }
    fn show(&mut self, now: &Playing, position: u64) {
        let Some(song) = now.song.clone().filter(|_| now.active) else {
            self.song = None;
            self.detached = false;
            return self.clear();
        };
        let key = song.key();
        if self.song.as_ref().is_none_or(|s| s.key != key) {
            let cover = Arc::new(Mutex::new(None));
            let (out, shared, of) = (cover.clone(), self.shared.clone(), song.clone());
            std::thread::spawn(move || {
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(cover::of(&of));
                shared.changed.notify_all();
            });
            self.song = Some(Current { key, since: Instant::now(), cover });
            self.detached = false;
        }
        let Some(current) = &self.song else { return };
        if self.conn.is_none() || self.detached {
            return;
        }
        let cover = current.cover.lock().unwrap_or_else(|e| e.into_inner());
        // The new song takes the stage once, together with its lyrics and its cover.
        let waits = (now.lyric.is_none() || cover.is_none()) && current.since.elapsed() < SETTLE;
        if waits && self.session.is_none() {
            return;
        }
        let clock = Clock { position, duration: now.duration_ms, paused: !now.playing || now.loading, rate: now.rate.to_bits() };
        let title = song.name.trim();
        let mut content = json!({ "song": current.key, "title": if title.is_empty() { "LX Music" } else { title } });
        for (name, text) in [("artist", &song.artist), ("album", &song.album)] {
            if !text.trim().is_empty() {
                content[name] = text.trim().into();
            }
        }
        if let Some(text) = now.lyric.as_ref().filter(|t| !t.is_empty()) {
            content["lyricSource"] = json!({ "type": "local", "lrcContent": &**text });
        }
        if let Some(Some(Value::Object(cover))) = &*cover {
            for (k, v) in cover {
                content[k] = v.clone();
            }
        }
        drop(cover);
        match &self.session {
            Some(s) if s.content["song"] != content["song"] && waits => {}
            Some(s) if s.content == content => self.tick(clock),
            _ => self.push(content, clock),
        }
    }
    fn push(&mut self, content: Value, clock: Clock) {
        let mut body = content.clone();
        if let Some(b) = body.as_object_mut() {
            b.remove("song");
            b.insert("positionMs".into(), clock.position.into());
            b.insert("paused".into(), clock.paused.into());
            if clock.duration > 0 {
                b.insert("durationMs".into(), clock.duration.into());
            }
        }
        let sent = Instant::now();
        let mut answer = self.send("POST", "/stage/lyrics", Some(&body));
        if answer.as_ref().is_some_and(|a| a.0 == 413) {
            if let Some(b) = body.as_object_mut() {
                b.remove("cover");
                b.remove("coverUrl");
            }
            answer = self.send("POST", "/stage/lyrics", Some(&body));
        }
        if let Some((status, v)) = answer {
            // A refused song is not sent over and over; its next change is.
            let updated = if status == 200 { v["lyricsSession"]["updatedAt"].clone() } else { Value::Null };
            self.session = Some(Session { content, updated, clock, sent });
        }
    }
    fn tick(&mut self, clock: Clock) {
        let Some(s) = &self.session else { return };
        if s.updated.is_null() {
            return;
        }
        let rate = f64::from_bits(s.clock.rate);
        let passed = if s.clock.paused { 0. } else { s.sent.elapsed().as_millis() as f64 * rate };
        let expected = s.clock.position + passed as u64;
        let jumped = expected.min(if clock.duration > 0 { clock.duration } else { u64::MAX }).abs_diff(clock.position) > 1000;
        let changed = (s.clock.duration, s.clock.paused, s.clock.rate) != (clock.duration, clock.paused, clock.rate);
        // The clock of the stage runs at normal speed, so other speeds need more corrections.
        let every = Duration::from_millis(if f64::from_bits(clock.rate) == 1. { 5000 } else { 500 });
        if !changed && !jumped && (clock.paused || s.sent.elapsed() < every) {
            return;
        }
        let mut body = json!({ "positionMs": clock.position, "paused": clock.paused, "sessionUpdatedAt": s.updated });
        if clock.duration > 0 {
            body["durationMs"] = clock.duration.into();
        }
        let sent = Instant::now();
        match self.send("POST", "/stage/lyrics/clock", Some(&body)) {
            // Somebody else uses the stage now. The next song comes back to it.
            Some((409, _)) => {
                self.session = None;
                self.detached = true;
            }
            Some(_) => {
                if let Some(s) = &mut self.session {
                    (s.clock, s.sent) = (clock, sent);
                }
            }
            None => {}
        }
    }
}
