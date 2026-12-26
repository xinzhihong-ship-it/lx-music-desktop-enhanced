//! What the player sends to the device, for recordings where the system does not give a program its own
//! sound: Linux and phones. Everything that plays goes through `Tee`, which costs nothing while nobody records.
use crate::{convert::Rates, record::Feed};
use rodio::{mixer::MixerSource, Source};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

pub(crate) const CHANNELS: usize = 2;
/// Hundredths of a second that are handed over together.
const BLOCK: u32 = 1;
/// A device takes several blocks at once. Further away from the clock than this it has rested.
const APART: f64 = 0.25;
/// No device counts seconds like the clock of the system. With every block the time of the sound comes this part
/// closer to it, so that the two never get as far from each other as after a rest, which would put silence into the
/// middle of a song. The sound itself stays as it is.
const FOLLOW: f64 = 0.01;

/// How many frames the device gets in a second. A recording has the same, so that no sample changes; only when the
/// user takes another device meanwhile it has to be turned into that.
static RATE: AtomicU32 = AtomicU32::new(48000);
static WANTED: AtomicBool = AtomicBool::new(false);
static FEED: Mutex<Option<(Arc<Mutex<Feed>>, u32)>> = Mutex::new(None);
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hands over what plays until it is dropped.
pub(crate) struct Tap;
impl Tap {
    pub fn start(feed: Arc<Mutex<Feed>>) -> Self {
        let rate = RATE.load(Ordering::Relaxed);
        hold(&feed).ready(rate, CHANNELS);
        *hold(&FEED) = Some((feed, rate));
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
    block: Vec<f32>,
    other: Option<Rates>,
    /// When the recording began, and how many frames there have been since.
    clock: Option<(Instant, u64)>,
}
impl Tee {
    pub fn new(source: MixerSource) -> Self {
        let (channels, rate) = (usize::from(source.channels()).max(1), source.sample_rate().max(1));
        RATE.store(rate, Ordering::Relaxed);
        Self { source, channels, rate, turn: 0, frame: [0.; 2], block: Vec::new(), other: None, clock: None }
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
        self.block.extend(self.frame);
        if self.block.len() >= (self.rate * BLOCK / 100) as usize * CHANNELS {
            self.give();
        }
    }
    fn give(&mut self) {
        match hold(&FEED).as_ref() {
            Some((feed, rate)) => self.hand(feed, *rate),
            None => self.block.clear(),
        }
    }
    fn hand(&mut self, feed: &Mutex<Feed>, rate: u32) {
        let now = Instant::now();
        let (start, frames) = self.clock.unwrap_or((now, 0));
        let at = start + Duration::from_secs_f64(frames as f64 / f64::from(self.rate));
        let early = at.saturating_duration_since(now);
        let late = now.saturating_duration_since(at);
        let (start, frames, at) = if (early + late).as_secs_f64() > APART {
            (now, 0, now)
        } else {
            let (back, on) = (early.mul_f64(FOLLOW), late.mul_f64(FOLLOW));
            (start.checked_sub(back).unwrap_or(start) + on, frames, at.checked_sub(back).unwrap_or(at) + on)
        };
        self.clock = Some((start, frames + (self.block.len() / CHANNELS) as u64));
        if rate == self.rate {
            hold(feed).push(at, &self.block);
        } else {
            let mut turned = vec![];
            self.other.get_or_insert_with(|| Rates::new(self.rate, rate, CHANNELS)).push(&self.block, false, &mut turned);
            hold(feed).push(at, &turned);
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
            self.other = None;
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
    fn record(rate: u32, channels: u16, other: bool) -> (f32, f64) {
        let (mixer, source) = rodio::mixer::mixer(channels, rate);
        let mut tee = Tee::new(source);
        assert_eq!(tee.next(), Some(0.), "goes on without a song");
        (1..channels).for_each(|_| assert_eq!(tee.next(), Some(0.)));
        mixer.add(SineWave::new(440.).amplify(0.5));
        let feed = Arc::new(Mutex::new(Feed::new(Duration::ZERO)));
        hold(&feed).begin(Instant::now());
        if other {
            RATE.store(48000, Ordering::Relaxed);
        }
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
    fn a_device_that_counts_slowly_gives_no_holes() {
        let (mixer, source) = rodio::mixer::mixer(2, 44100);
        let mut tee = Tee::new(source);
        mixer.add(SineWave::new(440.).amplify(0.5));
        let feed = Arc::new(Mutex::new(Feed::new(Duration::ZERO)));
        let start = Instant::now();
        hold(&feed).begin(start);
        // Not `start`: the other test may change the rate that all share.
        hold(&feed).ready(44100, CHANNELS);
        tee.clock = Some((start, 0));
        for i in 1..=100u32 {
            for _ in 0..882 * 2 {
                let v = tee.source.next().unwrap_or(0.);
                tee.turn += 1;
                tee.frame[tee.turn - 1] = v;
                if tee.turn == 2 {
                    tee.turn = 0;
                    tee.block.extend(tee.frame);
                }
            }
            tee.hand(&feed, 44100);
            // A sixth slower than it says.
            std::thread::sleep((Duration::from_micros(23500) * i).saturating_sub(start.elapsed()));
        }
        let (_, seconds) = hold(&feed).heard();
        assert!((seconds - 2.).abs() < 0.01, "{seconds} s, silence has been put in");
    }
    #[test]
    fn hears_what_plays() {
        for (rate, channels, other) in [(48000, 2, false), (44100, 2, false), (44100, 2, true), (16000, 1, false), (48000, 6, false)] {
            let (peak, seconds) = record(rate, channels, other);
            assert!((0.45..0.55).contains(&peak), "{rate} Hz, {channels}: {peak}");
            assert!((0.55..0.65).contains(&seconds), "{rate} Hz, {channels}: {seconds} s");
        }
    }
}
