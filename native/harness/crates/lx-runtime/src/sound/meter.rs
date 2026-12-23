//! What is heard right now as a row of bars. The output only notes its samples while somebody looks.
use super::fft::Fft;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex, OnceLock,
};
use std::time::Instant;

pub const BARS: usize = 48;
const SIZE: usize = 2048;
/// The output stops noting samples this long after the last look.
const REST: u64 = 1500;
const LOW: f32 = 45.;
const HIGH: f32 = 15000.;

struct Heard {
    ring: Vec<f32>,
    at: usize,
    rate: u32,
    when: Option<u64>,
}
/// Times are milliseconds since the first use.
struct Meter {
    /// Somebody looks until then.
    until: AtomicU64,
    heard: Mutex<Heard>,
    shown: Mutex<([f32; BARS], u64)>,
    fft: Fft,
}
impl Meter {
    fn new() -> Self {
        Self {
            until: AtomicU64::new(0),
            heard: Mutex::new(Heard { ring: vec![0.; SIZE], at: 0, rate: 44100, when: None }),
            shown: Mutex::new(([0.; BARS], 0)),
            fft: Fft::new(SIZE),
        }
    }
    fn note(&self, block: &[f32], channels: usize, rate: u32, now: u64) {
        if now >= self.until.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut heard) = self.heard.try_lock() else { return };
        for frame in block.chunks_exact(channels.max(1)) {
            let at = heard.at;
            heard.ring[at] = frame.iter().sum::<f32>() / frame.len() as f32;
            heard.at = (at + 1) % SIZE;
        }
        heard.rate = rate;
        heard.when = Some(now);
    }
    fn bars(&self, now: u64) -> [f32; BARS] {
        self.until.store(now + REST, Ordering::Relaxed);
        let heard = self.heard.lock().unwrap_or_else(|e| e.into_inner());
        let mut goal = [0.; BARS];
        if heard.when.is_some_and(|t| now < t + 150) {
            let mut re: Vec<f32> = (0..SIZE).map(|i| heard.ring[(heard.at + i) % SIZE]).collect();
            let rate = heard.rate as f32;
            drop(heard);
            goal = heights(&self.fft, &mut re, rate);
        } else {
            drop(heard);
        }
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        let step = (now.saturating_sub(shown.1) as f32 / 1000.).min(0.25);
        shown.1 = now;
        // Up at once, down slowly, as a needle does.
        let (rise, fall) = (1. - (-step * 28.).exp(), 1. - (-step * 7.).exp());
        for (now, goal) in shown.0.iter_mut().zip(goal) {
            *now += (goal - *now) * if goal > *now { rise } else { fall };
            if *now < 0.002 {
                *now = 0.;
            }
        }
        shown.0
    }
}
fn meter() -> (&'static Meter, u64) {
    static METER: OnceLock<(Meter, Instant)> = OnceLock::new();
    let (meter, start) = METER.get_or_init(|| (Meter::new(), Instant::now()));
    (meter, start.elapsed().as_millis() as u64)
}
/// Called by the output with every block. Never waits.
pub(super) fn note(block: &[f32], channels: usize, rate: u32) {
    let (meter, now) = meter();
    meter.note(block, channels, rate, now);
}
/// Heights of the bars from low to high, each 0 to 1. They fall back while nothing plays.
pub fn bars() -> [f32; BARS] {
    let (meter, now) = meter();
    meter.bars(now)
}

fn heights(fft: &Fft, re: &mut [f32], rate: f32) -> [f32; BARS] {
    for (i, v) in re.iter_mut().enumerate() {
        *v *= 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos();
    }
    let mut im = vec![0.; SIZE];
    fft.forward(re, &mut im);
    let edge = |i: usize| LOW * (HIGH / LOW).powf(i as f32 / BARS as f32) / rate * SIZE as f32;
    std::array::from_fn(|i| {
        let (from, to) = (edge(i), edge(i + 1));
        let first = (from.round() as usize).clamp(1, SIZE / 2 - 1);
        let last = (to.round() as usize).clamp(first + 1, SIZE / 2);
        // The strongest tone counts, otherwise wide bars would always be full.
        let power = (first..last).map(|k| re[k] * re[k] + im[k] * im[k]).fold(0., f32::max);
        let level = 10. * (power / (SIZE as f32 / 4.).powi(2) + 1e-12).log10();
        // Music gets quieter towards the top, by about three decibels an octave.
        let level = level + 3. * (i as f32 / BARS as f32) * (HIGH / LOW).log2();
        ((level + 62.) / 56.).clamp(0., 1.)
    })
}

#[test]
fn a_tone_stands_in_its_place() {
    let fft = Fft::new(SIZE);
    let tone = |hz: f32| (0..SIZE).map(|i| 0.5 * (std::f32::consts::TAU * hz * i as f32 / 48000.).sin()).collect::<Vec<_>>();
    let top = |hz: f32| {
        let bars = heights(&fft, &mut tone(hz), 48000.);
        (0..BARS).max_by(|a, b| bars[*a].total_cmp(&bars[*b])).unwrap()
    };
    let (low, middle, high) = (top(100.), top(1000.), top(8000.));
    assert!(low < middle && middle < high, "{low} {middle} {high}");
    assert!((24..=27).contains(&middle), "{middle}");
    assert_eq!(heights(&fft, &mut vec![0.; SIZE], 48000.), [0.; BARS]);
    // Nobody listens yet, then the bars move and fall again.
    let m = Meter::new();
    m.note(&tone(1000.), 1, 48000, 0);
    assert_eq!(m.bars(1), [0.; BARS]);
    m.note(&tone(1000.), 1, 48000, 10);
    assert!(m.bars(50)[middle] > 0.3);
    for now in [450, 700] {
        m.bars(now);
    }
    assert!(m.bars(950)[middle] < 0.2);
    m.note(&tone(1000.), 1, 48000, 3000);
    assert_eq!(m.bars(3001)[middle], 0., "nobody looked for a while");
}
