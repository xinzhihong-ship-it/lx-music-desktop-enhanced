//! Songs with a picture. MPV draws into a window the desktop shell lends.
use crate::{bili, library::{Song, Source}, Result};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
};

/// `player.video` qualities of the original, best first. Empty stands for "auto".
pub const QUALITIES: [&str; 9] = ["8K", "4K", "1080p60", "1080p+", "1080p", "720p60", "720p", "480p", "360p"];

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SHOWN: AtomicBool = AtomicBool::new(false);

/// The window for the picture, 0 when it goes away.
pub fn lend(window: isize) {
    WINDOW.store(window, Ordering::Release);
}
/// A picture nobody sees is not decoded. The sound goes on.
pub fn show(on: bool) {
    SHOWN.store(on, Ordering::Release);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Screen {
    Window(isize),
    /// Decode without showing, for tests on computers without a desktop.
    Nowhere,
}
pub(crate) fn screen() -> Option<Screen> {
    if std::env::var("LX_VIDEO_OUTPUT").is_ok_and(|v| v == "null") {
        return Some(Screen::Nowhere);
    }
    match WINDOW.load(Ordering::Acquire) {
        0 => None,
        window => Some(Screen::Window(window)),
    }
}
/// This process can show pictures.
pub fn ready() -> bool {
    screen().is_some()
}
pub(crate) fn wanted() -> bool {
    SHOWN.load(Ordering::Acquire) || screen() == Some(Screen::Nowhere)
}

/// Video files by their name.
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["mp4", "m4v", "mkv", "webm", "mov", "avi", "flv", "ts"].iter().any(|v| e.eq_ignore_ascii_case(v)))
}

enum Kind {
    Bili,
    File(PathBuf),
    Link(String),
}
fn kind(song: &Song) -> Option<Kind> {
    if song.is_local() {
        return song.local_path().ok().filter(|p| is_video(p)).map(Kind::File);
    }
    if let Source::Online(v) = &song.source {
        if v["source"] == "https" {
            let url = v["meta"]["url"].as_str().or(v["url"].as_str())?;
            let path = url.split(['?', '#']).next()?;
            return is_video(Path::new(path)).then(|| Kind::Link(url.into()));
        }
    }
    (song.info().ok()?["source"] == "bili").then_some(Kind::Bili)
}
pub fn available(song: &Song) -> bool {
    kind(song).is_some()
}

/// Where the picture and the sound come from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Stream {
    pub picture: String,
    pub sound: Option<String>,
    /// Empty when there is nothing to choose.
    pub quality: String,
    pub qualities: Vec<String>,
}
/// Asks the network for a video of a platform.
pub(crate) fn find(song: &Song, quality: &str) -> Result<Stream> {
    match kind(song).ok_or("这首歌没有视频")? {
        Kind::File(path) => Ok(Stream { picture: plain(&path.canonicalize()?), ..Default::default() }),
        Kind::Link(url) => Ok(Stream { picture: url, ..Default::default() }),
        Kind::Bili => {
            let v = bili::video(song, quality)?;
            Ok(Stream { picture: v.video, sound: v.audio, quality: v.quality, qualities: v.qualities })
        }
    }
}
/// Without the prefix Windows adds, which MPV takes for a protocol in some places.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.into(),
        _ => text.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn knows_songs_with_a_picture() {
        let online = |source: &str, meta| Song::from_info(json!({"id":"1","name":"a","source":source,"meta":meta})).unwrap();
        assert!(available(&online("bili", json!({}))));
        assert!(!available(&online("wy", json!({}))));
        assert!(available(&Song::from_file("a/b.MKV".into())));
        assert!(!available(&Song::from_file("a/b.flac".into())));
        assert_eq!(plain(Path::new(r"\\?\D:\a.mp4")), r"D:\a.mp4");
    }
}
