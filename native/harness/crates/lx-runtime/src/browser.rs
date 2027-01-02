//! Sound that a browser plays. The player offers the bytes of its song here and follows what the
//! page reports about its place in it.
use crate::{convert, player::AudioFile, transfer, Result};
use std::{
    fs::File,
    io::{Read, Seek},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

/// What a page says about the song it plays.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub sound: u64,
    /// The play/pause decision that this page observed. Zero on older pages.
    pub intent: u64,
    /// The last jump it made.
    pub jump: u32,
    pub position: f64,
    /// Zero while it does not know.
    pub duration: f64,
    pub sounding: bool,
    pub ended: bool,
    /// It cannot read the song.
    pub failed: bool,
}
/// What pages have to do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Task {
    /// Changes with every song. Zero while there is none.
    pub sound: u64,
    /// Changes when the player pauses or resumes, without changing the stream.
    pub intent: u64,
    /// Grows whenever they have to go to the position of the player.
    pub jump: u32,
    /// A page is playing it.
    pub heard: bool,
}

pub trait Bytes: Read + Seek + Send {}
impl<T: Read + Seek + Send> Bytes for T {}
pub struct Sound {
    pub bytes: Box<dyn Bytes>,
    pub length: u64,
    pub mime: &'static str,
}

/// A file that goes away with the last one who uses it.
struct Passing(PathBuf);
impl Drop for Passing {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
#[derive(Clone)]
struct Offer {
    sound: u64,
    file: Arc<AudioFile>,
    /// Browsers know fewer formats than this program. Then they get plain samples.
    samples: Option<Arc<Mutex<Option<Passing>>>>,
}
static OFFER: Mutex<Option<Offer>> = Mutex::new(None);

pub(crate) fn offer(sound: u64, file: &Arc<AudioFile>, samples: bool) {
    *OFFER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Offer { sound, file: file.clone(), samples: samples.then(Default::default) });
}
pub(crate) fn withdraw(sound: u64) {
    let mut offer = OFFER.lock().unwrap_or_else(|e| e.into_inner());
    if offer.as_ref().is_some_and(|o| o.sound == sound) {
        *offer = None;
    }
}
/// The song with this number, as long as it plays. Opening it may take a while.
pub fn find(sound: u64) -> Option<impl FnOnce() -> Result<Sound> + Send> {
    let offer = OFFER.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|o| o.sound == sound)?;
    Some(move || match &offer.samples {
        Some(place) => samples(&offer, place),
        None => offer.file.bytes(),
    })
}
fn samples(offer: &Offer, place: &Mutex<Option<Passing>>) -> Result<Sound> {
    // One page asks for several parts, the work is done once.
    let mut place = place.lock().unwrap_or_else(|e| e.into_inner());
    if place.is_none() {
        let wanted = || find(offer.sound).is_some();
        let from = loop {
            match offer.file.whole() {
                Some(path) => break path,
                None if wanted() => std::thread::sleep(Duration::from_millis(100)),
                None => return Err("已经换了一首歌".into()),
            }
        };
        let to = Passing(std::env::temp_dir().join(format!("lx-browser-{}-{}.wav", std::process::id(), offer.sound)));
        convert::run(&from, &to.0, convert::Format::Wav, &mut |_| wanted())?;
        *place = Some(to);
    }
    let file = File::open(&place.as_ref().ok_or("没有可播放的音频")?.0)?;
    Ok(Sound { length: file.metadata()?.len(), bytes: Box::new(file), mime: "audio/wav" })
}
pub(crate) fn mime(path: &Path) -> &'static str {
    let ending = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    match (ending.as_str(), transfer::kind(path)) {
        ("aac", _) => "audio/aac",
        ("opus", _) | (_, Some("ogg")) => "audio/ogg",
        ("webm" | "weba" | "mka", _) => "audio/webm",
        (_, Some("wav")) => "audio/wav",
        (_, Some("flac")) => "audio/flac",
        (_, Some("m4a")) => "audio/mp4",
        (_, Some("mp3")) => "audio/mpeg",
        _ => "application/octet-stream",
    }
}
