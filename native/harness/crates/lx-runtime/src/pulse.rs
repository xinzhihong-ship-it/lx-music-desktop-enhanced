//! Wakes whoever drives the runtime. Workers call `wake` when they have something to deliver, so
//! that nobody has to poll often. Playback goes on this way without a window or a browser.
use std::sync::{Condvar, Mutex};
use std::time::Duration;

static COUNT: Mutex<u64> = Mutex::new(0);
static SIGNAL: Condvar = Condvar::new();

pub fn wake() {
    *COUNT.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    SIGNAL.notify_all();
}
/// Returns at the next `wake` after the one counted in `seen`, or after `limit`.
pub fn wait(seen: &mut u64, limit: Duration) {
    let count = COUNT.lock().unwrap_or_else(|e| e.into_inner());
    let count = SIGNAL.wait_timeout_while(count, limit, |n| *n == *seen).unwrap_or_else(|e| e.into_inner()).0;
    *seen = *count;
}
