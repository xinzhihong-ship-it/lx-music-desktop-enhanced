//! What the player sends to the device, for recordings where the system does not give a program its own
//! sound: Linux and phones. Everything that plays goes through `Tee`, which costs nothing while nobody records.
use crate::record::Feed;
use rodio::{mixer::MixerSource, Source};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

/// Recordings are made with this, whatever the device wants.
pub(crate) const RATE: u32 = 48000;
pub(crate) const CHANNELS: usize = 2;
/// Frames that are handed over together.
const BLOCK: usize = 480;
/// A device takes several blocks at once. Further away from the clock than this it has rested.
const APART: f64 = 0.25;

static WANTED: AtomicBool = AtomicBool::new(false);
static FEED: Mutex<Option<Arc<Mutex<Feed>>>> = Mutex::new(None);
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hands over what plays until it is dropped.
pub(crate) struct Tap;
impl Tap {
    pub fn start(feed: Arc<Mutex<Feed>>) -> Self {
        hold(&feed).ready(RATE, CHANNELS);
        *hold(&FEED) = Some(feed);
        WANTED.store(true, Ordering::Release);
        Self
    }
}
impl Drop for Tap {
    fn drop(&mut self) {
        WANTED.store(false, Ordering::Release);
        *hold(&FEED) = None;
    }
}

pub(crate) struct Tee {
    source: MixerSource,
    channels: usize,
    rate: u32,
    /// Which channel comes next.
    turn: usize,
    frame: [f32; CHANNELS],
    last: [f32; CHANNELS],
    /// Where the next frame of the recording lies between the last two of the device.
    place: f64,
    block: Vec<f32>,
    /// When the recording began, and how many frames there have been since.
    clock: Option<(Instant, u64)>,
}
impl Tee {
    pub fn new(source: MixerSource) -> Self {
        let (channels, rate) = (usize::from(source.channels()).max(1), source.sample_rate().max(1));
        Self { source, channels, rate, turn: 0, frame: [0.; 2], last: [0.; 2], place: 0., block: Vec::with_capacity(BLOCK * CHANNELS + 64), clock: None }
    }
    fn keep(&mut self, v: f32) {
        // Of more than two loudspeakers the front ones.
        if self.turn < CHANNELS {
            self.frame[self.turn] = v;
        }
        self.turn += 1;
        if self.turn < self.channels {
            return;
        }
        self.turn = 0;
        if self.channels == 1 {
            self.frame[1] = self.frame[0];
        }
        let step = f64::from(self.rate) / f64::from(RATE);
        while self.place < 1. {
            for (a, b) in self.last.iter().zip(&self.frame) {
                self.block.push(a + (b - a) * self.place as f32);
            }
            self.place += step;
        }
        self.place -= 1.;
        self.last = self.frame;
        if self.block.len() >= BLOCK * CHANNELS {
            self.give();
        }
    }
    fn give(&mut self) {
        let now = Instant::now();
        let (start, frames) = self.clock.unwrap_or((now, 0));
        let at = start + Duration::from_secs_f64(frames as f64 / f64::from(RATE));
        let off = at.checked_duration_since(now).unwrap_or_else(|| now.duration_since(at)).as_secs_f64();
        let ((start, frames), at) = if off > APART { ((now, 0), now) } else { ((start, frames), at) };
        self.clock = Some((start, frames + (self.block.len() / CHANNELS) as u64));
        if let Some(feed) = hold(&FEED).as_ref() {
            hold(feed).push(at, &self.block);
        }
        self.block.clear();
    }
}
impl Iterator for Tee {
    type Item = f32;
    #[inline]
    fn next(&mut self) -> Option<f32> {
        // Without a song the mixer says that it is over, but the next one comes.
        let v = self.source.next().unwrap_or(0.);
        // Begins and ends with a whole frame.
        if WANTED.load(Ordering::Relaxed) || self.clock.is_some() && self.turn > 0 {
            self.clock.get_or_insert_with(|| (Instant::now(), 0));
            self.keep(v);
        } else if self.clock.take().is_some() {
            self.block.clear();
        }
        Some(v)
    }
}
impl Source for Tee {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.source.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.source.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::source::SineWave;

    /// Plays in pieces like a device and gives how loud the recording is and how long.
    fn record(rate: u32, channels: u16) -> (f32, f64) {
        let (mixer, source) = rodio::mixer::mixer(channels, rate);
        let mut tee = Tee::new(source);
        assert_eq!(tee.next(), Some(0.), "goes on without a song");
        (1..channels).for_each(|_| assert_eq!(tee.next(), Some(0.)));
        mixer.add(SineWave::new(440.).amplify(0.5));
        let feed = Arc::new(Mutex::new(Feed::new(Duration::ZERO)));
        hold(&feed).begin(Instant::now());
        let tap = Tap::start(feed.clone());
        let piece = rate as usize / 50 * usize::from(channels);
        let start = Instant::now();
        for i in 1..=30u32 {
            tee.by_ref().take(piece).for_each(drop);
            std::thread::sleep((Duration::from_millis(20) * i).saturating_sub(start.elapsed()));
        }
        drop(tap);
        tee.by_ref().take(piece).for_each(drop);
        let heard = hold(&feed).heard();
        heard
    }
    #[test]
    fn hears_what_plays() {
        for (rate, channels) in [(48000, 2), (44100, 2), (16000, 1), (48000, 6)] {
            let (peak, seconds) = record(rate, channels);
            assert!((0.45..0.55).contains(&peak), "{rate} Hz, {channels}: {peak}");
            assert!((0.55..0.65).contains(&seconds), "{rate} Hz, {channels}: {seconds} s");
        }
    }
}
