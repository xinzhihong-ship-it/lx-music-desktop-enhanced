//! Phase vocoder that moves the pitch and keeps the time, after Laroche and Dolson like phaze
//! (github.com/olvb/phaze) of the original. That one moves peaks by whole bins, which puts low
//! notes out of tune; this one moves them by the exact distance.
use super::fft::{join, part, Bins, Fft};

pub(super) const SIZE: usize = 4096;
pub(super) const HOP: usize = 256;
const BINS: usize = SIZE / 2 + 1;

pub(super) struct Shifter {
    fft: Fft,
    window: Vec<f32>,
    /// How far each bin was turned in the last window, for both sides.
    turned: [Vec<[f32; 2]>; 2],
    re: Vec<f32>,
    im: Vec<f32>,
    from: [Bins; 2],
    to: [Bins; 2],
    power: Vec<f32>,
    peaks: Vec<usize>,
    /// Interleaved sum of the overlapping windows.
    sum: Vec<f32>,
}

impl Shifter {
    pub fn new() -> Self {
        // The squares of the windows add up to `SIZE / HOP * 0.375`.
        let level = (HOP as f32 / SIZE as f32 / 0.375 / SIZE as f32).sqrt();
        Self {
            fft: Fft::new(SIZE),
            window: (0..SIZE).map(|i| level * 0.5 * (1. - (std::f32::consts::TAU * i as f32 / SIZE as f32).cos())).collect(),
            turned: [vec![[1., 0.]; BINS], vec![[1., 0.]; BINS]],
            re: vec![0.; SIZE],
            im: vec![0.; SIZE],
            from: [Bins::new(BINS), Bins::new(BINS)],
            to: [Bins::new(BINS), Bins::new(BINS)],
            power: vec![0.; BINS],
            peaks: Vec::with_capacity(BINS / 3),
            sum: vec![0.; SIZE * 2],
        }
    }

    /// Takes the `SIZE` stereo frames that begin `HOP` frames after the last ones and gives back
    /// the next `HOP` finished frames, which are the first ones of `frame`.
    pub fn run(&mut self, frame: impl Fn(usize) -> [f32; 2], factor: f32, out: &mut [f32]) {
        for i in 0..SIZE {
            let [l, r] = frame(i);
            self.re[i] = l * self.window[i];
            self.im[i] = r * self.window[i];
        }
        self.fft.forward(&mut self.re, &mut self.im);
        let [left, right] = &mut self.from;
        part(&self.re, &self.im, left, right);
        for side in 0..2 {
            self.shift(side, factor);
        }
        let [left, right] = &self.to;
        join(left, right, &mut self.re, &mut self.im);
        self.fft.backward(&mut self.re, &mut self.im);
        self.sum.copy_within(HOP * 2.., 0);
        self.sum[(SIZE - HOP) * 2..].fill(0.);
        for i in 0..SIZE {
            self.sum[i * 2] += self.re[i] * self.window[i];
            self.sum[i * 2 + 1] += self.im[i] * self.window[i];
        }
        out[..HOP * 2].copy_from_slice(&self.sum[..HOP * 2]);
    }

    /// Moves every peak with its surroundings to its new place.
    fn shift(&mut self, side: usize, factor: f32) {
        let (from, to) = (&mut self.from[side], &mut self.to[side]);
        to.clear();
        // Seen from the middle of the window the spectrum is smooth and can be read between bins.
        for k in (1..BINS).step_by(2) {
            from.re[k] = -from.re[k];
            from.im[k] = -from.im[k];
        }
        for (p, (re, im)) in self.power.iter_mut().zip(from.re.iter().zip(&from.im)) {
            *p = re * re + im * im;
        }
        let power = &self.power;
        self.peaks.clear();
        let mut i = 2;
        while i < BINS - 2 {
            let p = power[i];
            if p > power[i - 1] && p > power[i - 2] && p > power[i + 1] && p > power[i + 2] {
                self.peaks.push(i);
                i += 1;
            }
            i += 1;
        }
        let turned = &mut self.turned[side];
        for (n, &peak) in self.peaks.iter().enumerate() {
            // The top of the parabola through the three highest bins.
            let [a, b, c] = [peak - 1, peak, peak + 1].map(|k| power[k].max(1e-30).ln());
            let bend = a - 2. * b + c;
            let exact = peak as f32 + if bend < -1e-3 { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0. };
            let moved = exact * (factor - 1.);
            if peak as f32 + moved >= BINS as f32 {
                break;
            }
            let start = if n > 0 { peak - (peak - self.peaks[n - 1]) / 2 } else { 0 };
            let end = self.peaks.get(n + 1).map_or(BINS, |next| peak + (next - peak).div_ceil(2));
            // The whole region goes on turning from where its peak was.
            let (s, c) = (std::f32::consts::TAU * moved * HOP as f32 / SIZE as f32).sin_cos();
            let [re, im] = turned[peak];
            let (cos, sin) = (re * c - im * s, re * s + im * c);
            let size = (cos * cos + sin * sin).sqrt();
            let (cos, sin) = (cos / size, sin / size);
            turned[start..end].fill([cos, sin]);

            // Cubic interpolation; the fraction is the same for the whole region.
            let whole = moved.ceil();
            let t = whole - moved;
            let weights = [
                t * (-0.5 + t * (1. - 0.5 * t)),
                1. + t * t * (1.5 * t - 2.5),
                t * (0.5 + t * (2. - 1.5 * t)),
                t * t * (0.5 * t - 0.5),
            ];
            for bin in start..end {
                let Some(at) = bin.checked_add_signed(whole as isize).filter(|at| *at < BINS) else { continue };
                let (mut re, mut im) = (0., 0.);
                for (i, w) in weights.iter().enumerate() {
                    if let Some(k) = (bin + i).checked_sub(1).filter(|k| *k < BINS) {
                        re += from.re[k] * w;
                        im += from.im[k] * w;
                    }
                }
                to.re[at] += re * cos - im * sin;
                to.im[at] += re * sin + im * cos;
            }
        }
        for k in (1..BINS).step_by(2) {
            to.re[k] = -to.re[k];
            to.im[k] = -to.im[k];
        }
    }
}
