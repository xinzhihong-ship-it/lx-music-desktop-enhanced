//! How high the user sings, from the microphone. Nothing is kept: only the last moment of sound is
//! looked at, and the microphone is closed as soon as the `Voice` is dropped.
use crate::recognize::capture;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Samples that are looked at together, about 45 ms.
const LOOK: usize = 2048;
const PACE: Duration = Duration::from_millis(33);

#[derive(Default)]
struct Heard {
    notes: Vec<(Instant, f32)>,
    error: String,
}
pub struct Voice {
    stop: Arc<AtomicBool>,
    heard: Arc<Mutex<Heard>>,
}

/// 69 is the A of 440 Hz, one for every semitone. The time after which a wave repeats itself is one
/// turn of the voice.
pub fn pitch(x: &[f32], rate: f32) -> Option<f32> {
    let power: f32 = x.iter().map(|v| v * v).sum();
    if power / (x.len().max(1) as f32) < 0.00006 {
        return None;
    }
    let half = x.len() / 2;
    let (shortest, longest) = ((rate / 1100.) as usize, half.min((rate / 75.) as usize));
    let mut like = vec![0f32; longest + 1];
    for lag in shortest..=longest {
        let (mut same, mut both) = (0., 0.);
        for (a, b) in x[..half].iter().zip(&x[lag..]) {
            same += a * b;
            both += a * a + b * b;
        }
        like[lag] = if both > 0. { 2. * same / both } else { 0. };
    }
    let best = like.iter().copied().fold(0., f32::max);
    if best < 0.75 {
        return None;
    }
    // The first one that is nearly as good, or a voice would sound an octave lower.
    let i = (2..longest).find(|&i| like[i] >= best * 0.9 && like[i] >= like[i - 1] && like[i] >= like[i + 1])?;
    let (a, b, d) = (like[i - 1], like[i], like[i + 1]);
    let bend = a - 2. * b + d;
    let turn = i as f32 + if bend != 0. { (a - d) / bend / 2. } else { 0. };
    Some(69. + 12. * (rate / turn / 440.).log2())
}

impl Voice {
    /// Opens the microphone the user chose. Whether that worked is said by `error` a moment later.
    pub fn start() -> Self {
        let voice = Self { stop: Default::default(), heard: Default::default() };
        let (stop, heard) = (voice.stop.clone(), voice.heard.clone());
        std::thread::spawn(move || {
            if let Err(e) = listen(&stop, &heard) {
                if let Ok(mut h) = heard.lock() {
                    h.error = e.to_string();
                }
            }
        });
        voice
    }
    /// What was sung since the last call.
    pub fn take(&self) -> Vec<(Instant, f32)> {
        self.heard.lock().map(|mut h| std::mem::take(&mut h.notes)).unwrap_or_default()
    }
    pub fn error(&self) -> Option<String> {
        self.heard.lock().ok().map(|h| h.error.clone()).filter(|e| !e.is_empty())
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn listen(stop: &AtomicBool, heard: &Mutex<Heard>) -> crate::Result<()> {
    // Checks of the window do not open the microphone of whoever runs them.
    if std::env::var_os("LX_NULL_AUDIO").is_some() {
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(PACE);
            capture::heard(&[0.3]);
            if let Ok(mut h) = heard.lock() {
                h.notes.push((Instant::now(), 60.));
            }
        }
        return Ok(());
    }
    let (device, config) = capture::microphone()?;
    let rate = config.sample_rate().0 as f32;
    let sound = Arc::new(Mutex::new(VecDeque::with_capacity(LOOK * 2)));
    let sink = sound.clone();
    let (tx, failed) = mpsc::channel();
    let take = move |samples: &mut dyn Iterator<Item = f64>| {
        if let Ok(mut s) = sink.lock() {
            let before = s.len();
            s.extend(samples.map(|v| v as f32));
            capture::heard(&s.make_contiguous()[before..]);
            let old = s.len().saturating_sub(LOOK);
            s.drain(..old);
        }
    };
    let _stream = capture::open(&device, &config, take, tx)?;
    let mut last = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        if let Ok(e) = failed.recv_timeout(PACE) {
            return Err(format!("麦克风已断开（{e}）").into());
        }
        let now: Vec<f32> = sound.lock().map_err(|_| "麦克风已断开")?.iter().copied().collect();
        if now.len() < LOOK || now == last {
            continue;
        }
        let at = Instant::now().checked_sub(Duration::from_secs_f32(LOOK as f32 / rate / 2.));
        if let (Some(at), Some(p), Ok(mut h)) = (at, pitch(&now, rate), heard.lock()) {
            // Nobody looks: do not grow.
            if h.notes.len() > 300 {
                h.notes.clear();
            }
            h.notes.push((at, p));
        }
        last = now;
    }
    Ok(())
}

#[test]
fn hears_how_high_a_voice_is() {
    let wave = |hz: f32, rate: f32| -> Vec<f32> {
        (0..LOOK).map(|i| (1..6).map(|k| (i as f32 / rate * hz * k as f32 * std::f32::consts::TAU).sin() * 0.2 / k as f32).sum()).collect()
    };
    for rate in [44100., 48000.] {
        for note in [40., 48.3, 57., 60., 69., 76.5, 81.] {
            let hz = 440. * 2f32.powf((note - 69.) / 12.);
            let heard = pitch(&wave(hz, rate), rate).unwrap();
            assert!((heard - note).abs() < 0.1, "{note} at {rate}: {heard}");
        }
    }
    assert_eq!(pitch(&[0.; LOOK], 48000.), None);
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..LOOK).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 16) as f32 / 65536. - 0.5 }).collect();
    assert_eq!(pitch(&noise, 48000.), None);
}
