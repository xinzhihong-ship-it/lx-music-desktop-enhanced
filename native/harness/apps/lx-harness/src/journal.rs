//! Why the program started and ended, in `lx-harness.log` beside the library. Nothing about songs.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MOST: u64 = 256 * 1024;

fn path() -> Option<PathBuf> {
    Some(lx_runtime::store::path().ok()?.parent()?.join("lx-harness.log"))
}
pub fn note(what: &str) {
    if let Some(path) = path() {
        let _ = add(&path, what);
    }
}
fn add(path: &Path, what: &str) -> std::io::Result<()> {
    if fs::metadata(path).is_ok_and(|m| m.len() > MOST) {
        fs::rename(path, path.with_extension("old.log"))?;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    writeln!(OpenOptions::new().create(true).append(true).open(path)?, "{} [{}] {what}", utc(now), std::process::id())
}
/// Errors in the program itself leave a line too, also where nobody sees the terminal.
pub fn catch_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        note(&format!("程序错误（线程 {}）: {info}", thread.name().unwrap_or("?")).replace('\n', " "));
        usual(info);
    }));
}
/// `2026-12-23 03:07:57 UTC`
fn utc(seconds: u64) -> String {
    let (days, s) = ((seconds / 86400) as i64, seconds % 86400);
    // Days since 0000-03-01, in the calendar whose year begins in March.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(super::utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(super::utc(1_735_689_599), "2024-12-31 23:59:59 UTC");
    }
}
