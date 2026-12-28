//! How high the voice in a song sings. Nobody can take a mixed song apart for sure, so this is an estimate: a voice
//! stands in the middle between the speakers, is louder than one instrument, and has many overtones. For every moment
//! each note collects the strength of its overtones, then the smoothest way through the strongest notes is taken.
//! With the voice taken out by a plugin, the rest of the song is known, and what is missing is the voice.
use crate::{
    vst3::voice::{Gives, Splitter},
    Result,
};
use rodio::Source;
use std::path::Path;

const RATE: u32 = 11_025;
/// Samples looked at at once, and transformed with as many zeros behind them.
const LOOK: usize = 1024;
const SIZE: usize = 2048;
const HOP: usize = 256;
/// The lowest note, and how many steps of a fifth of a semitone lie above it.
const LOW: f32 = 45.;
const PARTS: usize = 5;
const STEPS: usize = 38 * PARTS;
const OVERTONES: usize = 10;
/// Milliseconds that a voice may come after its word.
const LATE: f64 = 320.;

/// One note for one part of a word. 60 is the C in the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    pub at: u64,
    pub len: u32,
    pub pitch: u8,
}
pub struct Tune {
    /// Milliseconds from one moment to the next.
    pace: f64,
    /// Note and strength of every moment, 0 where nobody sings.
    path: Vec<(f32, f32)>,
    /// Moments that the voice comes after the words, which the lyrics often show a little early.
    late: isize,
}

/// A transform of `SIZE` complex numbers in place.
struct Wheel {
    turn: Vec<(f32, f32)>,
    look: Vec<f32>,
}
impl Wheel {
    fn new() -> Self {
        let tau = std::f64::consts::TAU;
        Self {
            turn: (0..SIZE / 2).map(|i| { let a = -tau * i as f64 / SIZE as f64; (a.cos() as f32, a.sin() as f32) }).collect(),
            look: (0..LOOK).map(|i| (0.5 - 0.5 * (tau * i as f64 / LOOK as f64).cos()) as f32).collect(),
        }
    }
    fn run(&self, x: &mut [(f32, f32)]) {
        let bits = SIZE.trailing_zeros();
        for i in 0..SIZE {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                x.swap(i, j);
            }
        }
        let mut half = 1;
        while half < SIZE {
            let step = SIZE / half / 2;
            for block in x.chunks_exact_mut(half * 2) {
                let (a, b) = block.split_at_mut(half);
                for i in 0..half {
                    let (c, s) = self.turn[i * step];
                    let t = (b[i].0 * c - b[i].1 * s, b[i].0 * s + b[i].1 * c);
                    b[i] = (a[i].0 - t.0, a[i].1 - t.1);
                    a[i] = (a[i].0 + t.0, a[i].1 + t.1);
                }
            }
            half *= 2;
        }
    }
}

/// Middle and side of the song.
fn read(path: &Path, useless: &dyn Fn() -> bool) -> Result<Option<(Vec<(f32, f32)>, f32)>> {
    let file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut source = rodio::Decoder::builder().with_data(std::io::BufReader::new(file)).with_byte_len(size).build()?;
    let (channels, rate) = (source.channels() as usize, source.sample_rate());
    let few = (rate / RATE).max(1) as usize;
    let mut out = Vec::new();
    'all: loop {
        let mut sum = (0f32, 0f32);
        for _ in 0..few {
            for c in 0..channels {
                let Some(v) = source.next() else { break 'all };
                match c {
                    0 if channels == 1 => sum.0 += v * 2.,
                    0 => sum = (sum.0 + v, sum.1 + v),
                    1 => sum = (sum.0 + v, sum.1 - v),
                    _ => {}
                }
            }
        }
        out.push((sum.0 / few as f32, sum.1 / few as f32));
        if out.len() % 65536 == 0 && useless() {
            return Ok(None);
        }
    }
    Ok(Some((out, rate as f32 / few as f32)))
}

/// The highest place in a transform that is looked at.
fn top(rate: f32) -> usize {
    ((5000. / rate * SIZE as f32) as usize).min(SIZE / 2 - 2)
}
/// How loud every pitch is in the middle and at the side.
fn spectrum(wheel: &Wheel, near: impl Iterator<Item = (f32, f32)>, rate: f32, room: &mut Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    room.clear();
    room.extend(near.zip(&wheel.look).map(|(v, w)| (v.0 * w, v.1 * w)));
    room.resize(SIZE, (0., 0.));
    wheel.run(room);
    // Two real signals at once: the middle is the even part, the side the odd one.
    let level = |i: usize| {
        let (a, b) = (room[i], room[SIZE - i]);
        (((a.0 + b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt(), ((a.1 + b.1).powi(2) + (b.0 - a.0).powi(2)).sqrt())
    };
    (0..=top(rate) + 1).map(|i| if i < 2 { (0., 0.) } else { level(i) }).collect()
}
/// How strong each note is at one moment.
fn salience(wheel: &Wheel, near: &[(f32, f32)], rate: f32, room: &mut Vec<(f32, f32)>) -> Vec<f32> {
    let all = spectrum(wheel, near.iter().copied(), rate, room);
    strengths(&all.iter().map(|(middle, side)| (middle - side).max(0.)).collect::<Vec<_>>(), rate)
}
fn strengths(levels: &[f32], rate: f32) -> Vec<f32> {
    let top = levels.len() - 2;
    let loudest = levels.iter().copied().fold(0., f32::max);
    let mut out = vec![0f32; STEPS];
    if loudest < 0.02 {
        return out;
    }
    for i in 10..=top {
        let (l, m, r) = (levels[i - 1], levels[i], levels[i + 1]);
        if m < loudest * 0.008 || m < l || m <= r {
            continue;
        }
        // The top of the hill lies between the bins.
        let (a, b, c) = (l.max(1e-9).ln(), m.ln(), r.max(1e-9).ln());
        let bend = a - 2. * b + c;
        let at = i as f32 + if bend < 0. { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0. };
        let note = 69. + 12. * (at * rate / SIZE as f32 / 440.).log2();
        let force = m.sqrt();
        for h in 1..=OVERTONES {
            let step = (note - 12. * (h as f32).log2() - LOW) * PARTS as f32;
            if step < -2. {
                break;
            }
            let weight = force * 0.82f32.powi(h as i32 - 1);
            for s in (step - 2.).ceil().max(0.) as usize..=((step + 2.).floor().max(0.) as usize).min(STEPS - 1) {
                let far = s as f32 - step;
                if far.abs() <= 2.5 {
                    out[s] += weight * (far / 2.5 * std::f32::consts::FRAC_PI_2).cos().powi(2);
                }
            }
        }
    }
    out
}

/// The smoothest way through the strongest notes. `centre` is about how high the singer is.
fn way(frames: &[Vec<f32>], centre: Option<f32>) -> Vec<(f32, f32)> {
    /// A voice slides this far from one moment to the next, or jumps to another note.
    const SLIDE: usize = 6;
    if frames.is_empty() {
        return vec![];
    }
    let like: Vec<f32> = (0..STEPS)
        .map(|s| centre.map_or(0., |c| -0.5 * ((LOW + s as f32 / PARTS as f32 - c) / 9.).powi(2) * 0.6))
        .collect();
    let mut best = vec![0f32; STEPS];
    let mut from: Vec<Vec<u16>> = Vec::with_capacity(frames.len());
    for frame in frames {
        let peak = frame.iter().copied().fold(1e-6, f32::max);
        let (top, high) = best.iter().enumerate().fold((0, f32::MIN), |m, (i, v)| if *v > m.1 { (i, *v) } else { m });
        let mut next = vec![0f32; STEPS];
        let mut back = vec![0u16; STEPS];
        for s in 0..STEPS {
            let (mut b, mut at) = (high - 1.1, top);
            for p in s.saturating_sub(SLIDE)..=(s + SLIDE).min(STEPS - 1) {
                let v = best[p] - 0.05 * s.abs_diff(p) as f32;
                if v > b {
                    (b, at) = (v, p);
                }
            }
            next[s] = b + frame[s] / peak + like[s];
            back[s] = at as u16;
        }
        best = next;
        from.push(back);
    }
    let mut s = (0..STEPS).max_by(|a, b| best[*a].total_cmp(&best[*b])).unwrap_or(0);
    let mut out = vec![(0., 0.); frames.len()];
    for (i, back) in from.iter().enumerate().rev() {
        out[i] = (LOW + s as f32 / PARTS as f32, frames[i][s]);
        s = back[s] as usize;
    }
    out
}
fn middle(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Listens to the parts of a song in which somebody sings. `words` are the times of its words, if they are known.
pub fn hear(path: &Path, spans: &[(u64, u64)], words: &[(u64, u64)], useless: &dyn Fn() -> bool) -> Result<Option<Tune>> {
    let Some((sound, rate)) = read(path, useless)? else { return Ok(None) };
    Ok(follow(&sound, rate, spans, useless).map(|mut tune| {
        tune.late = tune.delay(words);
        tune
    }))
}
fn follow(sound: &[(f32, f32)], rate: f32, spans: &[(u64, u64)], useless: &dyn Fn() -> bool) -> Option<Tune> {
    let wheel = Wheel::new();
    let mut room = Vec::with_capacity(SIZE);
    let mut frame = |i: usize| {
        let start = (i * HOP).saturating_sub(LOOK / 2);
        salience(&wheel, &sound[start..(start + LOOK).min(sound.len())], rate, &mut room)
    };
    along(sound.len().saturating_sub(LOOK) / HOP + 1, HOP as f64 * 1000. / rate as f64, &mut frame, spans, useless)
}
/// The tune from what every moment holds. There are `count` of them, `pace` milliseconds apart.
fn along(count: usize, pace: f64, frame: &mut dyn FnMut(usize) -> Vec<f32>, spans: &[(u64, u64)], useless: &dyn Fn() -> bool) -> Option<Tune> {
    let mut parts: Vec<(usize, Vec<Vec<f32>>)> = Vec::new();
    let mut done = 0;
    for (from, to) in spans {
        // A moment is the middle of what is looked at.
        let first = ((*from as f64 / pace) as usize).saturating_sub(4).max(done);
        let last = (((*to as f64 + LATE) / pace) as usize + 2).min(count);
        if useless() {
            return None;
        }
        let frames: Vec<Vec<f32>> = (first..last).map(&mut *frame).collect();
        done = done.max(last);
        parts.push((first, frames));
    }
    let heard = |v: &[(f32, f32)]| {
        let loud = middle(v.iter().map(|p| p.1).collect()).unwrap_or(0.);
        middle(v.iter().filter(|p| p.1 >= loud).map(|p| p.0).collect())
    };
    let first: Vec<(f32, f32)> = parts.iter().flat_map(|(_, f)| way(f, None)).collect();
    let centre = heard(&first);
    let mut path = vec![(0., 0.); done];
    for (from, frames) in &parts {
        // Some lines are sung higher than others.
        for (i, p) in way(frames, centre).into_iter().enumerate() {
            path[from + i] = p;
        }
    }
    // Not every singer and every band is tuned to 440 Hz.
    let (mut x, mut y) = (0f32, 0f32);
    for (note, force) in path.iter().filter(|p| p.1 > 0.) {
        let a = note.fract() * std::f32::consts::TAU;
        (x, y) = (x + a.cos() * force, y + a.sin() * force);
    }
    let off = y.atan2(x) / std::f32::consts::TAU;
    path.iter_mut().filter(|p| p.0 > 0.).for_each(|p| p.0 -= off);
    Some(Tune { pace, path, late: 0 })
}

/// The voice alone, as strengths of notes. Kept for a song, so that other lyrics or times need no second hearing.
pub struct Score {
    pace: f64,
    frames: Vec<Option<(f32, Box<[u8]>)>>,
    pub gives: Gives,
    /// Seconds that the plugin is later than it says.
    pub extra: f64,
    /// Part of the song that the plugin took out where somebody sings and where nobody does.
    pub sung: f32,
    pub rest: f32,
}
impl Score {
    /// The plugin did find a voice: it took out more where somebody sings than elsewhere, or simply most of it. Songs
    /// also have voices between the lines, and there may be nothing else to hear there.
    pub fn works(&self) -> bool {
        self.sung > 0.02 && (self.sung > self.rest * 1.25 || self.sung > 0.4 && (self.gives == Gives::Band || self.sung < 0.9))
    }
    /// How much of these lines was heard, from 0 to 1.
    pub fn covers(&self, spans: &[(u64, u64)]) -> f32 {
        let (mut all, mut here) = (0usize, 0usize);
        for (from, to) in spans {
            let place = |t: u64| ((t as f64 / self.pace) as usize).min(self.frames.len());
            all += place(*to) - place(*from);
            here += self.frames[place(*from)..place(*to)].iter().filter(|f| f.is_some()).count();
        }
        if all == 0 { 1. } else { here as f32 / all as f32 }
    }
    /// Like `hear`.
    pub fn tune(&self, spans: &[(u64, u64)], words: &[(u64, u64)]) -> Option<Tune> {
        let mut frame = |i: usize| match self.frames.get(i) {
            Some(Some((most, all))) => all.iter().map(|v| *v as f32 * most / 255.).collect(),
            _ => vec![0.; STEPS],
        };
        along(self.frames.len(), self.pace, &mut frame, spans, &|| false).map(|mut tune| {
            tune.late = tune.delay(words);
            tune
        })
    }
    fn put(&mut self, i: usize, notes: &[f32]) {
        let most = notes.iter().copied().fold(0., f32::max);
        if let Some(place) = self.frames.get_mut(i) {
            *place = Some((most, notes.iter().map(|v| if most > 0. { (v / most * 255.).round() as u8 } else { 0 }).collect()));
        }
    }
}

/// What a plugin leaves of a song, next to the song: middle and side of both.
type Pair = [f32; 4];
/// Seconds that are heard before it is decided what the plugin gives and how late it really is.
const TRIAL: f32 = 7.;
struct Ear<'a> {
    wheel: Wheel,
    rate: f32,
    few: i64,
    sum: Pair,
    /// Place of the first of `near` in the song, and what came since.
    base: usize,
    near: Vec<Pair>,
    decided: bool,
    known: Option<(Gives, f64)>,
    spans: &'a [(u64, u64)],
    power: [[f64; 2]; 2],
    room: Vec<(f32, f32)>,
}
impl Ear<'_> {
    fn hear(&mut self, at: i64, [l, r, a, b]: Pair, score: &mut Score) {
        for (sum, v) in self.sum.iter_mut().zip([l + r, l - r, a + b, a - b]) {
            *sum += v / self.few as f32;
        }
        if at % self.few != self.few - 1 {
            return;
        }
        let (at, pair) = ((at / self.few) as usize, std::mem::take(&mut self.sum));
        if at != self.base + self.near.len() {
            // The song was left out up to here.
            self.look(score, true);
            (self.base, self.near) = (at, vec![]);
        }
        self.near.push(pair);
        if self.decided && self.near.len() >= LOOK * 4 {
            self.look(score, false);
        }
    }
    /// Turns what is here into notes. What the next moments need again stays.
    fn look(&mut self, score: &mut Score, end: bool) {
        if !self.decided || self.near.len() < LOOK {
            return;
        }
        let first = (self.base + LOOK / 2).div_ceil(HOP);
        let first = if self.base == 0 { 0 } else { first };
        let mut i = first;
        loop {
            let start = (i * HOP).saturating_sub(LOOK / 2) - self.base;
            if start + LOOK > self.near.len() {
                break;
            }
            let part = &self.near[start..start + LOOK];
            let song = spectrum(&self.wheel, part.iter().map(|p| (p[0], p[1])), self.rate, &mut self.room);
            let left = spectrum(&self.wheel, part.iter().map(|p| (p[2], p[3])), self.rate, &mut self.room);
            let voice = |s: f32, o: f32| if score.gives == Gives::Voice { o } else { (s - o).max(0.) };
            // Other singers stand at the side.
            let levels: Vec<f32> = song.iter().zip(&left).map(|(s, o)| (voice(s.0, o.0) - voice(s.1, o.1)).max(0.)).collect();
            let time = (i as f64 * score.pace) as u64;
            let sings = self.spans.iter().any(|(from, to)| time >= *from && time < *to);
            // Lines seldom end where the lyrics say.
            let edge = !sings && self.spans.iter().any(|(from, to)| time + 400 >= *from && time < *to + 400);
            let mut none = [0.; 2];
            let power = if edge { &mut none } else { &mut self.power[sings as usize] };
            for i in (150. / self.rate * SIZE as f32) as usize..song.len() {
                power[0] += song[i].0.powi(2) as f64;
                power[1] += levels[i].powi(2) as f64;
            }
            score.put(i, &strengths(&levels, self.rate));
            i += 1;
        }
        let part = |p: [f64; 2]| if p[0] > 0. { (p[1] / p[0]) as f32 } else { 0. };
        (score.rest, score.sung) = (part(self.power[0]), part(self.power[1]));
        let keep = (i * HOP).saturating_sub(LOOK / 2).max(self.base);
        if !end {
            self.near.drain(..(keep - self.base).min(self.near.len()));
            self.base = keep;
        }
    }
}
/// What a plugin gives, from the bass, which no voice has. `None` in a song without one.
fn gives(near: &[Pair], rate: f32) -> Option<Gives> {
    let soft = 1. - (-std::f32::consts::TAU * 70. / rate).exp();
    let (mut low, mut power) = ([[0f32; 4]; 2], [0f64; 3]);
    for p in near {
        for (low, v) in low.iter_mut().zip([p[0], p[2]]) {
            let mut v = v;
            for step in low.iter_mut() {
                *step += (v - *step) * soft;
                v = *step;
            }
        }
        power[0] += (low[0][3] as f64).powi(2);
        power[1] += (low[1][3] as f64).powi(2);
        power[2] += (p[0] as f64).powi(2);
    }
    (power[0] > power[2] * 0.002 && power[0] > 0.).then(|| if power[1] > power[0] * 0.25 { Gives::Band } else { Gives::Voice })
}
/// The same from the places where nobody sings: there a voice is silent. `sings` for each of `near`.
fn gives_between(near: &[Pair], sings: impl Fn(usize) -> bool) -> Option<Gives> {
    let (mut song, mut left, mut n, mut all) = (0f64, 0f64, 0usize, 0f64);
    for (i, p) in near.iter().enumerate() {
        let power = (p[0] as f64).powi(2);
        all += power;
        if !sings(i) {
            (song, left, n) = (song + power, left + (p[2] as f64).powi(2), n + 1);
        }
    }
    let loud = n > 0 && song / n as f64 > all / near.len() as f64 * 0.01 && song > 0.;
    loud.then(|| if left > song * 0.2 { Gives::Band } else { Gives::Voice })
}
/// The same from the sides: a singer stands in the middle and alone is far less wide than the song. One that does
/// nothing counts as giving the band, so that the song is heard.
fn gives_by_width(near: &[Pair]) -> Option<Gives> {
    let [middle, side, m, s] = near.iter().fold([0f64; 4], |sum, p| std::array::from_fn(|k| sum[k] + (p[k] as f64).powi(2)));
    (side > middle * 0.002 && m > 0.).then(|| if s / m > side / middle * 0.5 { Gives::Band } else { Gives::Voice })
}
/// Seconds that `near` has the plugin later than the song.
fn lateness(near: &[Pair], rate: f32) -> f64 {
    const EARLY: isize = 64;
    let most = (rate * 0.2) as isize;
    // The loudest four seconds.
    let long = ((rate * 4.) as usize).min(near.len().saturating_sub((most + EARLY) as usize));
    let power = |from: usize| near[from..from + long].iter().step_by(8).map(|p| (p[2] * p[2]) as f64).sum::<f64>();
    let last = near.len().saturating_sub(long + most as usize);
    if long < rate as usize || last <= EARLY as usize {
        return 0.;
    }
    let from = (EARLY as usize..last).step_by(rate as usize / 2).max_by(|a, b| power(*a).total_cmp(&power(*b))).unwrap_or(EARLY as usize);
    let like = |late: isize| -> f64 {
        let out = &near[from.saturating_add_signed(late)..][..long];
        near[from..from + long].iter().zip(out).map(|(a, b)| a[0] * b[2]).sum::<f32>() as f64
    };
    let all: Vec<f64> = (-EARLY..=most).map(like).collect();
    let best = (0..all.len()).max_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap_or(0);
    let (here, size) = (all[EARLY as usize], |k: usize| near[from..from + long].iter().map(|p| (p[k] * p[k]) as f64).sum::<f64>().sqrt());
    if best == 0 || best + 1 >= all.len() || all[best] < 0.25 * size(0) * size(2) || all[best] < here * 1.1 {
        return 0.;
    }
    let (a, b, c) = (all[best - 1], all[best], all[best + 1]);
    let bend = a - 2. * b + c;
    (best as f64 - EARLY as f64 + if bend < 0. { 0.5 * (a - c) / bend } else { 0. }) / rate as f64
}

/// A plugin with its knobs, a song, and the lines that are sung in it.
pub struct Apart<'a> {
    pub plugin: (String, Option<serde_json::Value>),
    pub song: &'a Path,
    pub spans: &'a [(u64, u64)],
    /// Begins here, where the song is played now, in milliseconds.
    pub from: u64,
    /// What was found out before about this plugin.
    pub known: Option<(Gives, f64)>,
}
/// Before the first line of a part, so that the plugin finds into the song, and after the last.
const RUN_UP: u64 = 1500;
impl Apart<'_> {
    /// The parts of the song that are wanted, in samples, the one that is played now first.
    fn parts(&self, rate: u32, few: i64) -> Vec<(i64, i64)> {
        let mut all: Vec<(u64, u64)> = Vec::new();
        for (from, to) in self.spans {
            let (from, to) = (from.saturating_sub(RUN_UP), to + LATE as u64 + 300);
            match all.last_mut() {
                Some(last) if from <= last.1 + 1000 => last.1 = last.1.max(to),
                _ => all.push((from, to)),
            }
        }
        let start = self.from.saturating_sub(RUN_UP);
        let mut parts: Vec<(u64, u64)> = all.iter().filter(|p| p.1 > start).map(|p| (p.0.max(start), p.1)).collect();
        parts.extend(all.iter().filter(|p| p.0 < start).map(|p| (p.0, p.1.min(start + RUN_UP))));
        let place = |ms: u64| (ms as i64 * rate as i64 / 1000) / few * few;
        parts.iter().map(|p| (place(p.0), place(p.1))).collect()
    }
    /// `news` is told how far it is, from 0 to 1, with what is known by then.
    pub fn listen(&self, useless: &dyn Fn() -> bool, news: &mut dyn FnMut(f32, &Score)) -> Result<Option<Score>> {
        let open = || -> Result<_> {
            let file = std::fs::File::open(self.song)?;
            let size = file.metadata()?.len();
            Ok(rodio::Decoder::builder().with_data(std::io::BufReader::new(file)).with_byte_len(size).build()?)
        };
        let source = open()?;
        let (channels, rate) = (source.channels() as usize, source.sample_rate());
        let few = (rate / RATE).max(1) as i64;
        drop(source);
        let low = rate as f32 / few as f32;
        let parts = self.parts(rate, few);
        let long: i64 = parts.iter().map(|p| p.1 - p.0).sum::<i64>().max(1);
        let last = parts.iter().map(|p| p.1).max().unwrap_or(0);
        let mut known = self.known;
        'again: loop {
            let (gives_now, extra) = known.unwrap_or((Gives::Band, 0.));
            let mut splitter = Splitter::start(&self.plugin.0, self.plugin.1.clone(), rate, (extra * rate as f64).round() as isize)?;
            let mut score = Score { pace: HOP as f64 * 1000. / low as f64, frames: vec![], gives: gives_now, extra, sung: 0., rest: 0. };
            score.frames.resize_with((last / few) as usize / HOP + 1, || None);
            let mut ear = Ear {
                wheel: Wheel::new(), rate: low, few, sum: [0.; 4], base: usize::MAX / 2, near: vec![], decided: known.is_some(), known,
                spans: self.spans, power: Default::default(), room: Vec::with_capacity(SIZE),
            };
            let (mut source, mut at, mut done) = (open()?, 0i64, 0i64);
            for (from, to) in &parts {
                if *from < at {
                    (source, at) = (open()?, 0);
                }
                while at < *to {
                    let Some(l) = source.next() else { break };
                    let mut r = l;
                    for c in 1..channels {
                        let v = source.next().unwrap_or(0.);
                        if c == 1 {
                            r = v;
                        }
                    }
                    if at >= *from {
                        splitter.feed(at, l, r, &mut |at, pair| ear.hear(at, pair, &mut score))?;
                        done += 1;
                    }
                    at += 1;
                    if at % (rate as i64 / 2) != 0 {
                        continue;
                    }
                    if useless() {
                        return Ok(None);
                    }
                    if !ear.decided && ear.near.len() as f32 > TRIAL * low {
                        if self.decide(&mut ear, &mut score) {
                            known = ear.known;
                            continue 'again;
                        }
                        news(done as f32 / long as f32, &score);
                    } else if ear.decided && at % (rate as i64 * 8) == 0 {
                        ear.look(&mut score, false);
                        news(done as f32 / long as f32, &score);
                    }
                }
                // The pieces before the next part are not next to each other.
                splitter.end(&mut |at, pair| ear.hear(at, pair, &mut score))?;
                if !ear.decided && self.decide(&mut ear, &mut score) {
                    known = ear.known;
                    continue 'again;
                }
                ear.look(&mut score, false);
            }
            return Ok(Some(score));
        }
    }
    /// True when it has to begin again, because the plugin is later than it says.
    fn decide(&self, ear: &mut Ear, score: &mut Score) -> bool {
        let extra = if ear.known.is_none() { lateness(&ear.near, ear.rate) } else { 0. };
        let sings = |i: usize| {
            let time = ((ear.base + i) as f64 * 1000. / ear.rate as f64) as u64;
            self.spans.iter().any(|(from, to)| time + 400 >= *from && time < *to + 400)
        };
        let kind = gives(&ear.near, ear.rate).or_else(|| gives_between(&ear.near, sings)).or_else(|| gives_by_width(&ear.near)).unwrap_or(score.gives);
        (score.gives, ear.decided, ear.known) = (kind, true, Some((kind, extra)));
        extra.abs() > 0.0004
    }
}

impl Tune {
    /// Milliseconds that the words have to be moved to be there with the voice. A voice speaks a little before it sings.
    pub fn behind(&self) -> u64 {
        (self.late as f64 * self.pace - 60.).max(0.) as u64
    }
    /// Most words are one note. So the words fit best where the notes inside them change least.
    fn delay(&self, words: &[(u64, u64)]) -> isize {
        let fits = |late: isize| -> f32 {
            words
                .iter()
                .map(|(from, to)| {
                    let place = |t: u64| ((t as f64 / self.pace).round() as isize + late).clamp(0, self.path.len() as isize) as usize;
                    let (a, b) = (place(*from), place(*to));
                    if b < a + 4 {
                        return 0.;
                    }
                    let part = &self.path[a..b];
                    let usual = middle(part.iter().map(|p| p.0).collect()).unwrap_or(0.);
                    part.iter().filter(|p| (p.0 - usual).abs() < 0.8).map(|p| p.1).sum()
                })
                .sum()
        };
        let most = (LATE / self.pace) as isize;
        let all: Vec<(isize, f32)> = (-most / 3..=most).map(|late| (late, fits(late))).collect();
        all.into_iter().fold((0, fits(0) * 1.005), |best, one| if one.1 > best.1 { one } else { best }).0
    }
    /// The notes between two times. `word` is one word, which is sung as a whole; else a line with pauses in it.
    pub fn notes(&self, from: u64, to: u64, word: bool) -> Vec<Note> {
        let place = |t: u64| ((t as f64 / self.pace).round() as isize + self.late).clamp(0, self.path.len() as isize) as usize;
        let (a, b) = (place(from), place(to).max(place(from) + 1).min(self.path.len()));
        if a >= b {
            return vec![];
        }
        let part = &self.path[a..b];
        let loud = part.iter().map(|p| p.1).fold(0., f32::max);
        if loud <= 0. {
            return vec![];
        }
        // Moments that belong together: the same note, after each one asked its neighbours.
        let notes: Vec<Option<u8>> = (0..part.len())
            .map(|i| {
                let near = &part[i.saturating_sub(2)..(i + 3).min(part.len())];
                (part[i].1 > loud * if word { 0.05 } else { 0.3 }).then(|| middle(near.iter().map(|p| p.0).collect()).unwrap_or(0.).round().clamp(0., 127.) as u8)
            })
            .collect();
        let mut runs: Vec<(usize, usize, Option<u8>)> = Vec::new();
        for (i, n) in notes.iter().enumerate() {
            match runs.last_mut() {
                Some(r) if r.2 == *n => r.1 = i + 1,
                _ => runs.push((i, i + 1, *n)),
            }
        }
        // Slides and shakes of a voice are no notes of their own.
        let least = (110. / self.pace).round() as usize;
        while runs.len() > 1 {
            let (n, short) = runs.iter().enumerate().map(|(n, r)| (n, r.1 - r.0)).min_by_key(|r| r.1).unwrap();
            if short >= least {
                break;
            }
            let (from, to, _) = runs.remove(n);
            let size = |r: Option<&(usize, usize, Option<u8>)>| r.map_or(0, |r| r.1 - r.0);
            let before = n > 0 && size(runs.get(n - 1)) >= size(runs.get(n));
            if before { runs[n - 1].1 = to } else { runs[n].0 = from }
            // The two beside it may be the same note.
            if n > 0 && n < runs.len() && runs[n - 1].2 == runs[n].2 {
                runs[n - 1].1 = runs[n].1;
                runs.remove(n);
            }
        }
        let time = |i: usize| (((a + i) as f64 - self.late as f64).max(0.) * self.pace) as u64;
        let (first, last) = (from, to.max(from + 1));
        runs.iter()
            .enumerate()
            .filter_map(|(n, r)| {
                let at = if n == 0 { first } else { time(r.0) };
                let end = if n + 1 == runs.len() { last } else { time(r.1) };
                Some(Note { at, len: end.saturating_sub(at).max(1) as u32, pitch: r.2? })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice with vibrato and the overtones of a vowel in the middle, a band around it.
    fn song(tune: &[f32], each: f32, rate: f32, shift: f32) -> Vec<(f32, f32)> {
        let tau = std::f32::consts::TAU;
        let hz = |n: f32| 440. * 2f32.powf((n + shift - 69.) / 12.);
        let mut phase = 0f32;
        let mut noise = 1u32;
        (0..(tune.len() as f32 * each * rate) as usize)
            .map(|i| {
                let t = i as f32 / rate;
                let n = (t / each) as usize;
                let into = t - n as f32 * each;
                let f = hz(tune[n.min(tune.len() - 1)] + 0.4 * (tau * 5.5 * t).sin());
                phase += f / rate;
                let swell = (into * 25.).min(1.) * ((each - into) * 25.).min(1.);
                let voice: f32 = (1..=12).map(|h| {
                    let at = f * h as f32;
                    // The mouth makes some overtones louder than the note itself.
                    let mouth = (-((at - 700.) / 350.).powi(2)).exp() + 0.5 * (-((at - 1500.) / 500.).powi(2)).exp() + 0.12;
                    if at > 5000. { 0. } else { mouth * (tau * phase * h as f32).sin() }
                }).sum::<f32>() * 0.25 * swell;
                let bar = (t / 2.) as usize % 4;
                let chord = [[48., 52., 55.], [45., 48., 52.], [53., 57., 60.], [55., 59., 62.]][bar];
                let band = |k: usize| (1..=5).map(|h| (tau * hz(chord[k] + 12.) * h as f32 * t).sin() / (h * h) as f32).sum::<f32>() * 0.1;
                let bass = (tau * hz(chord[0] - 12.) * t).sin() * 0.25;
                noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                let drum = (noise as f32 / u32::MAX as f32 - 0.5) * (-(t % 0.5) * 30.).exp() * 0.4;
                let (left, right) = (band(0) + 0.4 * band(1), band(2) + 0.6 * band(1));
                let middle = voice + bass + drum;
                (2. * middle + left + right, left - right)
            })
            .collect()
    }

    #[test]
    fn tells_the_band_from_the_voice() {
        let rate = 11025.;
        // Sings from the second second on, over a tone at the left, so high that it does not give the plugin away.
        let song = |i: usize| {
            let t = i as f32 / rate * std::f32::consts::TAU;
            let (voice, band) = (if i > 11025 { (t * 330.).sin() * 0.3 } else { 0. }, (t * 500.).sin() * 0.1);
            ([voice * 2. + band, band], [band, band], [voice * 2., 0.])
        };
        let near = |voice: bool, from: usize| -> Vec<Pair> {
            (from..33075).map(song).map(|(s, b, v)| { let o = if voice { v } else { b }; [s[0], s[1], o[0], o[1]] }).collect()
        };
        for voice in [false, true] {
            let right = Some(if voice { Gives::Voice } else { Gives::Band });
            assert_eq!(gives(&near(voice, 0), rate), None, "there is no bass");
            assert_eq!(gives_between(&near(voice, 0), |i| i > 11025), right);
            assert_eq!(gives_between(&near(voice, 12000), |_| true), None);
            assert_eq!(gives_by_width(&near(voice, 12000)), right);
        }
        let nothing: Vec<Pair> = (12000..33075).map(|i| { let s = song(i).0; [s[0], s[1], s[0], s[1]] }).collect();
        assert_eq!(gives_by_width(&nothing), Some(Gives::Band));
    }
    #[test]
    fn hears_a_voice_over_a_band() {
        let tune = [60., 62., 64., 67., 64., 62., 69., 67., 72., 71., 67., 64., 65., 64., 62., 60., 57., 60., 64., 62.];
        for (shift, up) in [(0., 0.), (0.3, 0.), (0., -5.)] {
            let high: Vec<f32> = tune.iter().map(|n| n + up).collect();
            let sound = song(&high, 0.4, RATE as f32, shift);
            let heard = follow(&sound, RATE as f32, &[(0, 4000), (4000, 8000)], &|| false).unwrap();
            let found: Vec<Vec<u8>> = (0..tune.len() as u64).map(|i| heard.notes(i * 400, i * 400 + 400, true).iter().map(|n| n.pitch).collect()).collect();
            let right = found.iter().zip(&high).filter(|(f, n)| f.len() == 1 && f[0] as f32 == **n).count();
            assert!(right >= 18, "{right} of 20, {shift} {up}: {found:?}");
        }
        // Words that come too early are found out.
        let sound = song(&tune, 0.4, RATE as f32, 0.);
        let heard = follow(&sound, RATE as f32, &[(0, 8000)], &|| false).unwrap();
        for early in [0u64, 100, 230] {
            let words: Vec<_> = (0..20u64).map(|i| ((i * 400).saturating_sub(early), (i * 400 + 400).saturating_sub(early))).collect();
            let late = heard.delay(&words) as f64 * heard.pace;
            assert!((late - early as f64).abs() < 50., "{early}: {late}");
        }
        assert!(follow(&[], RATE as f32, &[(0, 1000)], &|| false).unwrap().notes(0, 500, true).is_empty());
        assert!(follow(&vec![(0., 0.); 30000], RATE as f32, &[(0, 1000)], &|| false).unwrap().notes(0, 500, true).is_empty());
        assert!(follow(&vec![(0., 0.); 30000], RATE as f32, &[(0, 1000)], &|| true).is_none());
    }
    #[test]
    fn one_word_may_have_two_notes() {
        let sound = song(&[60., 64., 64., 60.], 0.5, RATE as f32, 0.);
        let heard = follow(&sound, RATE as f32, &[(0, 2000)], &|| false).unwrap();
        let notes = heard.notes(0, 1000, true);
        assert_eq!(notes.iter().map(|n| n.pitch).collect::<Vec<_>>(), [60, 64], "{notes:?}");
        assert!((notes[1].at as i64 - 500).abs() < 80 && notes[0].at == 0 && notes[1].at + notes[1].len as u64 == 1000, "{notes:?}");
    }
    /// A real plugin and a real song: `LX_VST3_HOST_PATH`, `LX_VST3_TEST_PLUGIN`, `LX_SING`, and in `LX_SING_SPANS` the
    /// seconds in which somebody sings, such as `10-17,20-27`.
    #[test]
    #[ignore]
    fn a_plugin_finds_the_voice() {
        use crate::vst3::{voice::Remover, Found};
        let var = |k: &str| std::env::var(k).unwrap();
        let spans: Vec<(u64, u64)> = var("LX_SING_SPANS").split(',').filter_map(|p| p.split_once('-')).map(|(a, b)| (a.parse::<u64>().unwrap() * 1000, b.parse::<u64>().unwrap() * 1000)).collect();
        let dir = std::env::temp_dir().join(format!("lx-voice-{}", std::process::id()));
        let path = var("LX_VST3_TEST_PLUGIN");
        let remover = Remover::open(dir.clone());
        remover.choose(Some(&Found { path: path.clone(), name: "test".into(), ..Default::default() })).unwrap();
        let plugin = loop {
            assert!(remover.rack().view().error.is_none(), "{:?}", remover.rack().view().error);
            match remover.plugin() {
                Some(plugin) => break plugin,
                None => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
        };
        let song = var("LX_SING");
        let state = if std::env::var_os("LX_SING_RAW").is_some() { None } else { plugin.1 };
        let part = Apart { plugin: (path, state), song: Path::new(&song), spans: &spans, from: spans[0].0 + 3000, known: None };
        let start = std::time::Instant::now();
        let score = part.listen(&|| false, &mut |done, score| println!("{:.0}% {:?} covers {:.2}", done * 100., score.gives, score.covers(&spans))).unwrap().unwrap();
        println!("{:?} extra {:.4} s, sung {:.3} rest {:.3} works {} in {:?}", score.gives, score.extra, score.sung, score.rest, score.works(), start.elapsed());
        assert!(score.covers(&spans) > 0.99);
        let (mix, clean) = (hear(Path::new(&song), &spans, &[], &|| false).unwrap().unwrap(), score.tune(&spans, &[]).unwrap());
        for (from, to) in &spans {
            for (name, tune) in [("mix  ", &mix), ("voice", &clean)] {
                println!("{name} {}", tune.notes(*from, *to, false).iter().map(|n| format!("{}:{}", n.pitch, n.len)).collect::<Vec<_>>().join(" "));
            }
        }
        remover.rack().close();
        let _ = std::fs::remove_dir_all(dir);
    }
    /// Prints the notes of a file: `LX_SING="a.flac"`, `LX_SING_WORDS` a file with the start and end of a word in every
    /// line, an empty line after each line of the song.
    #[test]
    #[ignore]
    fn notes_of_a_file() {
        let text = std::fs::read_to_string(std::env::var("LX_SING_WORDS").unwrap()).unwrap();
        let word = |l: &str| l.split_once(' ').and_then(|(a, b)| Some((a.parse().ok()?, b.trim().parse().ok()?)));
        let lines: Vec<Vec<(u64, u64)>> = text.replace('\r', "").split("\n\n").map(|p| p.lines().filter_map(word).collect::<Vec<_>>()).filter(|l| !l.is_empty()).collect();
        let spans: Vec<_> = lines.iter().map(|l| (l[0].0, l[l.len() - 1].1)).collect();
        let start = std::time::Instant::now();
        let tune = hear(Path::new(&std::env::var("LX_SING").unwrap()), &spans, &lines.concat(), &|| false).unwrap().unwrap();
        println!("late {} ms, {:?}", tune.late as f64 * tune.pace, start.elapsed());
        for l in &lines {
            let words: Vec<String> = l.iter().map(|w| tune.notes(w.0, w.1, true).iter().map(|n| format!("{}:{}", n.pitch, n.len)).collect::<Vec<_>>().join(",")).collect();
            println!("# {}", words.join(" "));
        }
    }
}
