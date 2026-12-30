//! Videos of plugins, shown by an MPV of their own in a window the shell lends. It is another program, so
//! a broken file or driver cannot take the player with it. Pictures are decoded by the graphics card where
//! that is safe and by the processor otherwise, the next episode is fetched ahead, and the last picture stays
//! until there is a new one. Pages ask with `act` and look at `state`; everything they send is checked here.
use crate::{mpv, net, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Write,
    sync::{atomic::{AtomicIsize, Ordering}, mpsc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

mod guest;
pub mod relabel;

/// Who shows videos, chosen among the plugins: `mpv`, a plugin of the user, or empty for the decoder of the web view.
static ENGINE: Mutex<Option<String>> = Mutex::new(None);
fn engine() -> String {
    ENGINE.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| "mpv".into())
}
/// The plugin, if it is one of the user.
fn plugin() -> Option<String> {
    Some(engine()).filter(|e| !e.is_empty() && e != "mpv")
}
pub fn choose(engine: &str) {
    let mut now = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if now.as_deref() == Some(engine) {
        return;
    }
    let before = now.replace(engine.into());
    drop(now);
    if before.is_some() {
        // The page opens it again with the new one. Ending a program can take a moment.
        std::thread::spawn(stop);
    }
}

/// The output device chosen for all sound, by the name the player shows. Empty for the usual one.
static OUTPUT: Mutex<String> = Mutex::new(String::new());
static TROUBLE: Mutex<Option<String>> = Mutex::new(None);
pub(crate) fn chosen_output() -> String {
    OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// Videos are heard there, also the one that plays now.
pub fn output(device: &str) {
    let mut now = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
    if *now == device {
        return;
    }
    *now = device.into();
    drop(now);
    guest::output(device);
    let _ = with(|t| t.device(device));
}
/// The sound of a video cannot go to the chosen device.
pub fn unrouted(device: &str) {
    if !device.is_empty() {
        *TROUBLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("视频没法使用输出设备「{device}」，先从系统默认设备出声"));
    }
}
/// What there is to tell about that, once.
pub fn trouble() -> Option<String> {
    TROUBLE.lock().unwrap_or_else(|e| e.into_inner()).take()
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The window for the picture, 0 when it goes away.
pub fn lend(window: isize) {
    WINDOW.store(window, Ordering::Release);
}
/// Whether these arguments name that window.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn is_lent(args: &[String]) -> bool {
    let window = WINDOW.load(Ordering::Acquire);
    window != 0 && args.iter().any(|a| a.rsplit('=').next() == Some(&window.to_string()))
}
/// Decodes without showing, for tests on computers without a desktop.
fn nowhere() -> bool {
    std::env::var("LX_VIDEO_OUTPUT").is_ok_and(|v| v == "null")
}
/// There is a window to draw in and something that draws.
pub fn ready() -> bool {
    (nowhere() || WINDOW.load(Ordering::Acquire) != 0) && match engine().as_str() {
        "" => false,
        "mpv" => mpv::installed(),
        plugin => crate::foreign::is_there(plugin),
    }
}

/// Where a page has its picture, in its own pixels: left, top, width, height, and how much of the height is seen.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Place {
    pub at: [f64; 4],
    pub seen: [f64; 2],
    pub on: bool,
}

#[derive(Clone, Default, Debug)]
struct State {
    /// The one that plays, by the number MPV gave it.
    entry: i64,
    loaded: bool,
    error: String,
    position: f64,
    duration: f64,
    paused: bool,
    waiting: bool,
    seeking: bool,
    ended: bool,
    size: (u32, u32),
    decoder: String,
    codec: String,
    frame: u64,
    dropped: u64,
    ahead: f64,
}
/// The line broke in the middle. It is opened again at the same place until this has taken too long.
struct Lost {
    at: f64,
    duration: f64,
    since: Instant,
    due: Instant,
    /// What MPV tells is about this again, and not about what it went on to by itself.
    begun: bool,
}
const PATIENCE: Duration = Duration::from_secs(20);

struct Theater {
    process: mpv::Process,
    writer: mpv::Wire,
    state: State,
    /// Names of the page for the numbers of MPV, and for questions whose answer is on its way.
    names: HashMap<i64, String>,
    asked: HashMap<i64, String>,
    last: i64,
    /// The one after this.
    next: Option<(String, String)>,
    /// This one, and where it was the last time that it ended too early.
    now: (String, String),
    short: Option<(String, f64)>,
    lost: Option<Lost>,
    looked: Instant,
    run: u64,
}
#[derive(Default)]
struct Stage {
    theater: Option<Theater>,
    place: Place,
    runs: u64,
}
static STAGE: Mutex<Option<Stage>> = Mutex::new(None);
fn stage() -> MutexGuard<'static, Option<Stage>> {
    let mut s = STAGE.lock().unwrap_or_else(|e| e.into_inner());
    s.get_or_insert_with(Stage::default);
    s
}
/// A page nobody has heard of for so long is gone.
const FORGOTTEN: Duration = Duration::from_secs(90);

pub fn place() -> Place {
    stage().as_ref().map(|s| s.place).unwrap_or_default()
}
/// The picture has something to show: before, the page is seen through.
pub fn showing() -> bool {
    stage().as_ref().and_then(|s| s.theater.as_ref()).is_some_and(|t| t.state.size.0 > 0) || guest::showing()
}
pub fn close() {
    if let Some(s) = stage().as_mut() { s.place = Place::default() }
    stop();
}
fn stop() {
    guest::close();
    let gone = stage().as_mut().and_then(|s| s.theater.take());
    // Ends the program, which can take a moment.
    drop(gone);
}

impl Theater {
    fn say(&mut self, command: Value) -> Result<()> {
        writeln!(self.writer, "{}", json!({ "command": command }))?;
        Ok(())
    }
    fn set(&mut self, name: &str, value: Value) -> Result<()> {
        self.say(json!(["set_property", name, value]))
    }
    /// MPV has names of its own for the devices, which it tells first.
    fn device(&mut self, name: &str) -> Result<()> {
        if name.is_empty() {
            return self.set("audio-device", json!("auto"));
        }
        writeln!(self.writer, "{}", json!({ "command": ["get_property", "audio-device-list"], "request_id": DEVICES }))?;
        Ok(())
    }
    fn devices(&mut self, all: &Value) -> Result<()> {
        let name = chosen_output();
        if name.is_empty() {
            return Ok(());
        }
        let found = all.as_array().into_iter().flatten().find(|d| d["description"] == name).map(|d| d["name"].clone());
        if found.is_none() {
            unrouted(&name);
        }
        self.set("audio-device", found.unwrap_or_else(|| json!("auto")))
    }
    fn load(&mut self, name: &str, url: &str, how: &str) -> Result<()> {
        self.last += 1;
        self.asked.insert(self.last, name.into());
        writeln!(self.writer, "{}", json!({ "command": ["loadfile", url, how], "request_id": self.last }))?;
        Ok(())
    }
    /// MPV takes a line that breaks for the end of the file and goes on with the next one.
    fn early(&mut self) -> bool {
        let s = &self.state;
        if !s.loaded || s.duration <= 0. || s.duration - s.position <= (s.duration * 0.02).max(5.) { return false }
        // Twice at the same place: it is shorter than it says.
        !self.short.as_ref().is_some_and(|(url, at)| *url == self.now.1 && (s.position - at).abs() < 3.)
    }
    fn lose(&mut self) -> Result<()> {
        let (at, now) = (self.state.position, Instant::now());
        self.short = Some((self.now.1.clone(), at));
        self.lost = Some(Lost { at, duration: self.state.duration, since: now, due: now + Duration::from_millis(500), begun: false });
        self.state.ended = false;
        if self.next.is_some() { self.say(json!(["stop"]))? }
        Ok(())
    }
    /// Tries again when it is time to.
    fn again(&mut self) -> Result<()> {
        let Some(l) = self.lost.as_mut().filter(|l| !l.begun && l.due <= Instant::now()) else { return Ok(()) };
        // An answer that does not come is no answer either.
        l.due = Instant::now() + PATIENCE;
        let (at, (name, url)) = (l.at, self.now.clone());
        self.set("start", json!(at.to_string()))?;
        self.load(&name, &url, "replace")
    }
    fn hear(&mut self, e: &Value) -> Result<()> {
        if e["request_id"].as_i64() == Some(DEVICES) {
            return self.devices(&e["data"]);
        }
        if let (Some(id @ (FRAME | DROPPED)), Some(n)) = (e["request_id"].as_i64(), e["data"].as_u64()) {
            *(if id == FRAME { &mut self.state.frame } else { &mut self.state.dropped }) = n;
            return Ok(());
        }
        if let Some(name) = e["request_id"].as_i64().and_then(|id| self.asked.remove(&id)) {
            if let Some(entry) = e["data"]["playlist_entry_id"].as_i64() {
                self.names.insert(entry, name);
            }
            return Ok(());
        }
        if let Some(l) = &mut self.lost {
            let mine = e["playlist_entry_id"].as_i64().and_then(|n| self.names.get(&n)).is_none_or(|n| *n == self.now.0);
            match e["event"].as_str().unwrap_or_default() {
                "start-file" if mine => l.begun = true,
                "end-file" if l.begun && e["reason"] == "error" => {
                    l.begun = false;
                    l.due = Instant::now() + Duration::from_secs(2);
                    if l.since.elapsed() < PATIENCE { return Ok(()) }
                    self.state.error = "network".into();
                    self.lost = None;
                    return Ok(());
                }
                _ if !l.begun => return Ok(()),
                _ => {}
            }
        }
        let early = match (e["event"].as_str().unwrap_or_default(), e["name"].as_str().unwrap_or_default()) {
            ("end-file", _) => e["reason"] == "eof" && e["playlist_entry_id"].as_i64() == Some(self.state.entry),
            ("property-change", "eof-reached") => e["data"] == true,
            _ => false,
        };
        if early && self.lost.is_none() && self.early() { return self.lose() }
        let s = &mut self.state;
        let (number, yes) = (e["data"].as_f64(), e["data"].as_bool().unwrap_or_default());
        let name = match e["request_id"].as_i64().and_then(|id| SAME.iter().find(|s| s.0 == id)) {
            // Not known yet, as the next one is only being opened.
            Some(_) if e["data"].is_null() => return Ok(()),
            Some(same) => same.1,
            None => e["name"].as_str().unwrap_or_default(),
        };
        match (e["event"].as_str().unwrap_or_default(), name) {
            ("start-file", _) => {
                let (size, paused) = (s.size, s.paused);
                *s = State { entry: e["playlist_entry_id"].as_i64().unwrap_or_default(), size, paused, ..Default::default() };
                if let Some(l) = &self.lost { (s.position, s.duration) = (l.at, l.duration) }
                let name = self.names.get(&s.entry);
                if self.next.as_ref().map(|n| &n.0) == name { if let Some(n) = self.next.take() { self.now = n } }
            }
            ("file-loaded", _) => {
                s.loaded = true;
                // The list was emptied with it.
                let next = self.lost.take().and_then(|_| self.next.clone());
                if let Some((name, url)) = next { self.load(&name, &url, "append")? }
                // Only the first one began in the middle.
                self.set("start", json!("none"))?;
            }
            ("end-file", _) if e["reason"] == "error" && e["playlist_entry_id"].as_i64() == Some(s.entry) => {
                s.error = e["file_error"].as_str().unwrap_or("error").into();
            }
            (_, "time-pos") => s.position = number.unwrap_or(s.position),
            (_, "duration") => s.duration = number.unwrap_or(s.duration),
            (_, "pause") => s.paused = yes,
            (_, "paused-for-cache") => s.waiting = yes,
            (_, "seeking") => s.seeking = yes,
            (_, "eof-reached") => s.ended = yes,
            (_, "dwidth") => s.size.0 = number.map_or(s.size.0, |n| n as u32),
            (_, "dheight") => s.size.1 = number.map_or(s.size.1, |n| n as u32),
            (_, "hwdec-current") => s.decoder = e["data"].as_str().unwrap_or_default().into(),
            (_, "video-format") => s.codec = e["data"].as_str().unwrap_or_default().into(),
            (_, "demuxer-cache-duration") => s.ahead = number.unwrap_or_default(),
            _ => {}
        }
        Ok(())
    }
}

/// Numbers of the questions for these two, which MPV does not tell by itself.
const FRAME: i64 = 1;
const DROPPED: i64 = 2;
const DEVICES: i64 = 8;
/// MPV tells these when they change, so not when the next episode has the same, such as the same length.
const SAME: [(i64, &str); 5] = [(3, "duration"), (4, "hwdec-current"), (5, "video-format"), (6, "dwidth"), (7, "dheight")];

/// Only what lies on another computer and comes encrypted. MPV also opens files and devices.
fn address(url: &str) -> Result<()> {
    if url.len() > 8192 || url.chars().any(char::is_control) || !url.starts_with("https://") {
        return Err("视频地址要以 https:// 开头".into());
    }
    net::address(url).map(|_| ()).map_err(|_| "视频地址不对".into())
}
const WATCHED: [&str; 12] = ["time-pos", "duration", "pause", "paused-for-cache", "seeking", "eof-reached", "dwidth", "dheight", "hwdec-current", "video-format", "demuxer-cache-duration", "idle-active"];

fn start(run: u64, device: &str) -> Result<Theater> {
    let window = WINDOW.load(Ordering::Acquire);
    let mut own: Vec<String> = [
        "--vid=auto", "--hwdec=auto-safe", "--osd-level=0", "--osc=no", "--input-default-bindings=no", "--input-builtin-bindings=no",
        "--input-vo-keyboard=no", "--input-cursor=no", "--cursor-autohide=no", "--hr-seek=yes",
        // The next episode is opened while this one plays, and its first picture replaces the last one of this.
        "--keep-open=yes", "--keep-open-pause=no", "--prefetch-playlist=yes",
        "--demuxer-max-bytes=64MiB", "--demuxer-max-back-bytes=16MiB", "--cache-pause-wait=2", "--network-timeout=20",
        // A plugin names one file. What lies beside it is of no concern.
        "--sub-auto=no", "--audio-file-auto=no", "--cover-art-auto=no", "--force-window=yes",
    ].map(String::from).to_vec();
    if cfg!(target_os = "linux") {
        // Without a graphics card MPV would go on to outputs that open a window of their own.
        own.push("--vo=gpu,xv,x11".into());
    }
    own.push(if nowhere() { "--vo=null".into() } else { format!("--wid={window}") });
    let (process, writer) = mpv::launch_with(own, 100, 100)?;
    let reader = writer.try_clone()?;
    let (tx, events) = mpsc::channel::<Value>();
    std::thread::spawn(move || mpv::read_events(reader, tx));
    let mut t = Theater { process, writer, state: State::default(), names: HashMap::new(), asked: HashMap::new(), last: 1000, next: None, now: Default::default(), short: None, lost: None, looked: Instant::now(), run };
    if !device.is_empty() {
        // Before the first sound, or that would come from another one.
        t.device(device)?;
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            let e = events.recv_timeout(until.saturating_duration_since(Instant::now()))?;
            t.hear(&e)?;
            if e["request_id"].as_i64() == Some(DEVICES) {
                break;
            }
        }
    }
    std::thread::spawn(move || loop {
        let wait = if stage().as_ref().and_then(|s| s.theater.as_ref()).is_some_and(|t| t.lost.is_some()) { 200 } else { 5000 };
        let event = events.recv_timeout(Duration::from_millis(wait));
        let mut all = stage();
        let Some(s) = all.as_mut() else { return };
        let Some(t) = s.theater.as_mut().filter(|t| t.run == run) else { return };
        let alive = match event {
            Ok(e) => t.hear(&e).and_then(|_| t.again()).is_ok(),
            Err(mpsc::RecvTimeoutError::Timeout) => t.looked.elapsed() < FORGOTTEN && t.again().is_ok(),
            Err(_) => false,
        };
        if !alive || t.process.ended() {
            // The page sees that nothing plays any more, and says so.
            let gone = s.theater.take();
            s.place.on = false;
            drop(all);
            drop(gone);
            return;
        }
    });
    for (i, name) in WATCHED.iter().enumerate() {
        t.say(json!(["observe_property", i + 1, name]))?;
    }
    Ok(t)
}

/// Does what a page asks: `open`, `next`, `pause`, `seek`, `volume`, `rate`, `place` or `close`.
pub fn act(a: &Value) -> Result<()> {
    let text = |key: &str| a[key].as_str().unwrap_or_default();
    let number = |key: &str| a[key].as_f64().filter(|n| n.is_finite());
    if let Some(plugin) = plugin().filter(|_| !["place", "close"].contains(&text("op"))) {
        if text("op") == "open" { address(text("url"))? }
        return guest::act(&plugin, WINDOW.load(Ordering::Acquire), a);
    }
    match text("op") {
        "open" => {
            address(text("url"))?;
            if !ready() {
                return Err(if engine().is_empty() { "视频由系统解码" } else { "没有可用的 MPV" }.into());
            }
            let known = stage().as_mut().and_then(|s| {
                let gone = s.theater.as_mut().is_none_or(|t| t.process.ended());
                (gone).then(|| { s.runs += 1; s.theater = None; s.runs })
            });
            if let Some(run) = known {
                // Without the lock: it takes a moment, and others look meanwhile.
                let given = chosen_output();
                let new = start(run, &given)?;
                if let Some(s) = stage().as_mut().filter(|s| s.runs == run) { s.theater = Some(new) }
                // Chosen in between, when there was nobody yet to tell.
                let device = chosen_output();
                if device != given { with(|t| t.device(&device))? }
            }
            let mut all = stage();
            let t = all.as_mut().and_then(|s| s.theater.as_mut()).ok_or("视频已关闭")?;
            (t.looked, t.next) = (Instant::now(), None);
            t.names.clear();
            (t.now, t.lost) = ((text("name").to_owned(), text("url").to_owned()), None);
            t.set("volume", json!(mpv::volume(number("volume").unwrap_or(100.))))?;
            t.set("mute", json!(a["muted"] == true))?;
            t.set("speed", json!(number("rate").unwrap_or(1.).clamp(0.25, 4.)))?;
            t.set("start", json!(number("at").filter(|n| *n > 0.).map_or("none".into(), |n| n.to_string())))?;
            t.set("pause", json!(a["paused"] == true))?;
            t.state = State { size: t.state.size, ..Default::default() };
            t.load(text("name"), text("url"), "replace")
        }
        "next" => {
            let url = text("url");
            if !url.is_empty() { address(url)? }
            with(|t| {
                let wanted = (!url.is_empty()).then(|| (text("name").to_owned(), url.to_owned()));
                if t.next == wanted { return Ok(()) }
                if t.next.take().is_some() { t.say(json!(["playlist-clear"]))? }
                // While the line is gone it only waits: it goes into the list with this one.
                if let (Some((name, url)), None) = (&wanted, &t.lost) { t.load(name, url, "append")? }
                t.next = wanted;
                Ok(())
            })
        }
        "pause" => with(|t| t.set("pause", json!(a["on"] == true))),
        "seek" => { let to = number("to").ok_or("位置不对")?.max(0.); with(|t| { t.state.position = to; t.state.ended = false; if let Some(l) = &mut t.lost { l.at = to } t.say(json!(["seek", to, "absolute+exact"])) }) }
        "volume" => with(|t| { t.set("volume", json!(mpv::volume(number("volume").unwrap_or(100.))))?; t.set("mute", json!(a["muted"] == true)) }),
        "rate" => with(|t| t.set("speed", json!(number("rate").unwrap_or(1.).clamp(0.25, 4.)))),
        "place" => {
            let four = |key: &str| -> Vec<f64> { a[key].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|n| n.clamp(-1e5, 1e5)).collect() };
            let place = Place { at: four("at").try_into().unwrap_or_default(), seen: four("seen").try_into().unwrap_or_default(), on: a["on"] == true };
            if let Some(s) = stage().as_mut() { s.place = place }
            Ok(())
        }
        "close" => { close(); Ok(()) }
        _ => Err("不认识的操作".into()),
    }
}
fn with(run: impl FnOnce(&mut Theater) -> Result<()>) -> Result<()> {
    stage().as_mut().and_then(|s| s.theater.as_mut()).map_or(Err("视频没有在播放".into()), run)
}
/// What plays now, for a page that asks a few times a second.
pub fn state() -> Value {
    if let Some(plugin) = plugin() { return guest::state(&plugin, ready()) }
    let mut all = stage();
    let Some(t) = all.as_mut().and_then(|s| s.theater.as_mut()) else { return json!({ "engine": "mpv", "open": false, "ready": ready() }) };
    t.looked = Instant::now();
    for (id, name) in [(FRAME, "estimated-frame-number"), (DROPPED, "frame-drop-count")].into_iter().chain(SAME) {
        // The answer is there the next time.
        let _ = writeln!(t.writer, "{}", json!({ "command": ["get_property", name], "request_id": id }));
    }
    let s = &t.state;
    json!({
        "engine": "mpv", "open": true, "ready": true, "name": t.names.get(&s.entry), "loaded": s.loaded, "error": s.error,
        "position": s.position, "duration": s.duration, "paused": s.paused, "waiting": s.waiting || s.seeking || t.lost.is_some(), "ended": s.ended && s.loaded,
        "width": s.size.0, "height": s.size.1, "decoder": s.decoder, "codec": s.codec, "frame": s.frame, "dropped": s.dropped, "ahead": s.ahead,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_window_it_lent() {
        let _alone = guest::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let args = |a: &str| vec!["--idle".to_string(), a.into()];
        assert!(!is_lent(&args("--wid=0")));
        lend(2097159);
        assert!(is_lent(&args("--wid=2097159")) && is_lent(&args("2097159")) && !is_lent(&args("--wid=12097159")));
        lend(0);
    }
    #[test]
    fn opens_nothing_on_this_computer() {
        let _alone = guest::ALONE.lock().unwrap_or_else(|e| e.into_inner());
        for bad in ["", "C:/a.mp4", "file:///etc/passwd", "http://a.example/a.mp4", "https://a.example/a\nb", "av://lavfi:x", "https://"] {
            assert!(act(&json!({ "op": "open", "url": bad })).is_err(), "{bad}");
        }
        assert!(address("https://a.example/a.mp4?x=1").is_ok());
        assert!(act(&json!({ "op": "pause", "on": true })).is_err() && act(&json!({ "op": "run" })).is_err());
        act(&json!({ "op": "place", "at": [1, 2, 3, 4], "seen": [0, 4], "on": true })).unwrap();
        assert_eq!(place(), Place { at: [1., 2., 3., 4.], seen: [0., 4.], on: true });
        close();
        assert_eq!(state()["open"], false);
    }

    /// The internet through a slow line that is cut for some seconds. Needs MPV: LX_MPV_PATH, LX_VIDEO_OUTPUT=null and
    /// LX_CUT for the seconds, in a program of its own.
    #[test]
    #[ignore]
    fn goes_on_after_the_line_broke() {
        use std::{io::Read, net::{TcpListener, TcpStream}, sync::{atomic::AtomicBool, Arc}};
        let away: u64 = std::env::var("LX_CUT").unwrap().parse().unwrap();
        let cut = Arc::new(AtomicBool::new(false));
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        std::env::set_var("https_proxy", format!("http://{}", proxy.local_addr().unwrap()));
        let gone = cut.clone();
        std::thread::spawn(move || for c in proxy.incoming().flatten() {
            let gone = gone.clone();
            std::thread::spawn(move || {
                let mut c = c;
                let (mut head, mut one) = (Vec::new(), [0]);
                while !head.ends_with(b"\r\n\r\n") { if c.read(&mut one).unwrap_or(0) == 0 { return } head.push(one[0]) }
                let to = String::from_utf8_lossy(&head).split(' ').nth(1).unwrap_or_default().to_owned();
                if gone.load(Ordering::Relaxed) { return }
                let Ok(there) = TcpStream::connect(&to) else { return };
                let _ = c.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
                let (mut up, mut to_up) = (c.try_clone().unwrap(), there.try_clone().unwrap());
                std::thread::spawn(move || { let _ = std::io::copy(&mut up, &mut to_up); });
                let (mut there, mut b) = (there, [0; 32768]);
                while let Ok(n @ 1..) = there.read(&mut b) {
                    if gone.load(Ordering::Relaxed) || c.write_all(&b[..n]).is_err() { break }
                    std::thread::sleep(Duration::from_micros(n as u64 * 1_000_000 / 450_000));
                }
                let _ = (c.shutdown(std::net::Shutdown::Both), there.shutdown(std::net::Shutdown::Both));
            });
        });
        let clip = |name: &str| format!("https://repo.jellyfin.org/test-videos/SDR/HEVC%208bit/Test%20Jellyfin%201080p%20HEVC%208bit%203M.mp4?{name}");
        act(&json!({ "op": "open", "name": "one", "url": clip("one"), "volume": 0 })).unwrap();
        act(&json!({ "op": "next", "name": "two", "url": clip("two") })).unwrap();
        let begun = Instant::now();
        let (mut off, mut broke, mut on) = (None::<Instant>, 0., None::<f64>);
        while begun.elapsed() < Duration::from_secs(100) {
            std::thread::sleep(Duration::from_millis(250));
            let s = state();
            let at = s["position"].as_f64().unwrap_or_default();
            if begun.elapsed().as_millis() % 2000 < 250 { println!("{:.1} {} {at:.1} of {} waiting {} error {} ahead {}", begun.elapsed().as_secs_f64(), s["name"], s["duration"], s["waiting"], s["error"], s["ahead"]) }
            match off {
                None if at > 4. => { cut.store(true, Ordering::Relaxed); off = Some(Instant::now()) }
                Some(t) if t.elapsed().as_secs() >= away => cut.store(false, Ordering::Relaxed),
                Some(_) if s["waiting"] == true => broke = at,
                _ => {}
            }
            if away > 25 && s["error"] == "network" {
                assert!(broke > 4. && (at - broke).abs() < 1. && s["name"] == "one", "{at} {broke}");
                return close();
            }
            assert_eq!(s["error"], "");
            if off.is_none() || broke == 0. { continue }
            if on.is_none() && s["waiting"] == false && !cut.load(Ordering::Relaxed) && at != broke { assert!((at - broke).abs() < 2., "{at} {broke}"); on = Some(at) }
            if s["name"] == "two" && at > 0.5 { assert!(on.is_some(), "it went on to the next one"); return close() }
        }
        panic!("too long: {}", state());
    }
}
