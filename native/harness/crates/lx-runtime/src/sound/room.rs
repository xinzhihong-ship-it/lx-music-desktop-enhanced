//! Reverb of recorded rooms: convolution in the frequency domain, in blocks of the audio.
use super::fft::{join, part, Bins, Fft};
use super::BLOCK;
use std::sync::Arc;

const BINS: usize = BLOCK + 1;

pub struct Room {
    pub id: &'static str,
    pub name: &'static str,
    /// Loudness of the song itself and of the room, in percent.
    pub dry: u16,
    pub wet: u16,
    file: &'static str,
    wav: &'static [u8],
}
macro_rules! rooms {
    ($($id:literal, $name:literal, $dry:literal, $wet:literal, $file:literal;)*) => {
        /// Recordings, labels and levels of the original player.
        pub static ROOMS: &[Room] = &[$(Room {
            id: $id, name: $name, dry: $dry, wet: $wet,
            file: $file,
            wav: include_bytes!(concat!("../../assets/rooms/", $file)),
        }),*];
    };
}
rooms! {
    "telephone", "电话", 0, 300, "filter-telephone.wav";
    "s2_r4_bd", "教堂", 180, 90, "s2_r4_bd.wav";
    "bright_hall", "大厅", 80, 240, "bright-hall.wav";
    "cinema_diningroom", "电影院", 60, 230, "cinema-diningroom.wav";
    "dining_living_true_stereo", "餐厅", 60, 180, "dining-living-true-stereo.wav";
    "living_bedroom_leveled", "卫生间", 60, 210, "living-bedroom-leveled.wav";
    "spreader50_65ms", "室内", 100, 250, "spreader50-65ms.wav";
    "s3_r1_bd", "立体声", 180, 80, "s3_r1_bd.wav";
    "matrix_1", "矩阵混响 1", 150, 90, "matrix-reverb1.wav";
    "matrix_2", "矩阵混响 2", 130, 100, "matrix-reverb2.wav";
    "cardiod_35_10_spread", "心形扩散", 180, 60, "cardiod-35-10-spread.wav";
    "tim_omni_35_10_magnetic", "磁性立体声", 100, 20, "tim-omni-35-10-magnetic.wav";
    "feedback_spring", "反馈弹簧", 180, 80, "feedback-spring.wav";
}

/// The room of a recording the original names by its file.
pub fn room_of(file: &str) -> Option<&'static str> {
    ROOMS.iter().find(|r| r.file == file).map(|r| r.id)
}

/// A room made ready for one sample rate. Paths are left to left, left to right, right to left
/// and right to right; the crossing ones are only there for recordings with four channels.
pub(super) struct Impulse {
    pub room: usize,
    pub rate: u32,
    paths: [Vec<Bins>; 4],
}

impl Impulse {
    pub fn load(room: usize, rate: u32) -> crate::Result<Self> {
        let mut reader = hound::WavReader::new(ROOMS.get(room).ok_or("没有这个混响环境")?.wav)?;
        let spec = reader.spec();
        let count = spec.channels as usize;
        let mut channels = vec![Vec::with_capacity(reader.duration() as usize); count];
        for (i, sample) in reader.samples::<i16>().enumerate() {
            channels[i % count].push(sample? as f32 / 32768.);
        }
        for channel in &mut channels {
            *channel = resample(channel, spec.sample_rate, rate);
        }
        // The loudness rule of ConvolverNode, so that the levels mean the same as in the original.
        let total: f64 = channels.iter().flatten().map(|v| (*v as f64).powi(2)).sum();
        let power = (total / (count * channels[0].len().max(1)) as f64).sqrt().max(0.000125);
        let mut scale = 0.00125 / power * 44100. / rate as f64;
        if count == 4 {
            scale *= 0.5;
        }
        let fft = Fft::new(BLOCK * 2);
        // The transforms leave out the division by the size, which is made up for here.
        let scale = (scale / (BLOCK * 2) as f64) as f32;
        let mut paths = [vec![], vec![], vec![], vec![]];
        let pairs: &[(usize, usize, usize, usize)] = match count {
            4 => &[(0, 1, 0, 1), (2, 3, 2, 3)],
            2 => &[(0, 1, 0, 3)],
            _ => &[(0, 0, 0, 3)],
        };
        for &(a, b, to_a, to_b) in pairs {
            for start in (0..channels[a].len()).step_by(BLOCK) {
                let (mut re, mut im) = (vec![0.; BLOCK * 2], vec![0.; BLOCK * 2]);
                let end = (start + BLOCK).min(channels[a].len());
                for i in start..end {
                    re[i - start] = channels[a][i] * scale;
                    im[i - start] = channels[b][i] * scale;
                }
                fft.forward(&mut re, &mut im);
                let (mut left, mut right) = (Bins::new(BINS), Bins::new(BINS));
                part(&re, &im, &mut left, &mut right);
                paths[to_a].push(left);
                paths[to_b].push(right);
            }
        }
        // The end of the recordings is below what can be heard and only costs time.
        let loudness = |i: usize| -> f32 {
            paths.iter().filter_map(|p| p.get(i)).map(|b| b.re.iter().chain(&b.im).map(|v| v * v).sum::<f32>()).sum()
        };
        let blocks: Vec<f32> = (0..paths[0].len()).map(loudness).collect();
        let floor = blocks.iter().sum::<f32>() * 1e-7;
        let mut rest = 0.;
        let keep = blocks.iter().rposition(|v| {
            rest += v;
            rest > floor
        });
        let keep = keep.map_or(1, |i| i + 1);
        paths.iter_mut().for_each(|p| p.truncate(keep));
        Ok(Self { room, rate, paths })
    }
    fn blocks(&self) -> usize {
        self.paths[0].len()
    }
}

/// Windowed sinc, good enough for the noise-like tail of a room.
fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return input.to_vec();
    }
    const REACH: isize = 16;
    let ratio = from as f64 / to as f64;
    let cut = (1. / ratio).min(1.);
    let reach = (REACH as f64 / cut).ceil();
    (0..(input.len() as f64 / ratio) as usize)
        .map(|i| {
            let at = i as f64 * ratio;
            let first = (at - reach).ceil().max(0.) as usize;
            let last = ((at + reach) as usize).min(input.len() - 1);
            let sum: f64 = (first..=last)
                .map(|n| {
                    let x = at - n as f64;
                    let sinc = if x == 0. { 1. } else { (std::f64::consts::PI * x * cut).sin() / (std::f64::consts::PI * x * cut) };
                    let window = 0.5 + 0.5 * (std::f64::consts::PI * x / reach).cos();
                    input[n] as f64 * sinc * window
                })
                .sum();
            (sum * cut) as f32
        })
        .collect()
}

/// Input spectra of the last seconds and the working memory of one song.
pub(super) struct Convolver {
    fft: Fft,
    /// Newest at `at`, older ones after it.
    past: Vec<[Bins; 2]>,
    at: usize,
    last: [Vec<f32>; 2],
    sum: [Bins; 2],
    re: Vec<f32>,
    im: Vec<f32>,
}
impl Convolver {
    pub fn new() -> Self {
        Self {
            fft: Fft::new(BLOCK * 2),
            past: vec![],
            at: 0,
            last: [vec![0.; BLOCK], vec![0.; BLOCK]],
            sum: [Bins::new(BINS), Bins::new(BINS)],
            re: vec![0.; BLOCK * 2],
            im: vec![0.; BLOCK * 2],
        }
    }

    /// `pcm` is one block of interleaved stereo. Returns the room alone, left and right.
    pub fn run(&mut self, impulse: &Arc<Impulse>, pcm: &[f32]) -> (&[f32], &[f32]) {
        if self.past.len() < impulse.blocks() {
            // Keep what was heard so far when a longer room is chosen.
            self.past.rotate_left(self.at);
            self.at = 0;
            self.past.resize_with(impulse.blocks(), || [Bins::new(BINS), Bins::new(BINS)]);
        }
        for i in 0..BLOCK {
            (self.re[i], self.im[i]) = (self.last[0][i], self.last[1][i]);
            (self.last[0][i], self.last[1][i]) = (pcm[i * 2], pcm[i * 2 + 1]);
            (self.re[BLOCK + i], self.im[BLOCK + i]) = (pcm[i * 2], pcm[i * 2 + 1]);
        }
        self.fft.forward(&mut self.re, &mut self.im);
        let count = self.past.len();
        self.at = (self.at + count - 1) % count;
        let [left, right] = &mut self.past[self.at];
        part(&self.re, &self.im, left, right);
        self.sum.iter_mut().for_each(Bins::clear);
        for (from, to, path) in [(0, 0, 0), (0, 1, 1), (1, 0, 2), (1, 1, 3)] {
            for (i, room) in impulse.paths[path].iter().enumerate() {
                multiply(&self.past[(self.at + i) % count][from], room, &mut self.sum[to]);
            }
        }
        let [left, right] = &self.sum;
        join(left, right, &mut self.re, &mut self.im);
        self.fft.backward(&mut self.re, &mut self.im);
        (&self.re[BLOCK..], &self.im[BLOCK..])
    }
}

fn multiply(a: &Bins, b: &Bins, sum: &mut Bins) {
    let (ar, ai, br, bi) = (&a.re[..BINS], &a.im[..BINS], &b.re[..BINS], &b.im[..BINS]);
    let (sr, si) = (&mut sum.re[..BINS], &mut sum.im[..BINS]);
    for k in 0..BINS {
        sr[k] += ar[k] * br[k] - ai[k] * bi[k];
        si[k] += ar[k] * bi[k] + ai[k] * br[k];
    }
}

/// The compressor browsers have, with the settings of the original: −24 dB, 12:1, knee 30 dB,
/// 3 ms attack, 250 ms release.
pub(super) struct Compressor {
    k: f32,
    makeup: f32,
    release: [f32; 5],
    attack_frames: f32,
    detector_step: f32,
    detector: f32,
    gain: f32,
}
const THRESHOLD: f32 = -24.;
const KNEE: f32 = 30.;
const SLOPE: f32 = 1. / 12.;
fn linear(db: f32) -> f32 {
    10f32.powf(db / 20.)
}
fn decibel(v: f32) -> f32 {
    20. * v.max(1e-9).log10()
}
fn knee(x: f32, k: f32) -> f32 {
    let from = linear(THRESHOLD);
    if x < from {
        x
    } else {
        from + (1. - (-k * (x - from)).exp()) / k
    }
}
fn saturate(x: f32, k: f32) -> f32 {
    let end = linear(THRESHOLD + KNEE);
    if x < end {
        knee(x, k)
    } else {
        linear(decibel(knee(end, k)) + SLOPE * (decibel(x) - THRESHOLD - KNEE))
    }
}
impl Compressor {
    pub fn new(rate: u32) -> Self {
        let rate = rate as f32;
        // Bend of the knee that ends in the wanted slope.
        let (mut low, mut high, mut k) = (0.1f32, 10000f32, 5f32);
        let x = linear(THRESHOLD + KNEE);
        for _ in 0..15 {
            let slope = (decibel(knee(x * 1.001, k)) - decibel(knee(x, k))) / (decibel(x * 1.001) - decibel(x));
            if slope < SLOPE {
                high = k
            } else {
                low = k
            }
            k = (low * high).sqrt();
        }
        let y = [0.09f32, 0.16, 0.42, 0.98].map(|zone| zone * 0.25 * rate);
        Self {
            k,
            makeup: (1. / saturate(1., k)).powf(0.6),
            release: [
                0.9999999999999998 * y[0] + 1.8432219684323923e-16 * y[1] - 1.9373394351676423e-16 * y[2] + 8.824516011816245e-18 * y[3],
                -1.5788320352845888 * y[0] + 2.3305837032074286 * y[1] - 0.9141194204840429 * y[2] + 0.1623677525612032 * y[3],
                0.5334142869106424 * y[0] - 1.272736789213631 * y[1] + 0.9258856042207512 * y[2] - 0.18656310191776226 * y[3],
                0.08783463138207234 * y[0] - 0.1694162967925622 * y[1] + 0.08588057951595272 * y[2] - 0.00429891410546283 * y[3],
                -0.042416883008123074 * y[0] + 0.1115693827987602 * y[1] - 0.09764676325265872 * y[2] + 0.028494263462021576 * y[3],
            ],
            attack_frames: 0.003 * rate,
            detector_step: 1. / (0.0025 * rate),
            detector: 0.,
            gain: 1.,
        }
    }

    pub fn run(&mut self, pcm: &mut [f32]) {
        use std::f32::consts::FRAC_PI_2;
        for part in pcm.chunks_mut(64) {
            let wanted = self.detector.min(1.).asin() / FRAC_PI_2;
            let apart = decibel(self.gain / wanted.max(1e-6));
            let step = if wanted > self.gain {
                let x = 0.25 * (apart.clamp(-12., 0.) + 12.);
                let [a, b, c, d, e] = self.release;
                linear(5. / (a + x * (b + x * (c + x * (d + x * e)))))
            } else {
                1. - (0.25 / apart.max(0.5)).powf(1. / self.attack_frames)
            };
            for frame in part.chunks_exact_mut(2) {
                let level = frame[0].abs().max(frame[1].abs());
                let shaped = if level <= 0.0001 { 1. } else { saturate(level, self.k) / level };
                let rate = if shaped > self.detector { linear((-decibel(shaped)).max(2.) * self.detector_step) - 1. } else { 1. };
                self.detector = (self.detector + (shaped - self.detector) * rate).min(1.);
                if step < 1. {
                    self.gain += (wanted - self.gain) * step;
                } else {
                    self.gain = (self.gain * step).min(1.);
                }
                let gain = self.makeup * (FRAC_PI_2 * self.gain).sin();
                frame[0] *= gain;
                frame[1] *= gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_plain_convolution() {
        // A short room cut out of the real one, against the textbook sum.
        let mut impulse = Impulse::load(4, 44100).unwrap();
        impulse.paths.iter_mut().for_each(|p| p.truncate(8));
        // Back to samples by feeding a click into each side.
        let click = |side: usize| {
            let mut c = Convolver::new();
            let room = Arc::new(Impulse { room: 0, rate: 44100, paths: impulse.paths.clone() });
            let mut pcm = vec![0.; BLOCK * 2];
            pcm[side] = 1.;
            let mut out = vec![];
            for _ in 0..8 {
                let (l, r) = c.run(&room, &pcm);
                out.extend(l.iter().zip(r).map(|(l, r)| [*l, *r]));
                pcm.fill(0.);
            }
            out
        };
        let (left, right) = (click(0), click(1));
        assert!(left.iter().any(|v| v[1].abs() > 1e-6), "true stereo crosses over");
        let song: Vec<[f32; 2]> = (0..BLOCK * 4).map(|i| [(i as f32 * 0.21).sin(), (i as f32 * 0.043).cos()]).collect();
        let room = Arc::new(impulse);
        let mut c = Convolver::new();
        let mut got = vec![];
        for block in song.chunks(BLOCK) {
            let pcm: Vec<f32> = block.iter().flatten().copied().collect();
            let (l, r) = c.run(&room, &pcm);
            got.extend(l.iter().zip(r).map(|(l, r)| [*l, *r]));
        }
        for at in [0, 5, 700, 1535, 2047] {
            for side in 0..2 {
                let want: f32 = (0..=at.min(left.len() - 1)).map(|i| song[at - i][0] * left[i][side] + song[at - i][1] * right[i][side]).sum();
                assert!((want - got[at][side]).abs() < 1e-4, "{at}/{side}: {want} {}", got[at][side]);
            }
        }
    }

    #[test]
    fn every_room_loads_at_every_rate() {
        for rate in [44100, 48000] {
            for i in 0..ROOMS.len() {
                let room = Impulse::load(i, rate).unwrap();
                assert!(room.blocks() > 0, "{}", ROOMS[i].name);
            }
        }
        // Resampling keeps a tone.
        let tone: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.1).sin()).collect();
        let other = resample(&tone, 48000, 44100);
        let at = 2000usize;
        assert!((other[at] - (at as f32 * 48000. / 44100. * 0.1).sin()).abs() < 0.01);
    }

    #[test]
    fn compressor_tames_loud_and_lifts_quiet() {
        let level = |amplitude: f32| {
            let mut c = Compressor::new(44100);
            let mut pcm: Vec<f32> = (0..44100).flat_map(|i| [(i as f32 * 0.06).sin() * amplitude; 2]).collect();
            c.run(&mut pcm);
            pcm[60000..].iter().fold(0f32, |m, v| m.max(v.abs()))
        };
        let (quiet, loud) = (level(0.01), level(1.));
        assert!(quiet > 0.01 && quiet < 0.1, "{quiet}");
        assert!(loud < 1., "{loud}");
        assert!(loud / quiet < 60., "{quiet} {loud}");
    }
}
