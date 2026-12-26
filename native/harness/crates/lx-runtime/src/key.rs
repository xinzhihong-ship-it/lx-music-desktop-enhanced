//! The key of a song, and where it changes. Port of the original's analysis: the strength of the
//! twelve notes in windows of twelve seconds, compared with the profiles of Krumhansl and Kessler.
//! The window is a sum of steps here, so every sample is only looked at once.
use crate::{library::Song, store::{self, Store}, Result};
use rodio::Source;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Notes from C to B are 0 to 11.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// Second at which it starts.
    pub at: f64,
    pub note: u8,
    pub minor: bool,
    pub sure: f32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    User,
    Library,
    Analysis,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keys {
    /// Where the segments come from.
    pub origin: Origin,
    pub segments: Vec<Segment>,
    /// The one key that fits all of the song best.
    #[serde(default)]
    pub whole: Option<Segment>,
    /// The one key that the user chose for all of the song.
    #[serde(default)]
    pub own: Option<Segment>,
    /// One key for all of the song, or its segments, once the user changed something in this song.
    #[serde(default)]
    pub united: Option<bool>,
    /// What was heard, while `segments` are those of the user.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<Segment>,
    /// The user wants what was found, and keeps the own choice for later.
    #[serde(default)]
    pub auto: bool,
}
impl Keys {
    pub fn new(origin: Origin, segments: Vec<Segment>) -> Self {
        Self { origin, segments, whole: None, own: None, united: None, found: Vec::new(), auto: false }
    }
    /// The one key for all of the song. Without an own choice or an answer, the one that lasts longest.
    pub fn one(&self) -> Option<Segment> {
        self.own.or(self.whole).or_else(|| {
            let last = self.segments.last()?.at;
            let lasts = |k: &Segment| -> f64 {
                let ends = self.segments.iter().skip(1).map(|s| s.at).chain([last + 20.]);
                self.segments.iter().zip(ends).filter(|(s, _)| (s.note, s.minor) == (k.note, k.minor)).map(|(s, end)| end - s.at).sum()
            };
            // The earlier one if two last equally long.
            let found = self.segments.iter().rev().max_by(|a, b| lasts(a).total_cmp(&lasts(b)))?;
            Some(Segment { at: 0., ..*found })
        })
    }
    /// The user chose something in this song.
    pub fn is_own(&self) -> bool {
        self.origin == Origin::User || self.own.is_some()
    }
    /// Only what the user chose, for all of the song and for its segments. Where one of them was never
    /// set, it follows from the other and not from what was heard.
    pub fn by_hand(&self) -> Self {
        let mine = if self.origin == Origin::User { self.segments.clone() } else { Vec::new() };
        let own = self.own.or_else(|| Self::new(Origin::User, mine.clone()).one());
        let segments = if mine.is_empty() { own.into_iter().collect() } else { mine };
        Self { own, united: self.united, ..Self::new(Origin::User, segments) }
    }
    /// Without what the user chose. Without segments when nobody listened yet.
    pub fn automatic(&self, song: &Song) -> Self {
        let segments = if self.origin == Origin::User { self.found.clone() } else { self.segments.clone() };
        let heard = Self { whole: self.whole, ..Self::new(Origin::Analysis, segments) };
        Self { united: self.united, ..listed(song).unwrap_or(heard) }
    }
}

const RATE: u32 = 11025;
/// Seconds of a step, steps of a window.
const STEP: usize = 2;
const WINDOW: usize = 6;
const LEAST: f32 = 0.3;
/// Shorter pieces belong to their neighbours.
const SHORT: f64 = 8.;
/// Below this an answer is shown but not kept.
const KEPT: f32 = 0.5;
const LOWEST: usize = 36;
const TONES: usize = 48;
const MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

type Wave = ([f64; TONES], [f64; TONES]);

/// Turns samples into one spectrum of the 48 notes from C2 to B5 for every step.
struct Listener {
    turn: Wave,
    phase: Wave,
    sum: Wave,
    count: usize,
    step: usize,
    done: Vec<Wave>,
}
impl Listener {
    fn new(rate: f64) -> Self {
        let angle = |i: usize| -std::f64::consts::TAU * 440. * 2f64.powf((i + LOWEST) as f64 / 12. - 69. / 12.) / rate;
        let turn = (std::array::from_fn(|i| angle(i).cos()), std::array::from_fn(|i| angle(i).sin()));
        let still = ([1.; TONES], [0.; TONES]);
        Self { turn, phase: still, sum: ([0.; TONES], [0.; TONES]), count: 0, step: (rate * STEP as f64) as usize, done: vec![] }
    }
    fn push(&mut self, sample: f64) {
        for i in 0..TONES {
            let (re, im) = (self.phase.0[i], self.phase.1[i]);
            self.sum.0[i] += sample * re;
            self.sum.1[i] += sample * im;
            self.phase.0[i] = re * self.turn.0[i] - im * self.turn.1[i];
            self.phase.1[i] = re * self.turn.1[i] + im * self.turn.0[i];
        }
        self.count += 1;
        if self.count == self.step {
            self.close();
        }
    }
    fn close(&mut self) {
        self.count = 0;
        self.done.push(std::mem::replace(&mut self.sum, ([0.; TONES], [0.; TONES])));
        // Rounding would make the waves grow or fade.
        for i in 0..TONES {
            let size = self.phase.0[i].hypot(self.phase.1[i]);
            self.phase.0[i] /= size;
            self.phase.1[i] /= size;
        }
    }
    /// The steps, the last one even if it is not full.
    fn finish(mut self) -> Vec<Wave> {
        if self.count > self.step / 4 || self.done.is_empty() && self.count > 1024 {
            self.close();
        }
        self.done
    }
}

fn alike(x: &[f32; 12], y: impl Fn(usize) -> f32) -> f32 {
    let (mx, my) = (x.iter().sum::<f32>() / 12., (0..12).map(&y).sum::<f32>() / 12.);
    let (mut both, mut dx, mut dy) = (0., 0., 0.);
    for (i, v) in x.iter().enumerate() {
        let (a, b) = (v - mx, y(i) - my);
        both += a * b;
        dx += a * a;
        dy += b * b;
    }
    if dx > 0. && dy > 0. { both / (dx * dy).sqrt() } else { 0. }
}
/// How strong the twelve notes are.
fn chroma(steps: &[Wave]) -> [f32; 12] {
    let mut chroma = [0f32; 12];
    for i in 0..TONES {
        let (re, im) = steps.iter().fold((0., 0.), |(re, im), s| (re + s.0[i], im + s.1[i]));
        chroma[(i + LOWEST) % 12] += re.hypot(im) as f32;
    }
    chroma
}
/// Note, minor and how well it fits.
fn best(steps: &[Wave]) -> (u8, bool, f32) {
    fits(&chroma(steps))
}
/// The one of these keys that fits all of the song best. Every part counts the same, loud or not.
fn overall(steps: &[Wave], found: &[Segment]) -> Option<Segment> {
    let mut all = [0f32; 12];
    for part in steps.chunks(WINDOW) {
        let one = chroma(part);
        let sum: f32 = one.iter().sum();
        if sum > 0. {
            all.iter_mut().zip(one).for_each(|(a, v)| *a += v / sum * part.len() as f32);
        }
    }
    let sure = |s: &Segment| fit(&all, s.note, s.minor);
    // A key between two others may fit the sum of them, but nobody plays in it.
    let best = found.iter().max_by(|a, b| sure(a).total_cmp(&sure(b)))?;
    Some(Segment { at: 0., sure: sure(best).max(0.), ..*best })
}
fn fit(chroma: &[f32; 12], root: u8, minor: bool) -> f32 {
    let profile = if minor { &MINOR } else { &MAJOR };
    alike(chroma, |i| profile[(i + 12 - root as usize) % 12])
}
fn fits(chroma: &[f32; 12]) -> (u8, bool, f32) {
    let mut found = (0, false, 0.);
    for root in 0..12 {
        for minor in [false, true] {
            let fit = fit(chroma, root as u8, minor);
            if fit > found.2 {
                found = (root as u8, minor, fit);
            }
        }
    }
    found
}

fn segments(steps: &[Wave]) -> Vec<Segment> {
    if steps.is_empty() {
        return vec![];
    }
    let whole = || {
        let (note, minor, sure) = best(steps);
        if sure > 0. { vec![Segment { at: 0., note, minor, sure }] } else { vec![] }
    };
    if steps.len() <= WINDOW {
        return whole();
    }
    let windows: Vec<_> = (0..=steps.len() - WINDOW / 2).map(|i| best(&steps[i..(i + WINDOW).min(steps.len())])).collect();
    let key = |i: usize| Some((windows[i].0, windows[i].1)).filter(|_| windows[i].2 >= LEAST);
    // Five neighbours decide together, so that a moment of another key does not count.
    let smooth = |i: usize| {
        let near = i.saturating_sub(2)..=(i + 2).min(windows.len() - 1);
        let votes = |k: (u8, bool)| near.clone().filter(|j| key(*j) == Some(k)).count() * 2 + usize::from(key(i) == Some(k));
        near.clone().filter_map(key).max_by_key(|k| votes(*k))
    };
    let end = (windows.len() * STEP) as f64;
    let mut raw: Vec<Segment> = vec![];
    for (i, window) in windows.iter().enumerate() {
        let Some((note, minor)) = smooth(i) else { continue };
        match raw.last_mut() {
            Some(last) if (last.note, last.minor) == (note, minor) => last.sure = last.sure.max(window.2),
            // A window changes its answer when half of it has the new key.
            last => {
                let at = last.map_or(0., |l| ((i * STEP + WINDOW * STEP / 2) as f64).min(end).max(l.at + 1.));
                raw.push(Segment { at, note, minor, sure: window.2 });
            }
        }
    }
    let mut all: Vec<Segment> = vec![];
    for (i, s) in raw.iter().enumerate() {
        let long = raw.get(i + 1).map_or(end, |n| n.at) - s.at >= SHORT;
        match all.last_mut() {
            Some(last) if !long || (last.note, last.minor) == (s.note, s.minor) => last.sure = last.sure.max(s.sure),
            _ => all.push(*s),
        }
    }
    match all.first_mut() {
        Some(first) => first.at = 0.,
        None => return whole(),
    }
    all
}

/// Listens to a whole file. Stops early when `useless` says so.
pub fn of_file(path: &Path, useless: impl Fn() -> bool) -> Result<Option<Keys>> {
    let file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut source = rodio::Decoder::builder().with_data(std::io::BufReader::new(file)).with_byte_len(size).build()?;
    let (channels, rate) = (source.channels() as usize, source.sample_rate());
    // The mean of a few samples silences just what would fold back onto the notes.
    let few = (rate / RATE).max(1) as usize;
    let mut listener = Listener::new(rate as f64 / few as f64);
    let (mut sum, mut count) = (0f64, 0);
    let group = channels * few;
    while let Some(sample) = source.next() {
        sum += sample as f64;
        count += 1;
        if count == group {
            listener.push(sum / group as f64);
            (sum, count) = (0., 0);
            if listener.count == 0 && useless() {
                return Ok(None);
            }
        }
    }
    let steps = listener.finish();
    let segments = segments(&steps);
    Ok((!segments.is_empty()).then(|| Keys { whole: overall(&steps, &segments), ..Keys::new(Origin::Analysis, segments) }))
}

/// Name and singer without what stands in brackets.
fn name(song: &Song) -> String {
    let plain = |text: &str| {
        let (mut depth, mut out) = (0usize, String::new());
        for c in text.to_lowercase().chars() {
            match c {
                '(' | '（' => depth += 1,
                ')' | '）' => depth = depth.saturating_sub(1),
                c if depth == 0 && !c.is_whitespace() => out.push(c),
                _ => {}
            }
        }
        out
    };
    format!("{}__{}", plain(&song.name), plain(&song.artist))
}
/// The same for every platform, however it writes several singers.
fn shared_name(song: &Song) -> String {
    let all = name(song);
    let Some((title, artists)) = all.split_once("__") else { return all };
    let mut artists: Vec<_> = artists.split(['、', '/', '&', ',', '，', ';', '；', '|']).filter(|a| !a.is_empty()).collect();
    artists.sort_unstable();
    format!("{title}__{}", artists.join("、"))
}
fn db() -> Result<Store> {
    Store::open(&store::path()?)
}

/// What is known without listening: own choice, then the list of the original, then an earlier analysis.
pub fn known(song: &Song) -> Option<Keys> {
    // Earlier versions kept it under the singers as the platform wrote them.
    let kept = db().ok().and_then(|db| {
        let (shared, old) = (db.song_key(&shared_name(song)), || db.song_key(&name(song)));
        if shared.as_ref().is_some_and(Keys::is_own) { shared } else { old().filter(Keys::is_own).or(shared).or_else(old) }
    });
    if kept.as_ref().is_some_and(Keys::is_own) {
        return kept;
    }
    listed(song).or(kept)
}
pub fn keep(song: &Song, keys: &Keys) -> Result<()> {
    if keys.origin == Origin::Analysis && keys.own.is_none() && keys.segments.iter().all(|s| s.sure < KEPT) {
        return Ok(());
    }
    let db = db()?;
    if name(song) != shared_name(song) {
        db.keep_song_key(&name(song), None)?;
    }
    db.keep_song_key(&shared_name(song), Some(keys))
}
pub fn forget(song: &Song) -> Result<()> {
    let db = db()?;
    db.keep_song_key(&name(song), None)?;
    db.keep_song_key(&shared_name(song), None)
}

const LISTED: [(&str, &str, u8, bool); 34] = [
    ("晴天", "周杰伦", 7, false),
    ("七里香", "周杰伦", 3, false),
    ("青花瓷", "周杰伦", 9, false),
    ("稻香", "周杰伦", 9, false),
    ("不能说的秘密", "周杰伦", 2, false),
    ("花海", "周杰伦", 0, false),
    ("告白气球", "周杰伦", 11, false),
    ("安静", "周杰伦", 10, false),
    ("枫", "周杰伦", 4, false),
    ("夜曲", "周杰伦", 10, true),
    ("十年", "陈奕迅", 8, false),
    ("富士山下", "陈奕迅", 2, false),
    ("爱情转移", "陈奕迅", 2, false),
    ("红豆", "王菲", 0, false),
    ("江南", "林俊杰", 10, true),
    ("可惜没如果", "林俊杰", 0, false),
    ("修炼爱情", "林俊杰", 1, false),
    ("演员", "薛之谦", 11, false),
    ("丑八怪", "薛之谦", 8, true),
    ("起风了", "买辣椒也用券", 11, false),
    ("小幸运", "田馥甄", 5, false),
    ("光年之外", "g.e.m.邓紫棋", 2, true),
    ("泡沫", "g.e.m.邓紫棋", 0, false),
    ("年少有为", "李荣浩", 2, false),
    ("李白", "李荣浩", 4, false),
    ("消愁", "毛不易", 2, false),
    ("像我这样的人", "毛不易", 0, false),
    ("平凡之路", "朴树", 2, false),
    ("匆匆那年", "王菲", 0, false),
    ("如愿", "王菲", 10, false),
    ("同桌的你", "老狼", 2, false),
    ("夜空中最亮的星", "逃跑计划", 11, false),
    ("海阔天空", "beyond", 5, false),
    ("光辉岁月", "beyond", 2, false),
];
fn listed(song: &Song) -> Option<Keys> {
    let own = name(song);
    let (title, artists) = own.split_once("__")?;
    let found = LISTED.iter().find(|(name, artist, ..)| *name == title && artists.contains(&artist.to_lowercase()))?;
    Some(Keys::new(Origin::Library, vec![Segment { at: 0., note: found.2, minor: found.3, sure: 0.98 }]))
}

/// Tidies what the user wrote: in order, the first from the start, one for a second.
pub fn tidy(mut all: Vec<Segment>) -> Vec<Segment> {
    all.retain(|s| s.at.is_finite() && s.at >= 0. && s.note < 12);
    all.iter_mut().for_each(|s| s.at = s.at.round());
    all.sort_by(|a, b| a.at.total_cmp(&b.at));
    all.truncate(200);
    if let Some(first) = all.first_mut() {
        first.at = 0.;
    }
    all.dedup_by(|b, a| {
        // At the same second the later entry is the change.
        if a.at == b.at {
            *a = *b;
        }
        a.at == b.at
    });
    all
}

/// Where Auto-Tune looks for what Auto-Key found, in the order of the original.
fn places() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let under = |base: Option<PathBuf>, parts: &[&str]| base.map(|b| parts.iter().fold(b, |p, part| p.join(part)));
    if cfg!(windows) {
        let (roaming, local, home) = (var("APPDATA"), var("LOCALAPPDATA"), var("USERPROFILE"));
        vec![
            under(roaming.clone(), &["Antares", "Auto-Key"]),
            under(roaming, &["Auto-Key"]),
            under(local.clone(), &["Antares", "Auto-Key"]),
            under(local, &["Auto-Key"]),
            under(home.clone(), &["Documents", "Auto-Key"]),
            under(home, &["Music", "Audio Music Apps", "Temp"]),
        ]
    } else if cfg!(target_os = "macos") {
        let home = var("HOME");
        vec![
            under(home.clone(), &["Music", "Audio Music Apps", "Temp"]),
            under(home.clone(), &["Music", "Audio Music Apps", "Temp", "AntaresData"]),
            under(home.clone(), &["Library", "Application Support", "Antares", "Auto-Key"]),
            under(home, &["Library", "Application Support", "Auto-Key"]),
        ]
    } else {
        vec![under(var("HOME"), &[".config", "Auto-Key"])]
    }
    .into_iter()
    .flatten()
    .collect()
}
/// Tells Auto-Tune the key. The two values are all that it reads.
pub fn hand_over(note: u8, minor: bool) -> Result<()> {
    let text = format!(
        "<?xml version=\"1.0\"?>\n<PROPERTIES>\n\t<VALUE name=\"KeyClass\" val=\"{note}\" />\n\t<VALUE name=\"KeyType\" val=\"{}\" />\n</PROPERTIES>\n",
        u8::from(minor)
    );
    let mut written = false;
    for place in places() {
        written |= std::fs::create_dir_all(&place).and_then(|()| std::fs::write(place.join("Auto-Key.handoff"), &text)).is_ok();
    }
    if written { Ok(()) } else { Err("无法写入 Auto-Key 文件".into()) }
}

/// A virtual cable for controllers if there is one, else the first device that is not the small
/// synthesizer of Windows.
#[cfg(windows)]
fn midi() -> Option<(u32, String)> {
    use windows_sys::Win32::Media::Audio::{midiOutGetDevCapsW, midiOutGetNumDevs, MIDIOUTCAPSW};
    let name = |i: u32| unsafe {
        let mut caps: MIDIOUTCAPSW = std::mem::zeroed();
        (midiOutGetDevCapsW(i as usize, &mut caps, size_of::<MIDIOUTCAPSW>() as u32) == 0).then(|| {
            let name = caps.szPname;
            String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(name.len())])
        })
    };
    let all: Vec<_> = (0..unsafe { midiOutGetNumDevs() }).filter_map(|i| Some((i, name(i)?))).filter(|(_, n)| !n.contains("GS Wavetable")).collect();
    let cable = |n: &str| ["loop", "virtual", "autokey", "虚拟", "logic", "iac"].iter().any(|w| n.to_lowercase().contains(w));
    all.iter().find(|(_, n)| cable(n)).or(all.first()).cloned()
}
#[cfg(not(windows))]
fn midi() -> Option<(u32, String)> {
    None
}
pub fn midi_port() -> Option<String> {
    midi().map(|m| m.1)
}
/// How fast voices are pulled to the note, 0 to 100, as controller 14 on the first channel.
#[cfg(windows)]
pub fn retune(speed: u8) -> Result<()> {
    use windows_sys::Win32::Media::Audio::{midiOutClose, midiOutOpen, midiOutShortMsg};
    let (port, _) = midi().ok_or("没有找到 MIDI 输出设备")?;
    let value = (speed.min(100) as u32 * 127 + 50) / 100;
    unsafe {
        let mut out = std::ptr::null_mut();
        if midiOutOpen(&mut out, port, 0, 0, 0) != 0 {
            return Err("无法打开 MIDI 输出设备".into());
        }
        let sent = midiOutShortMsg(out, 0xB0 | 14 << 8 | value << 16);
        midiOutClose(out);
        if sent == 0 { Ok(()) } else { Err("无法发送到 MIDI 输出设备".into()) }
    }
}
#[cfg(not(windows))]
pub fn retune(_: u8) -> Result<()> {
    Err("此系统还不能发送 MIDI".into())
}

#[cfg(test)]
fn chords(rate: usize, seconds: usize, root: impl Fn(usize) -> f64) -> Vec<f32> {
    // I, IV, V and I of a major key, two seconds each.
    let steps = [[0., 4., 7.], [5., 9., 12.], [7., 11., 14.], [0., 4., 7.]];
    (0..rate * seconds)
        .map(|i| {
            let second = i / rate;
            let chord = steps[second / 2 % 4];
            let t = i as f64 / rate as f64;
            chord.iter().map(|n| (std::f64::consts::TAU * 261.63 * 2f64.powf((root(second) + n) / 12.) * t).sin()).sum::<f64>() as f32 * 0.2
        })
        .collect()
}
#[test]
fn hears_the_key_and_where_it_changes() {
    let mut listener = Listener::new(RATE as f64);
    chords(RATE as usize, 96, |second| if second < 48 { 7. } else { 9. }).iter().for_each(|s| listener.push(*s as f64));
    let found = segments(&listener.finish());
    assert_eq!(found.iter().map(|s| (s.note, s.minor)).collect::<Vec<_>>(), [(7, false), (9, false)], "{found:?}");
    assert!(found[0].at == 0. && (found[1].at - 48.).abs() <= 6., "{found:?}");
    assert!(segments(&[]).is_empty());
    let mut quiet = Listener::new(RATE as f64);
    (0..RATE * 30).for_each(|_| quiet.push(0.));
    assert!(segments(&quiet.finish()).is_empty());
}
#[test]
fn reads_files_of_any_rate() {
    let path = std::env::temp_dir().join(format!("lx-key-{}.wav", std::process::id()));
    let mut wav = hound::WavWriter::create(&path, hound::WavSpec { channels: 2, sample_rate: 48000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int }).unwrap();
    for s in chords(48000, 20, |_| 2.) {
        wav.write_sample((s * 20000.) as i16).unwrap();
        wav.write_sample((s * 20000.) as i16).unwrap();
    }
    wav.finalize().unwrap();
    let keys = of_file(&path, || false).unwrap().unwrap();
    assert_eq!((keys.segments.len(), keys.segments[0].note, keys.segments[0].minor), (1, 2, false));
    assert!(of_file(&path, || true).unwrap().is_none());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn what_the_user_set_never_mixes_with_what_was_heard() {
    let part = |at: f64, note: u8| Segment { at, note, minor: false, sure: 1. };
    let heard = Keys { whole: Some(part(0., 7)), ..Keys::new(Origin::Analysis, vec![part(0., 7), part(50., 9)]) };
    let one = Keys { own: Some(part(0., 4)), ..heard.clone() }.by_hand();
    assert_eq!((one.one(), one.segments), (Some(part(0., 4)), vec![part(0., 4)]));
    let parts = Keys { origin: Origin::User, segments: vec![part(0., 1), part(90., 2)], found: heard.segments.clone(), ..heard }.by_hand();
    assert_eq!((parts.one(), parts.segments.len()), (Some(part(0., 1)), 2));
}
#[test]
fn singers_are_the_same_on_every_platform() {
    let named = |artist: &str| shared_name(&Song { name: "Song (Live)".into(), artist: artist.into(), ..Song::from_file("x".into()) });
    assert_eq!(named("B、A"), "song__a、b");
    assert!(["A/B", "A & B", "b; a", "A，B"].iter().all(|a| named(a) == named("B、A")));
}
#[test]
fn own_segments_are_put_in_order() {
    let s = |at, note| Segment { at, note, minor: false, sure: 1. };
    let all = tidy(vec![s(30.4, 5), s(4., 1), s(30., 7), s(f64::NAN, 2), s(50., 13)]);
    assert_eq!(all.iter().map(|s| (s.at, s.note)).collect::<Vec<_>>(), [(0., 1), (30., 7)]);
}
/// Prints the keys of files: `LX_KEY_FILES="a.mp3;b.flac" cargo test -p lx-runtime key::tests -- --ignored --nocapture`
#[test]
#[ignore]
fn keys_of_files() {
    for path in std::env::var("LX_KEY_FILES").unwrap().split(';') {
        let start = std::time::Instant::now();
        println!("{path} {:?} {:?}", of_file(Path::new(path), || false).map_err(|e| e.to_string()), start.elapsed());
    }
}
