//! Changes the sample rate piece by piece, for the encoders that know only a few rates.

/// Zero crossings of the filter on each side.
const REACH: f64 = 24.;

pub(super) struct Resampler {
    up: usize,
    down: usize,
    channels: usize,
    /// `up` filters of `taps` values each.
    filters: Vec<f32>,
    taps: usize,
    /// Input frames not yet used up, the first one at `-taps / 2` of the next output.
    kept: Vec<f32>,
    phase: usize,
    ended: bool,
}

impl Resampler {
    pub fn new(from: u32, to: u32, channels: usize) -> Self {
        let mut a = (from, to);
        while a.1 != 0 {
            a = (a.1, a.0 % a.1);
        }
        let (up, down) = ((to / a.0) as usize, (from / a.0) as usize);
        // A little below the edge, so that nothing folds back into what can be heard.
        let cut = (up as f64 / down as f64).min(1.) * 0.95;
        let half = (REACH / cut).ceil() as usize;
        let taps = half * 2;
        let mut filters = Vec::with_capacity(up * taps);
        for phase in 0..up {
            let at = phase as f64 / up as f64;
            let row: Vec<f64> = (0..taps)
                .map(|n| {
                    let x = n as f64 - (half as f64 - 1.) - at;
                    let turn = std::f64::consts::PI * x;
                    let sinc = if x.abs() < 1e-9 { cut } else { (turn * cut).sin() / turn };
                    let edge = (turn / half as f64).cos();
                    // Blackman window.
                    sinc * if x.abs() >= half as f64 { 0. } else { 0.42 + 0.5 * edge + 0.08 * (2. * turn / half as f64).cos() }
                })
                .collect();
            let sum: f64 = row.iter().sum();
            filters.extend(row.iter().map(|v| (v / sum) as f32));
        }
        Self { up, down, channels, filters, taps, kept: vec![0.; (half - 1) * channels], phase: 0, ended: false }
    }
    /// Adds whole frames and appends what they give. `end` once, with the last ones.
    pub fn push(&mut self, input: &[f32], end: bool, out: &mut Vec<f32>) {
        self.kept.extend_from_slice(input);
        if end && !self.ended {
            self.ended = true;
            self.kept.resize(self.kept.len() + self.taps / 2 * self.channels, 0.);
        }
        let frames = self.kept.len() / self.channels;
        let mut first = 0;
        while first + self.taps <= frames {
            let filter = &self.filters[self.phase * self.taps..][..self.taps];
            for c in 0..self.channels {
                let heard = self.kept[first * self.channels + c..].iter().step_by(self.channels);
                out.push(filter.iter().zip(heard).map(|(a, b)| a * b).sum());
            }
            self.phase += self.down;
            first += self.phase / self.up;
            self.phase %= self.up;
        }
        self.kept.drain(..first.min(frames) * self.channels);
    }
}

#[test]
fn tones_keep_their_height_and_high_ones_vanish() {
    for (from, to) in [(96000, 48000), (88200, 44100), (22050, 44100), (32000, 44100), (192000, 48000)] {
        let run = |tone: f64| {
            let input: Vec<f32> = (0..from as usize).flat_map(|i| [(i as f64 * tone / from as f64 * std::f64::consts::TAU).sin() as f32, 0.25]).collect();
            let mut r = Resampler::new(from, to, 2);
            let mut out = vec![];
            let mut parts = input.chunks(9002).peekable();
            while let Some(part) = parts.next() {
                r.push(part, parts.peek().is_none(), &mut out);
            }
            out
        };
        let out = run(1000.);
        assert!((out.len() as i64 / 2 - to as i64).abs() <= 2, "{from} {to}: {}", out.len() / 2);
        for i in (500..to as usize - 500).step_by(977) {
            let want = (i as f64 * 1000. / to as f64 * std::f64::consts::TAU).sin() as f32;
            assert!((out[i * 2] - want).abs() < 2e-3 && (out[i * 2 + 1] - 0.25).abs() < 1e-4, "{from} {to} {i}: {} {want}", out[i * 2]);
        }
        if from > to {
            let high = run(to as f64 * 0.56);
            assert!(high[2000..high.len() - 2000].iter().step_by(2).all(|v| v.abs() < 1e-3), "{from} {to}");
        }
    }
}
