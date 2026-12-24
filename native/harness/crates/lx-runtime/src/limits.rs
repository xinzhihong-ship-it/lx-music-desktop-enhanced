//! Limits the user may change in the file of the plugin they belong to.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

pub struct Limit {
    pub key: &'static str,
    pub usual: u64,
    pub least: u64,
    pub most: u64,
    now: AtomicU64,
}
impl Limit {
    const fn new(key: &'static str, usual: u64, least: u64, most: u64) -> Self {
        Self { key, usual, least, most, now: AtomicU64::new(usual) }
    }
    pub fn get(&self) -> u64 {
        self.now.load(Relaxed)
    }
    pub fn set(&self, value: u64) {
        self.now.store(value.clamp(self.least, self.most), Relaxed);
    }
    pub fn seconds(&self) -> Duration {
        Duration::from_secs(self.get())
    }
}

/// The largest file that is fetched for a song.
pub static FILE_MB: Limit = Limit::new("max_file_mb", 512, 16, 4096);
/// How long the recogniser listens. Its fingerprint takes no more than twelve seconds.
pub static LISTEN: Limit = Limit::new("seconds", 12, 5, 12);
/// Custom sources: memory of each, how long an answer may take, and how long an idle one stays.
pub static SCRIPT_MB: Limit = Limit::new("memory_cap_mb", 192, 32, 1024);
pub static SCRIPT_ANSWER: Limit = Limit::new("timeout_seconds", 20, 5, 120);
pub static SCRIPT_IDLE: Limit = Limit::new("idle_seconds", 120, 10, 3600);
/// How old the popular searches may be.
pub static HOT_MINUTES: Limit = Limit::new("refresh_minutes", 30, 5, 1440);

pub static ALL: [&Limit; 6] = [&FILE_MB, &LISTEN, &SCRIPT_MB, &SCRIPT_ANSWER, &SCRIPT_IDLE, &HOT_MINUTES];

#[test]
fn a_limit_stays_within_its_bounds() {
    let l = Limit::new("x", 5, 2, 9);
    assert_eq!(l.get(), 5);
    l.set(1);
    assert_eq!(l.get(), 2);
    l.set(99);
    assert_eq!(l.get(), 9);
}
