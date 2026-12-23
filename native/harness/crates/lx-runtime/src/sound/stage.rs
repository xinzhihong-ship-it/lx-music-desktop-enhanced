//! The effects as a stage between decoder and output. Frame n of the output belongs to frame n of
//! the input, so neither the position nor the lyrics need a correction.
use super::{
    pitch::{Shifter, HOP, SIZE},
    room::{Compressor, Convolver, Impulse},
    Config, Sound, BANDS, BLOCK,
};
use rodio::{source::SeekError, Source};
use std::{
    collections::VecDeque,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

/// One peaking filter.
#[derive(Clone, Copy, Default)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
}
impl Filter {
    fn new(hz: f32, gain: f32, rate: u32) -> Self {
        let amp = 10f64.powf(gain as f64 / 40.);
        let (sin, cos) = (std::f64::consts::TAU * hz as f64 / rate as f64).sin_cos();
        let alpha = sin / (2. * 1.4);
        let a0 = 1. + alpha / amp;
        Self {
            b: [(1. + alpha * amp) / a0, -2. * cos / a0, (1. - alpha * amp) / a0],
            a: [-2. * cos / a0, (1. - alpha / amp) / a0],
        }
    }
}

struct Echo {
    convolver: Convolver,
    compressor: Compressor,
    /// The room heard now; another one waits until this one has faded.
    impulse: Option<Arc<Impulse>>,
    dry: f32,
    wet: f32,
    /// Share of the compressed mix, so that switching does not click.
    mix: f32,
}

pub(crate) struct Stage<S> {
    input: S,
    sound: Sound,
    config: Config,
    version: u64,
    /// The impulse of `config.room`, once it is ready.
    room: Option<Arc<Impulse>>,
    inputs: usize,
    channels: usize,
    rate: u32,

    /// Interleaved frames read but not yet played. More than a block only for the shifter.
    ahead: VecDeque<f32>,
    ended: bool,
    block: Vec<f32>,
    cursor: usize,

    gains: [f32; 10],
    filters: [Filter; 10],
    memory: Vec<[[f64; 2]; 10]>,
    shifter: Option<Box<Shifter>>,
    /// Share of the shifted song.
    shift: f32,
    echo: Option<Box<Echo>>,
    angle: f32,
    circling: f32,
    limit: f32,
}

impl<S: Source> Stage<S> {
    pub(super) fn new(input: S, sound: Sound) -> Self {
        let (inputs, rate) = (input.channels() as usize, input.sample_rate());
        let channels = inputs.max(2);
        let mut stage = Self {
            input,
            config: Config::default(),
            version: u64::MAX,
            sound,
            room: None,
            inputs,
            channels,
            rate,
            ahead: VecDeque::with_capacity(BLOCK * channels),
            ended: false,
            block: Vec::with_capacity(BLOCK * channels),
            cursor: 0,
            gains: [0.; 10],
            filters: [Filter::default(); 10],
            memory: vec![[[0.; 2]; 10]; channels],
            shifter: None,
            shift: 0.,
            echo: None,
            angle: 0.,
            circling: 0.,
            limit: 1.,
        };
        stage.follow();
        // A song begins with its curve instead of gliding into it.
        stage.gains = stage.config.bands;
        stage.tune();
        stage
    }

    fn follow(&mut self) {
        let version = self.sound.0.version.load(Ordering::Acquire);
        if version == self.version {
            return;
        }
        // Never wait inside the output.
        let Ok(config) = self.sound.0.config.try_lock() else { return };
        let config = config.clone();
        if self.version == u64::MAX && config.pitch != 1. {
            self.shift = 1.;
        }
        self.room = match config.room {
            Some((room, ..)) => {
                let Ok(rooms) = self.sound.0.rooms.try_lock() else { return };
                rooms.iter().find(|r| r.room == room && r.rate == self.rate).cloned()
            }
            None => None,
        };
        self.config = config;
        self.version = version;
    }

    fn tune(&mut self) {
        for (i, hz) in BANDS.iter().enumerate() {
            if self.gains[i] != 0. {
                self.filters[i] = Filter::new(*hz, self.gains[i], self.rate);
            }
        }
    }

    /// Reads until `frames` are waiting or the song is over.
    fn read(&mut self, frames: usize) {
        while !self.ended && self.ahead.len() < frames * self.channels {
            for channel in 0..self.channels {
                if channel < self.inputs {
                    match self.input.next() {
                        Some(v) => self.ahead.push_back(v),
                        None => {
                            self.ended = true;
                            // An incomplete frame is dropped.
                            self.ahead.truncate(self.ahead.len() / self.channels * self.channels);
                            return;
                        }
                    }
                } else {
                    let v = *self.ahead.back().unwrap_or(&0.);
                    self.ahead.push_back(v);
                }
            }
        }
    }

    fn fill(&mut self) {
        self.follow();
        let stereo = self.channels == 2;
        let shifting = stereo && (self.config.pitch != 1. || self.shift > 0.);
        self.read(BLOCK);
        if shifting {
            self.shifted();
        } else {
            self.shifter = None;
            let count = self.ahead.len().min(BLOCK * self.channels);
            self.block.clear();
            self.block.extend(self.ahead.drain(..count));
        }
        self.cursor = 0;
        if self.block.is_empty() {
            return;
        }
        let real = self.block.len();
        self.equalize();
        if stereo {
            self.block.resize(BLOCK * 2, 0.);
            self.reverberate();
            self.circle();
            self.block.truncate(real);
        }
        self.hold();
        super::meter::note(&self.block, self.channels, self.rate);
    }

    /// The next block of the shifted song, faded with the plain one while switching.
    fn shifted(&mut self) {
        self.read(BLOCK + SIZE);
        if self.shifter.is_none() {
            // The windows that began before this block hold the start of it.
            let mut shifter = Box::new(Shifter::new());
            let mut lost = [0.; HOP * 2];
            for n in (1..SIZE / HOP).rev() {
                let early = n * HOP;
                let ahead = &self.ahead;
                let at = |i: usize| i.checked_sub(early).map_or([0.; 2], |i| frame(ahead, i));
                shifter.run(at, self.config.pitch, &mut lost);
            }
            self.shifter = Some(shifter);
        }
        let real = self.ahead.len().min(BLOCK * 2);
        self.block.clear();
        self.block.resize(BLOCK * 2, 0.);
        let shifter = self.shifter.as_mut().unwrap();
        for (n, out) in self.block.chunks_exact_mut(HOP * 2).enumerate() {
            let ahead = &self.ahead;
            shifter.run(|i| frame(ahead, n * HOP + i), self.config.pitch, out);
        }
        let to = if self.config.pitch != 1. { 1. } else { 0. };
        if self.shift != to {
            for (i, out) in self.block.chunks_exact_mut(2).enumerate() {
                let share = self.shift + (to - self.shift) * i as f32 / BLOCK as f32;
                let plain = frame(&self.ahead, i);
                out[0] = out[0] * share + plain[0] * (1. - share);
                out[1] = out[1] * share + plain[1] * (1. - share);
            }
            self.shift = to;
        }
        self.block.truncate(real);
        self.ahead.drain(..real);
    }

    fn equalize(&mut self) {
        let mut moved = false;
        for (gain, to) in self.gains.iter_mut().zip(self.config.bands) {
            if *gain != to {
                // Small steps are not heard as a click.
                *gain = if (to - *gain).abs() < 0.5 { to } else { *gain + (to - *gain).clamp(-1.5, 1.5) };
                moved = true;
            }
        }
        if moved {
            self.tune();
        }
        for band in 0..BANDS.len() {
            if self.gains[band] == 0. || BANDS[band] > self.rate as f32 * 0.45 {
                self.memory.iter_mut().for_each(|m| m[band] = [0.; 2]);
                continue;
            }
            let Filter { b, a } = self.filters[band];
            for (channel, memory) in self.memory.iter_mut().enumerate() {
                let [mut z1, mut z2] = memory[band];
                for v in self.block.iter_mut().skip(channel).step_by(self.channels) {
                    let x = *v as f64;
                    let y = b[0] * x + z1;
                    z1 = b[1] * x - a[0] * y + z2;
                    z2 = b[2] * x - a[1] * y;
                    *v = y as f32;
                }
                memory[band] = [z1, z2];
            }
        }
    }

    fn reverberate(&mut self) {
        if self.echo.is_none() {
            if self.room.is_none() {
                return;
            }
            self.echo = Some(Box::new(Echo {
                convolver: Convolver::new(),
                compressor: Compressor::new(self.rate),
                impulse: None,
                dry: 1.,
                wet: 0.,
                mix: 0.,
            }));
        }
        let echo = self.echo.as_mut().unwrap();
        let same = matches!((&echo.impulse, &self.room), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if !same && echo.wet == 0. {
            echo.impulse = self.room.clone();
        }
        let settled = matches!((&echo.impulse, &self.room), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        let (dry, wet, mix) = match self.config.room {
            Some((_, dry, wet)) if settled => (dry, wet, 1.),
            // Still loading: the plain song.
            _ => (1., 0., 0.),
        };
        let Some(impulse) = &echo.impulse else {
            if echo.mix == 0. {
                self.echo = None;
            }
            return;
        };
        let (left, right) = echo.convolver.run(impulse, &self.block);
        let glide = |from: f32, to: f32, i: usize| from + (to - from) * (i + 1) as f32 / BLOCK as f32;
        let mut both = [0f32; BLOCK * 2];
        for i in 0..BLOCK {
            let (dry, wet) = (glide(echo.dry, dry, i), glide(echo.wet, wet, i));
            both[i * 2] = self.block[i * 2] * dry + left[i] * wet;
            both[i * 2 + 1] = self.block[i * 2 + 1] * dry + right[i] * wet;
        }
        echo.compressor.run(&mut both);
        for i in 0..BLOCK * 2 {
            let share = glide(echo.mix, mix, i / 2);
            self.block[i] = self.block[i] * (1. - share) + both[i] * share;
        }
        (echo.dry, echo.wet, echo.mix) = (dry, wet, mix);
    }

    /// Moves the song on the circle of the original, with the pan rule of browsers for stereo.
    fn circle(&mut self) {
        let to = if self.config.circle.is_some() { 1. } else { 0. };
        if to == 0. && self.circling == 0. {
            self.angle = 0.;
            return;
        }
        let (radius, turn) = self.config.circle.unwrap_or((0.5, 18.));
        let step = 360. / (turn.max(0.1) * self.rate as f32) * BLOCK as f32;
        let place = |angle: f32| {
            let (sin, cos) = angle.to_radians().sin_cos();
            // Right is x, ahead is −z, and the source rises as far as it is behind.
            let distance = radius * (sin * sin + 2. * cos * cos).sqrt();
            let mut side = sin.atan2(-cos).to_degrees();
            if side.abs() > 90. {
                side = side.signum() * 180. - side;
            }
            let x = if side <= 0. { (side + 90.) / 90. } else { side / 90. };
            let (sin, cos) = (x * std::f32::consts::FRAC_PI_2).sin_cos();
            let level = 1. / distance.max(1.);
            // Left to left, left to right, right to left, right to right.
            if side <= 0. {
                [level, 0., cos * level, sin * level]
            } else {
                [cos * level, sin * level, 0., level]
            }
        };
        let (from, till) = (place(self.angle), place(self.angle + step));
        for (i, v) in self.block.chunks_exact_mut(2).enumerate() {
            let t = i as f32 / BLOCK as f32;
            let g: [f32; 4] = std::array::from_fn(|n| from[n] + (till[n] - from[n]) * t);
            let share = self.circling + (to - self.circling) * t;
            let (l, r) = (v[0], v[1]);
            v[0] = l + (l * g[0] + r * g[2] - l) * share;
            v[1] = r + (l * g[1] + r * g[3] - r) * share;
        }
        self.angle = (self.angle + step) % 360.;
        self.circling = to;
    }

    /// Raised bands and rooms can exceed full scale. The loudness then gives way instead of
    /// the peaks being cut.
    fn hold(&mut self) {
        let peak = self.block.iter().fold(0f32, |m, v| m.max(v.abs()));
        let to = if peak > 1. && self.active() { 1. / peak } else { 1. };
        if to == 1. && self.limit == 1. {
            return;
        }
        let next = if to < self.limit {
            to
        } else {
            // About half a second back up.
            (self.limit * 1.02).min(to)
        };
        let fall = next < self.limit;
        for (i, frame) in self.block.chunks_mut(self.channels).enumerate() {
            let t = (i as f32 / if fall { 32. } else { BLOCK as f32 }).min(1.);
            let gain = self.limit + (next - self.limit) * t;
            frame.iter_mut().for_each(|v| *v = (*v * gain).clamp(-1., 1.));
        }
        self.limit = next;
    }
    fn active(&self) -> bool {
        self.gains != [0.; 10] || self.shift > 0. || self.echo.is_some() || self.circling > 0.
    }
}

fn frame(ahead: &VecDeque<f32>, i: usize) -> [f32; 2] {
    match (ahead.get(i * 2), ahead.get(i * 2 + 1)) {
        (Some(l), Some(r)) => [*l, *r],
        _ => [0.; 2],
    }
}

impl<S: Source> Iterator for Stage<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.cursor == self.block.len() {
            self.fill();
        }
        let v = *self.block.get(self.cursor)?;
        self.cursor += 1;
        Some(v)
    }
}
impl<S: Source> Source for Stage<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels as u16
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> std::result::Result<(), SeekError> {
        self.input.try_seek(pos)?;
        self.ahead.clear();
        self.block.clear();
        self.cursor = 0;
        self.ended = false;
        self.memory.fill([[0.; 2]; 10]);
        self.shifter = None;
        // The sound of the old place must not ring on.
        if let Some(echo) = &mut self.echo {
            echo.convolver = Convolver::new();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use rodio::{buffer::SamplesBuffer, Source};

    const RATE: u32 = 44100;
    fn tone(hz: f32, seconds: f32, level: f32) -> SamplesBuffer {
        let n = (RATE as f32 * seconds) as usize;
        SamplesBuffer::new(2, RATE, (0..n).flat_map(|i| [(i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin() * level; 2]).collect::<Vec<_>>())
    }
    /// Strength of a frequency in the left channel after the first half second.
    fn strength(pcm: &[f32], hz: f32) -> f32 {
        let left: Vec<f32> = pcm.iter().step_by(2).skip(RATE as usize / 2).copied().collect();
        let (mut re, mut im) = (0f64, 0f64);
        for (i, v) in left.iter().enumerate() {
            let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / left.len() as f64).cos();
            let (s, c) = (std::f64::consts::TAU * hz as f64 * i as f64 / RATE as f64).sin_cos();
            re += *v as f64 * c * hann;
            im += *v as f64 * s * hann;
        }
        ((re * re + im * im).sqrt() * 4. / left.len() as f64) as f32
    }
    fn wait_for_room(sound: &Sound, room: usize) {
        for _ in 0..500 {
            if sound.room(room, RATE).is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("room never came");
    }

    #[test]
    fn plain_audio_stays_untouched() {
        let sound = Sound::default();
        let input = tone(440., 0.3, 1.);
        let plain: Vec<f32> = input.clone().collect();
        assert_eq!(sound.apply(input).collect::<Vec<_>>(), plain);
        let mono = sound.apply(SamplesBuffer::new(1, RATE, vec![0.1, 0.2, 0.3]));
        assert_eq!(mono.channels(), 2);
        assert_eq!(mono.collect::<Vec<_>>(), [0.1, 0.1, 0.2, 0.2, 0.3, 0.3]);
    }

    #[test]
    fn bands_raise_and_lower() {
        let sound = Sound::default();
        for (hz, gain) in [(1000., 6.), (1000., -12.), (62., 10.), (16000., -15.)] {
            let mut config = Config::default();
            config.bands[BANDS.iter().position(|b| *b == hz).unwrap()] = gain;
            sound.set(config);
            let out: Vec<f32> = sound.apply(tone(hz, 1.5, 0.1)).collect();
            let db = 20. * (strength(&out, hz) / 0.1).log10();
            assert!((db - gain).abs() < 0.2, "{hz} Hz: {db} instead of {gain}");
        }
        // Raised beyond full scale it gets quieter instead of being cut.
        sound.set(Config { bands: PRESETS[8].bands, ..Default::default() });
        let out: Vec<f32> = sound.apply(tone(62., 1.5, 0.9)).collect();
        assert!(out.iter().all(|v| v.abs() <= 1.));
        assert!(strength(&out, 186.) < 0.02, "distorted: {}", strength(&out, 186.));
    }

    #[test]
    fn pitch_moves_and_time_stays() {
        let sound = Sound::default();
        for factor in [0.5, 0.8, 1.25, 1.5] {
            sound.set(Config { pitch: factor, ..Default::default() });
            let input = tone(1000., 2., 0.5);
            let length = input.clone().count();
            let out: Vec<f32> = sound.apply(input).collect();
            assert_eq!(out.len(), length);
            let best = (0..40).map(|i| 1000. * factor - 10. + i as f32 * 0.5).max_by(|a, b| strength(&out, *a).total_cmp(&strength(&out, *b))).unwrap();
            assert!((best - 1000. * factor).abs() < 1., "{best} for {factor}");
            assert!((strength(&out, best) - 0.5).abs() < 0.06, "{factor}: {}", strength(&out, best));
            assert!(strength(&out, 1000.) < 0.01);
        }
    }

    #[test]
    fn a_click_stays_where_it_was() {
        let sound = Sound::default();
        let mut pcm = vec![0.; 40000];
        pcm[20000] = 0.9;
        pcm[20001] = 0.9;
        sound.set(Config { pitch: 1.2, ..Default::default() });
        let out: Vec<f32> = sound.apply(SamplesBuffer::new(2, RATE, pcm)).collect();
        // The middle of its energy; the vocoder spreads it a little.
        let (sum, all) = out.chunks_exact(2).enumerate().fold((0f64, 0f64), |(s, a), (i, v)| {
            let e = (v[0] as f64).powi(2);
            (s + e * i as f64, a + e)
        });
        assert!((sum / all - 10000.).abs() < 100., "{}", sum / all);
    }

    #[test]
    fn rooms_ring_and_the_circle_turns() {
        let sound = Sound::default();
        *sound.0.rate.lock().unwrap() = RATE;
        sound.set(Config { room: Some((1, 1.8, 0.9)), ..Default::default() });
        wait_for_room(&sound, 1);
        let mut pcm = vec![0.; RATE as usize * 2];
        pcm[..2000].fill(0.5);
        let out: Vec<f32> = sound.apply(SamplesBuffer::new(2, RATE, pcm.clone())).collect();
        let tail = out[40000..60000].iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(tail > 1e-4, "{tail}");
        // Leaving the room while playing goes back to the exact song.
        let mut playing = sound.apply(SamplesBuffer::new(2, RATE, pcm));
        playing.by_ref().take(4096).for_each(drop);
        sound.set(Config::default());
        assert!(playing.skip(20000).all(|v| v == 0.));

        sound.set(Config { circle: Some((0.5, 2.)), ..Default::default() });
        let out: Vec<f32> = sound.apply(tone(500., 2., 0.5)).collect();
        let level = |from: f32, side: usize| {
            let at = (from * RATE as f32) as usize * 2;
            out[at..at + 4000].iter().skip(side).step_by(2).fold(0f32, |m, v| m.max(v.abs()))
        };
        // Right after a quarter of a turn, left after three.
        assert!(level(0.5, 0) < 0.1 && level(0.5, 1) > 0.4, "{} {}", level(0.5, 0), level(0.5, 1));
        assert!(level(1.5, 1) < 0.1 && level(1.5, 0) > 0.4, "{} {}", level(1.5, 0), level(1.5, 1));
    }

    #[test]
    fn switching_while_playing_does_not_click() {
        let sound = Sound::default();
        *sound.0.rate.lock().unwrap() = RATE;
        let mut stage = sound.apply(tone(200., 3., 0.3));
        let mut last = 0f32;
        let mut jump = 0f32;
        for (n, config) in [
            Config { bands: PRESETS[1].bands, ..Default::default() },
            Config { pitch: 1.3, ..Default::default() },
            Config { room: Some((0, 0., 3.)), ..Default::default() },
            Config { circle: Some((3., 5.)), ..Default::default() },
            Config::default(),
        ]
        .into_iter()
        .enumerate()
        {
            let room = config.room;
            sound.set(config);
            if let Some((room, ..)) = room {
                wait_for_room(&sound, room);
            }
            for i in 0..40000 {
                let v = stage.next().unwrap();
                if i % 2 == 0 {
                    jump = jump.max((v - last).abs());
                    last = v;
                }
            }
            assert!(jump < 0.12, "step {n}: {jump}");
        }
    }

    /// Prints the cost: `cargo test --release -p lx-runtime sound::stage::tests::cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cost() {
        for (name, config) in [
            ("nothing", Config::default()),
            ("equalizer", Config { bands: PRESETS[1].bands, ..Default::default() }),
            ("pitch", Config { pitch: 1.2, ..Default::default() }),
            ("room", Config { room: Some((1, 1.8, 0.9)), ..Default::default() }),
        ] {
            let sound = Sound::default();
            *sound.0.rate.lock().unwrap() = RATE;
            let room = config.room;
            let begin = std::time::Instant::now();
            sound.set(config);
            if let Some((room, ..)) = room {
                wait_for_room(&sound, room);
                println!("loading {:?}", begin.elapsed());
            }
            let stage = sound.apply(tone(440., 20., 0.3));
            let begin = std::time::Instant::now();
            let sum: f32 = stage.sum();
            println!("{name}: {:.2} % of one core ({sum})", begin.elapsed().as_secs_f64() / 20. * 100.);
        }
    }
}
