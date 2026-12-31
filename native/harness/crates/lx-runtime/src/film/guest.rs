//! A video engine that a plugin brings. It gets the same orders as MPV and draws into the same window with a
//! program of its own; what it tells with `lx.playing` becomes the state that pages look at.
use super::FORGOTTEN;
use crate::{foreign, Result};
use serde_json::{json, Value};
use std::{
    sync::{atomic::{AtomicU64, Ordering}, Mutex, MutexGuard},
    time::Instant,
};

struct Guest {
    plugin: String,
    /// The start of it that was told to play.
    run: Option<u64>,
    /// What it says about the video before does not count.
    turn: u64,
    name: String,
    begun: bool,
    position: f64,
    heard: Instant,
    duration: f64,
    speed: f64,
    paused: bool,
    waiting: bool,
    ended: bool,
    size: (u64, u64),
    error: String,
    looked: Instant,
    /// Where it was sent to, and when. What it told before it heard of that is still on its way.
    sent: Option<(f64, Instant)>,
}
const LATE: std::time::Duration = std::time::Duration::from_millis(1500);
static GUEST: Mutex<Option<Guest>> = Mutex::new(None);
static TURN: AtomicU64 = AtomicU64::new(1);
fn guest() -> MutexGuard<'static, Option<Guest>> {
    GUEST.lock().unwrap_or_else(|e| e.into_inner())
}
impl Drop for Guest {
    fn drop(&mut self) {
        self.tell("stop", Value::Null);
    }
}
impl Guest {
    fn tell(&self, op: &str, value: Value) {
        foreign::tell(&self.plugin, json!({ "op": op, "turn": self.turn, "value": value }));
    }
    fn position(&self) -> f64 {
        let since = if self.begun && !self.paused && !self.waiting && !self.ended { self.heard.elapsed().as_secs_f64() * self.speed } else { 0. };
        let at = self.position + since;
        if self.duration > 0. { at.min(self.duration) } else { at }
    }
    fn at(&mut self, position: f64) {
        (self.position, self.heard) = (position, Instant::now());
    }
    fn hear(&mut self) {
        for report in foreign::news(&self.plugin) {
            if report["turn"] != self.turn {
                continue;
            }
            if let Some(why) = report["error"].as_str().filter(|_| self.error.is_empty()) {
                self.error = why.chars().take(200).collect();
                if self.error.is_empty() { self.error = "视频引擎插件出错了".into() }
            }
            if report["deaf"] == true {
                super::unrouted(&super::chosen_output());
            }
            let number = |name: &str| report[name].as_f64().filter(|n| n.is_finite() && *n >= 0.);
            if let Some(length) = number("duration") {
                self.duration = length;
            }
            // A program tells that it is not paused long before it has something to show.
            self.begun |= number("position").is_some();
            let told = number("position").filter(|at| match self.sent {
                Some((to, since)) if (at - to).abs() > 3. && since.elapsed() < LATE => false,
                _ => true,
            });
            if told.is_some() { self.sent = None }
            let position = told.unwrap_or_else(|| self.position());
            self.at(position);
            for (name, is) in [("paused", &mut self.paused), ("waiting", &mut self.waiting), ("ended", &mut self.ended)] {
                if let Some(on) = report[name].as_bool() { *is = on }
            }
            if let (Some(w), Some(h)) = (number("width"), number("height")) {
                self.size = (w as u64, h as u64);
            }
        }
    }
}

/// The sound of videos goes to another device from now on.
pub fn output(device: &str) {
    if let Some(g) = guest().as_ref() {
        g.tell("device", json!(device));
    }
}
pub fn close() {
    drop(guest().take());
}
pub fn act(plugin: &str, window: isize, a: &Value) -> Result<()> {
    let number = |key: &str| a[key].as_f64().filter(|n| n.is_finite());
    let volume = || if a["muted"] == true { 0. } else { number("volume").unwrap_or(100.).clamp(0., 100.) };
    let speed = || number("rate").unwrap_or(1.).clamp(0.25, 4.);
    if a["op"] == "open" {
        if !foreign::wait(plugin) {
            return Err("视频引擎插件没有启动".into());
        }
        let turn = TURN.fetch_add(1, Ordering::Relaxed);
        let (at, paused) = (number("at").unwrap_or_default().max(0.), a["paused"] == true);
        // The program goes on with the next one: only another plugin or the end of the page stops it.
        let mut now = guest();
        if let Some(mut old) = now.take().filter(|g| g.plugin == plugin) {
            old.plugin.clear();
        }
        foreign::news(plugin);
        *now = Some(Guest { plugin: plugin.into(), run: foreign::run_of(plugin), turn, name: a["name"].as_str().unwrap_or_default().into(), begun: false, position: at, heard: Instant::now(), duration: 0., speed: speed(), paused, waiting: false, ended: false, size: (0, 0), error: String::new(), looked: Instant::now(), sent: None });
        drop(now);
        foreign::tell(plugin, json!({ "op": "load", "turn": turn, "url": a["url"], "position": at, "paused": paused, "volume": volume(), "speed": speed(), "device": super::chosen_output(), "window": window, "system": std::env::consts::OS }));
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let mut now = guest();
            let Some(g) = now.as_ref().filter(|g| g.turn == turn) else { return };
            if g.looked.elapsed() > FORGOTTEN {
                drop(now.take());
                return;
            }
        });
        return Ok(());
    }
    let mut now = guest();
    let g = now.as_mut().ok_or("视频没有在播放")?;
    g.at(g.position());
    match a["op"].as_str().unwrap_or_default() {
        // It has no list. The page opens the next one when this one has ended.
        "next" => {}
        "pause" => {
            g.paused = a["on"] == true;
            g.tell("pause", json!(g.paused));
        }
        "seek" => {
            let to = number("to").ok_or("位置不对")?.max(0.);
            g.at(to);
            g.sent = Some((to, Instant::now()));
            g.ended = false;
            g.tell("seek", json!(to));
        }
        "volume" => g.tell("volume", json!(volume())),
        "rate" => {
            g.speed = speed();
            g.tell("speed", json!(g.speed));
        }
        _ => return Err("不认识的操作".into()),
    }
    Ok(())
}
pub fn state(plugin: &str, ready: bool) -> Value {
    let mut now = guest();
    let Some(g) = now.as_mut().filter(|g| g.run.is_some() && g.run == foreign::run_of(plugin)) else { return json!({ "engine": plugin, "open": false, "ready": ready }) };
    g.looked = Instant::now();
    g.hear();
    // One that does not know the size has a picture all the same.
    let size = if g.size.0 > 0 { g.size } else if g.begun { (16, 9) } else { (0, 0) };
    json!({
        "engine": plugin, "open": true, "ready": ready, "name": g.name, "loaded": g.begun, "error": if g.error.is_empty() { "" } else { "decode" }, "message": g.error,
        "position": g.position(), "duration": g.duration, "paused": g.paused, "waiting": g.waiting, "ended": g.ended,
        "width": size.0, "height": size.1, "decoder": "plugin", "codec": "", "frame": 0, "dropped": 0, "ahead": 0,
    })
}
pub fn showing() -> bool {
    guest().as_ref().is_some_and(|g| g.begun || g.size.0 > 0)
}

/// There is one stage for the whole program, so tests that open or close it take turns.
#[cfg(test)]
pub static ALONE: Mutex<()> = Mutex::new(());
#[test]
fn a_plugin_plays() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    use std::sync::Arc;
    static SAID: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    let ops = || std::mem::take(&mut *SAID.lock().unwrap());
    let me = "user.video-engine.test";
    foreign::add(me, Arc::new(|v| SAID.lock().unwrap().push(v)));
    let open = |name: &str| act(me, 77, &json!({ "op": "open", "name": name, "url": "https://a.example/1.mp4", "at": 3, "volume": 40, "rate": 2 })).unwrap();
    open("one");
    let load = ops().remove(0);
    assert!(load["op"] == "load" && load["window"] == 77 && load["position"] == 3. && load["volume"] == 40. && load["speed"] == 2. && load["system"] == std::env::consts::OS);
    assert_eq!(state(me, true)["width"], 0);
    foreign::say(me, json!({ "turn": 0, "error": "old" }));
    foreign::say(me, json!({ "turn": load["turn"], "paused": false }));
    std::thread::sleep(std::time::Duration::from_millis(30));
    let s = state(me, true);
    assert!(s["width"] == 0 && s["position"] == 3. && s["loaded"] == false, "nothing is there yet: {s}");
    foreign::say(me, json!({ "turn": load["turn"], "position": 5, "duration": 60, "paused": false }));
    let s = state(me, true);
    assert!(s["position"].as_f64().unwrap() >= 5. && s["duration"] == 60. && s["error"] == "" && s["width"] == 16 && s["name"] == "one", "{s}");
    act(me, 77, &json!({ "op": "seek", "to": 20 })).unwrap();
    act(me, 77, &json!({ "op": "volume", "volume": 50, "muted": true })).unwrap();
    act(me, 77, &json!({ "op": "pause", "on": true })).unwrap();
    // It had told where it was before it heard of the new place.
    let at = |position: f64| {
        foreign::say(me, json!({ "turn": load["turn"], "position": position }));
        state(me, true)["position"].as_f64().unwrap()
    };
    assert!((20. ..21.).contains(&at(5.2)) && (20. ..21.).contains(&at(20.1)));
    // Later it is right about where it is.
    assert_eq!(at(33.), 33.);
    let said = ops();
    assert_eq!(said.iter().map(|o| o["op"].as_str().unwrap()).collect::<Vec<_>>(), ["seek", "volume", "pause"]);
    assert_eq!(said[1]["value"], 0.);
    // Another one takes its place without a stop between them.
    open("two");
    let said = ops();
    assert!(said.len() == 1 && said[0]["turn"] != load["turn"]);
    foreign::say(me, json!({ "turn": said[0]["turn"], "error": "打不开" }));
    let s = state(me, true);
    assert!(s["message"] == "打不开" && s["error"] == "decode");
    // Started again it knows nothing of the video, so the page opens it once more.
    foreign::add(me, Arc::new(|v| SAID.lock().unwrap().push(v)));
    assert_eq!(state(me, true)["open"], false);
    open("three");
    assert!(state(me, true)["open"] == true && ops().last().unwrap()["op"] == "load");
    close();
    assert_eq!(ops()[0]["op"], "stop");
    foreign::withdraw(me);
    assert_eq!(state(me, false)["open"], false);
}
