//! Playback engines that plugins bring. The player tells them what to do, they tell where they are.
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

type Send = Arc<dyn Fn(Value) + std::marker::Send + Sync>;
#[derive(Default)]
struct Engines {
    /// By the plugin, with a number of its own for each time it was started.
    there: HashMap<String, (u64, Send)>,
    runs: u64,
    /// What they said and nobody has read yet.
    news: HashMap<String, Vec<Value>>,
}
static ENGINES: Mutex<Option<Engines>> = Mutex::new(None);
fn with<T>(run: impl FnOnce(&mut Engines) -> T) -> T {
    let mut all: MutexGuard<Option<Engines>> = ENGINES.lock().unwrap_or_else(|e| e.into_inner());
    run(all.get_or_insert_default())
}
pub fn add(plugin: &str, send: Send) {
    with(|e| {
        e.runs += 1;
        e.there.insert(plugin.into(), (e.runs, send));
        e.news.remove(plugin);
    });
}
pub fn withdraw(plugin: &str) {
    with(|e| {
        e.there.remove(plugin);
        e.news.remove(plugin);
    });
}
pub fn is_there(plugin: &str) -> bool {
    with(|e| e.there.contains_key(plugin))
}
/// Which start of the plugin runs now. One that was started again knows nothing of what plays.
pub fn run_of(plugin: &str) -> Option<u64> {
    with(|e| e.there.get(plugin).map(|(run, _)| *run))
}
/// A plugin that was just chosen needs a moment.
pub fn wait(plugin: &str) -> bool {
    let end = Instant::now() + Duration::from_secs(6);
    while !is_there(plugin) {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    true
}
pub fn tell(plugin: &str, what: Value) {
    if let Some(send) = with(|e| e.there.get(plugin).map(|(_, send)| send.clone())) {
        send(what);
    }
}
pub fn say(plugin: &str, report: Value) {
    with(|e| {
        if e.there.contains_key(plugin) {
            let news = e.news.entry(plugin.into()).or_default();
            // Nothing plays: nobody reads them.
            if news.len() < 1000 {
                news.push(report);
            }
        }
    });
}
pub fn news(plugin: &str) -> Vec<Value> {
    with(|e| e.news.get_mut(plugin).map(std::mem::take).unwrap_or_default())
}
