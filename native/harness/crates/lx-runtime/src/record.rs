//! Records the voice at the microphone and what the computer plays, for streams and for singing along.
//! While it runs a WAV file grows in the folder of the user, so a crash costs nothing. The format the user
//! chose is made of it afterwards by `convert`, which then deletes it.
use crate::{
    convert::{self, Format, Rates},
    recognize::capture::{self, Input},
    Result,
};
use std::{
    fs::File,
    io::{BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Both,
    Voice,
    Music,
    /// Voice and music in a file each, equally long.
    Split,
}
impl What {
    pub fn named(id: &str) -> Option<Self> {
        Some(match id {
            "both" => Self::Both,
            "voice" => Self::Voice,
            "music" => Self::Music,
            "split" => Self::Split,
            _ => return None,
        })
    }
}
pub struct Settings {
    pub what: What,
    pub format: Format,
    pub folder: PathBuf,
    /// 1 leaves them as they are.
    pub voice: f32,
    pub music: f32,
    /// The music is all that the computer plays, not only this player.
    pub everything: bool,
    /// How much earlier the voice goes into the file. It arrives late: the singer hears the song after the
    /// computer has sent it off.
    pub ahead: Duration,
    /// The device the player uses, empty for the usual one.
    pub output: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Milliseconds since 1970, 0 until the sound comes: the system may still ask the user.
    pub started: u64,
    pub done: bool,
    pub error: String,
    /// What the user should know about a recording that worked.
    pub note: String,
    /// What there is in the end. The conversion may still be running.
    pub files: Vec<PathBuf>,
}
pub struct Recorder {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
    work: Option<std::thread::JoinHandle<()>>,
}
impl Recorder {
    pub fn start(settings: Settings) -> Self {
        let (stop, state): (Arc<AtomicBool>, Arc<Mutex<State>>) = Default::default();
        let (stopped, shown) = (stop.clone(), state.clone());
        let work = std::thread::Builder::new().name("lx-record".into()).spawn(move || {
            let result = work(&settings, &stopped, &shown);
            let mut s = hold(&shown);
            if let Err(e) = result {
                s.error = e.to_string();
            }
            s.done = true;
            drop(s);
            crate::pulse::wake();
        });
        Self { stop, state, work: work.ok() }
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn state(&self) -> State {
        let mut state = hold(&self.state).clone();
        // A thread that never was, or that is gone without a word.
        state.done |= self.work.as_ref().is_none_or(|w| w.is_finished());
        state
    }
    /// Stops and waits until the file is whole. Only when the player ends.
    pub fn finish(mut self) {
        self.stop();
        if let Some(work) = self.work.take() {
            let _ = work.join();
        }
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A hole in the sound this long is filled. Loopback says nothing while nothing plays.
const HOLE: f64 = 0.05;
/// Without any word from the device for this long, it counts as silent up to `LAG` ago.
const QUIET: f64 = 0.6;
const LAG: f64 = 0.4;
/// Two devices never count seconds the same. The voice moves when it is this far off.
const DRIFT: f64 = 0.03;
const BLEND: f64 = 0.01;

/// The sound of one device as it comes in, without holes.
pub(crate) struct Feed {
    rate: u32,
    channels: usize,
    start: Option<Instant>,
    ahead: f64,
    /// Seconds after the start where the last piece ended, by the clock.
    end: f64,
    /// Frames that belong up to there.
    frames: u64,
    queue: Vec<f32>,
    peak: f32,
    /// How loud each channel was at most: a microphone often is on only one of two.
    peaks: Vec<f32>,
}
impl Feed {
    pub fn new(ahead: Duration) -> Self {
        Self { rate: 0, channels: 0, start: None, ahead: ahead.as_secs_f64(), end: 0., frames: 0, queue: vec![], peak: 0., peaks: vec![] }
    }
    pub fn ready(&mut self, rate: u32, channels: usize) {
        (self.rate, self.channels, self.peaks) = (rate, channels.max(1), vec![0.; channels.max(1)]);
    }
    #[cfg(test)]
    pub fn begin(&mut self, at: Instant) {
        self.start = Some(at);
    }
    /// How loud it was at most, and how many seconds there are.
    #[cfg(test)]
    pub fn heard(&self) -> (f32, f64) {
        (self.peak, self.frames as f64 / f64::from(self.rate.max(1)))
    }
    /// The channels for the left and the right. One that is empty beside the others does not count, so that a voice
    /// on one input is heard on both sides.
    fn sides(&self) -> [usize; 2] {
        let mut on = (0..self.channels).filter(|c| self.peak < 0.001 || self.peaks[*c] > self.peak * 0.02);
        let left = on.next().unwrap_or(0);
        [left, on.next().unwrap_or(left)]
    }
    fn since(&self, at: Instant) -> Option<f64> {
        let start = self.start?;
        let from = at.checked_duration_since(start).map_or_else(|| -start.duration_since(at).as_secs_f64(), |d| d.as_secs_f64());
        Some(from - self.ahead)
    }
    fn silence(&mut self, seconds: f64) {
        let frames = (seconds * f64::from(self.rate)).round().max(0.) as usize;
        self.queue.resize(self.queue.len() + frames * self.channels, 0.);
        self.frames += frames as u64;
    }
    /// `at` is when the first of the samples was heard.
    pub fn push(&mut self, at: Instant, samples: &[f32]) {
        let (Some(at), true) = (self.since(at), self.rate > 0) else { return };
        let rate = f64::from(self.rate);
        let samples = &samples[..samples.len() / self.channels * self.channels];
        let skip = ((-at * rate).round().max(0.) as usize * self.channels).min(samples.len());
        let samples = &samples[skip..];
        if samples.is_empty() {
            return;
        }
        let at = at.max(0.);
        if at - self.end > if self.frames == 0 { 0. } else { HOLE } {
            self.silence(at - self.end);
        }
        for frame in samples.chunks_exact(self.channels) {
            for (v, peak) in frame.iter().zip(&mut self.peaks) {
                *peak = peak.max(v.abs());
                self.peak = self.peak.max(*peak);
            }
        }
        self.queue.extend_from_slice(samples);
        let frames = samples.len() / self.channels;
        self.frames += frames as u64;
        self.end = at + frames as f64 / rate;
    }
    /// Silence up to `lag` before `now` if the device has not said anything for `quiet`.
    fn idle(&mut self, now: Instant, quiet: f64, lag: f64) {
        let Some(now) = self.since(now).filter(|_| self.rate > 0) else { return };
        if now - self.end > quiet {
            self.silence(now - lag - self.end);
            self.end = now - lag;
        }
    }
    /// How many seconds more it has than the clock says.
    fn over(&self) -> f64 {
        self.frames as f64 / f64::from(self.rate.max(1)) - self.end
    }
    /// Leaves out so many seconds, or plays them twice, without a crack. False if there is too little sound yet.
    fn shift(&mut self, over: f64) -> bool {
        let (n, blend) = ((over.abs() * f64::from(self.rate)) as usize, (BLEND * f64::from(self.rate)) as usize);
        let c = self.channels;
        if self.queue.len() / c < n + blend || n <= blend {
            return false;
        }
        // From one place in the sound to another.
        let (from, to) = if over > 0. { (0, n) } else { (n, 0) };
        let joint: Vec<f32> = (0..blend * c)
            .map(|i| {
                let part = (i / c) as f32 / blend as f32;
                self.queue[from * c + i] * (1. - part) + self.queue[to * c + i] * part
            })
            .collect();
        let rest = self.queue.split_off((to + blend) * c);
        if over > 0. {
            self.queue.clear();
        } else {
            self.queue.extend_from_slice(&rest[..(n - blend) * c]);
        }
        self.queue.extend(joint);
        self.queue.extend(rest);
        self.frames = if over > 0. { self.frames - n as u64 } else { self.frames + n as u64 };
        true
    }
}
/// Everything that came as two channels, each as it was. No channels are mixed: two microphones side by side would
/// take tones from each other.
fn stereo(feed: &mut Feed, voice: bool) -> Vec<f32> {
    let mut raw = std::mem::take(&mut feed.queue);
    match (voice, feed.channels) {
        (false, 2) => raw,
        (false, n @ 3..) => {
            convert::fold(&mut raw, n);
            raw
        }
        (_, n) => {
            let [left, right] = feed.sides();
            raw.chunks_exact(n).flat_map(|f| [f[left], f[right]]).collect()
        }
    }
}

type Wave = hound::WavWriter<BufWriter<File>>;
/// One file, and the next one when a WAV file cannot grow any more.
struct Tape {
    out: Option<Wave>,
    folder: PathBuf,
    name: String,
    rate: u32,
    frames: u64,
    peak: f32,
    kept: Instant,
    files: Vec<PathBuf>,
}
/// Six bytes for a frame, below four gigabytes.
const LONGEST: u64 = 650_000_000;
impl Tape {
    fn new(folder: &Path, name: String, rate: u32) -> Result<Self> {
        let mut tape = Self { out: None, folder: folder.into(), name, rate, frames: 0, peak: 0., kept: Instant::now(), files: vec![] };
        tape.next()?;
        Ok(tape)
    }
    fn next(&mut self) -> Result<()> {
        if let Some(out) = self.out.take() {
            out.finalize()?;
        }
        let spec = hound::WavSpec { channels: 2, sample_rate: self.rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
        for n in 1..10_000 {
            let path = self.folder.join(if n == 1 { format!("{}.wav", self.name) } else { format!("{} ({n}).wav", self.name) });
            match File::options().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    self.out = Some(hound::WavWriter::new(BufWriter::with_capacity(1 << 18, file), spec)?);
                    self.files.push(path);
                    self.frames = 0;
                    return Ok(());
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("不能写入录音文件：{e}").into()),
            }
        }
        Err("同名文件太多".into())
    }
    fn write(&mut self, samples: &[f32]) -> Result<()> {
        const FULL: f64 = (1 << 23) as f64;
        if self.frames > LONGEST {
            self.next()?;
        }
        let out = self.out.as_mut().ok_or("录音文件已关闭")?;
        for v in samples {
            self.peak = self.peak.max(v.abs());
            out.write_sample((f64::from(*v) * FULL).round().clamp(-FULL, FULL - 1.) as i32).map_err(|e| format!("录音写不进文件：{e}"))?;
        }
        self.frames += samples.len() as u64 / 2;
        // Now and then the file says how long it is, so that it can be played whatever happens.
        if self.kept.elapsed() > Duration::from_secs(5) {
            self.kept = Instant::now();
            out.flush()?;
        }
        Ok(())
    }
    fn close(&mut self) -> Result<()> {
        self.out.take().map_or(Ok(()), |out| Ok(out.finalize()?))
    }
}

/// Voice and music on their way into the files. Nothing is done to the sound: each alone stays as the device gave
/// it, and both together are their sum.
struct Desk {
    what: What,
    levels: [f32; 2],
    /// Everything is written this much quieter where the file could be too small for it. In the end the whole
    /// recording gets as loud as it may be, evenly from the first to the last second.
    scale: f32,
    /// For the voice when its device has another rate than that of the music.
    turn: Option<Rates>,
    voice: Vec<f32>,
    music: Vec<f32>,
}
impl Desk {
    fn new(what: What, levels: [f32; 2]) -> Self {
        let most = match what {
            What::Both => levels[0] + levels[1],
            What::Voice => levels[0],
            What::Music => levels[1],
            What::Split => levels[0].max(levels[1]),
        };
        Self { what, levels, scale: 1. / most.max(1.), turn: None, voice: vec![], music: vec![] }
    }
    /// Takes what has come and gives what is ready: one list for every file.
    fn mix(&mut self, voice: Option<&mut Feed>, music: Option<&mut Feed>, end: bool) -> Vec<Vec<f32>> {
        let louder = |mut all: Vec<f32>, by: f32| {
            if by != 1. {
                all.iter_mut().for_each(|v| *v *= by);
            }
            all
        };
        let [loud_voice, loud_music] = self.levels.map(|l| l * self.scale);
        let both = voice.is_some() && music.is_some();
        let mut rate = 0;
        let mut goal = 0.;
        if let Some(feed) = music {
            (rate, goal) = (feed.rate, feed.over());
            self.music.extend(louder(stereo(feed, false), loud_music));
        }
        if let Some(feed) = voice {
            let off = feed.over() - goal;
            // The music waits until there is enough of the voice to move.
            let wait = both && off.abs() > DRIFT && !feed.shift(off) && !end;
            let from = feed.rate;
            let sound = if wait { vec![] } else { louder(stereo(feed, true), loud_voice) };
            if both && from != rate && from > 0 && rate > 0 {
                self.turn.get_or_insert_with(|| Rates::new(from, rate, 2)).push(&sound, end, &mut self.voice);
            } else {
                self.voice.extend(sound);
            }
        }
        if both {
            if end {
                self.voice.resize(self.music.len(), 0.);
            }
            let n = self.voice.len().min(self.music.len()) / 2 * 2;
            let (voice, music): (Vec<f32>, Vec<f32>) = (self.voice.drain(..n).collect(), self.music.drain(..n).collect());
            if self.what == What::Split {
                return vec![voice, music];
            }
            return vec![voice.iter().zip(&music).map(|(a, b)| a + b).collect()];
        }
        vec![std::mem::take(if self.what == What::Music { &mut self.music } else { &mut self.voice })]
    }
}

/// Makes everything in a finished recording louder by the same factor.
fn raise(path: &Path, by: f32) -> Result<()> {
    let from = {
        let mut wav = hound::WavReader::open(path)?;
        let (all, spec) = (u64::from(wav.len()) * 3, wav.spec());
        if spec.bits_per_sample != 24 {
            return Err("录音文件不对".into());
        }
        wav.seek(0)?;
        (wav.into_inner().stream_position()?, all)
    };
    let mut file = File::options().read(true).write(true).open(path)?;
    let (mut at, end) = (from.0, from.0 + from.1);
    let mut part = vec![0u8; 3 << 18];
    while at < end {
        let n = part.len().min((end - at) as usize);
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut part[..n])?;
        for v in part[..n].chunks_exact_mut(3) {
            let now = i32::from_le_bytes([0, v[0], v[1], v[2]]) >> 8;
            let new = (f64::from(now) * f64::from(by)).round().clamp(-8388608., 8388607.) as i32;
            v.copy_from_slice(&new.to_le_bytes()[..3]);
        }
        file.seek(SeekFrom::Start(at))?;
        file.write_all(&part[..n])?;
        at += n as u64;
    }
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
/// The time on the clock of the user, for the name of a file.
fn stamp() -> String {
    let ask = || rusqlite::Connection::open_in_memory()?.query_row("SELECT strftime('%Y-%m-%d %H.%M.%S','now','localtime')", [], |r| r.get(0));
    ask().unwrap_or_else(|_: rusqlite::Error| now_ms().to_string())
}

fn work(settings: &Settings, stop: &AtomicBool, state: &Mutex<State>) -> Result<()> {
    std::fs::create_dir_all(&settings.folder).map_err(|e| format!("不能使用录音的保存位置「{}」：{e}", settings.folder.display()))?;
    let (tx, failed) = mpsc::channel();
    let feed = |wanted: bool, ahead: Duration| wanted.then(|| Arc::new(Mutex::new(Feed::new(ahead))));
    let voice = feed(settings.what != What::Music, settings.ahead);
    let music = feed(settings.what != What::Voice, Duration::ZERO);
    let feeds: Vec<_> = [(&music, if settings.everything { Input::System } else { Input::Player }), (&voice, Input::Microphone)].into_iter().filter_map(|(f, i)| Some((f.as_ref()?, i))).collect();
    let (mut open, mut mixed) = (vec![], false);
    for (feed, input) in &feeds {
        let stream = capture::stream(*input, &settings.output, (*feed).clone(), tx.clone())?;
        mixed |= *input == Input::Player && !stream.apart;
        open.push(stream);
    }
    // Until the user has answered the question of the system.
    let asked = Instant::now();
    while feeds.iter().any(|(f, _)| hold(f).rate == 0) {
        if let Ok(e) = failed.recv_timeout(Duration::from_millis(50)) {
            return Err(e.into());
        }
        if stop.load(Ordering::Relaxed) || asked.elapsed() > Duration::from_secs(120) {
            return if stop.load(Ordering::Relaxed) { Ok(()) } else { Err("录音设备没有准备好".into()) };
        }
    }
    let rate = hold(feeds[0].0).rate;
    let title = format!("录音 {}", stamp());
    let names = if settings.what == What::Split { vec![format!("{title} 人声"), format!("{title} 音乐")] } else { vec![title] };
    let mut tapes = names.into_iter().map(|name| Tape::new(&settings.folder, name, rate)).collect::<Result<Vec<_>>>()?;
    let start = Instant::now();
    feeds.iter().for_each(|(f, _)| hold(f).start = Some(start));
    hold(state).started = now_ms();
    crate::pulse::wake();

    let mut desk = Desk::new(settings.what, [settings.voice, settings.music]);
    let scale = desk.scale;
    let mut turn = |end: bool, tapes: &mut [Tape]| {
        let (mut v, mut m) = (voice.as_deref().map(hold), music.as_deref().map(hold));
        let ready = desk.mix(v.as_deref_mut(), m.as_deref_mut(), end);
        drop((v, m));
        tapes.iter_mut().zip(ready).try_for_each(|(tape, part)| tape.write(&part))
    };
    let result = loop {
        let broken = failed.recv_timeout(Duration::from_millis(100)).ok();
        if let Some(e) = broken {
            break Err(format!("录音设备已断开，前面的已经保存（{e}）").into());
        }
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        let now = Instant::now();
        feeds.iter().for_each(|(f, _)| hold(f).idle(now, QUIET, LAG));
        if let Err(e) = turn(false, &mut tapes) {
            break Err(e);
        }
    };
    // What was heard until now is still on its way.
    let until = Instant::now();
    std::thread::sleep(Duration::from_millis(120));
    drop(open);
    feeds.iter().for_each(|(f, _)| hold(f).idle(until, 0., 0.));
    let result = result.and(turn(true, &mut tapes));
    let closed = tapes.iter_mut().try_for_each(Tape::close).and_then(|()| {
        for tape in &tapes {
            let by = (0.999 / tape.peak.max(1e-9)).min(1. / scale);
            if by > 1.0001 {
                tape.files.iter().try_for_each(|f| raise(f, by))?;
            }
        }
        Ok(())
    });
    let quiet = |f: &Option<Arc<Mutex<Feed>>>| f.as_deref().is_some_and(|f| hold(f).peak < 0.0005);
    // A headset that is in a call sends no more than this.
    let thin = |f: &Option<Arc<Mutex<Feed>>>| f.as_deref().is_some_and(|f| hold(f).rate <= 24000);
    let mut note = match (quiet(&voice), quiet(&music)) {
        (true, true) => "，但是没有录到声音，请检查麦克风和播放设备",
        (true, _) => "，但是麦克风没有声音，请检查系统里选的麦克风",
        (_, true) if settings.everything => "，但是没有录到电脑的声音，录的时候要在这台电脑上播放歌曲",
        (_, true) => "，但是没有录到播放器的声音。声音从网页发出时，请把「音乐来自」改成电脑的全部声音",
        _ if thin(&voice) => "，但是麦克风只给了通话音质，多半是蓝牙耳机的麦克风，换成有线耳机或自带的麦克风会清楚很多",
        _ if mixed => "，这个系统不能单独录播放器的声音，其他程序的声音也录进去了",
        _ => "",
    }
    .to_string();
    let mut files: Vec<PathBuf> = tapes.into_iter().flat_map(|t| t.files).collect();
    if settings.format != Format::Wav && closed.is_ok() {
        match convert::add(&files, None, settings.format, true) {
            Ok(_) => files.iter_mut().for_each(|f| { f.set_extension(settings.format.ext()); }),
            Err(e) => note = format!("{note}，保存为 WAV（{e}）"),
        }
    }
    {
        let mut s = hold(state);
        (s.files, s.note) = (files, note);
    }
    result.and(closed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(rate: u32, channels: usize, from: f64, seconds: f64, tone: f64, level: f64) -> Vec<f32> {
        (0..(seconds * f64::from(rate)) as usize).flat_map(|i| vec![((from + i as f64 / f64::from(rate)) * tone * std::f64::consts::TAU).sin() as f32 * level as f32; channels]).collect()
    }
    fn feed(rate: u32, channels: usize, start: Instant) -> Feed {
        let mut f = Feed::new(Duration::ZERO);
        f.ready(rate, channels);
        f.start = Some(start);
        f
    }
    fn at(start: Instant, seconds: f64) -> Instant {
        start + Duration::from_secs_f64(seconds)
    }

    #[test]
    fn holes_are_filled_and_nothing_else_is_touched() {
        let start = Instant::now() + Duration::from_secs(5);
        let mut f = feed(1000, 2, start);
        let piece: Vec<f32> = (0..200).map(|i| i as f32 / 1000.).collect();
        // Half of it was heard before the start.
        f.push(at(start, 0.) - Duration::from_millis(50), &piece);
        assert_eq!(f.queue, piece[100..]);
        // A piece a little late, then one after a pause.
        f.push(at(start, 0.06), &piece);
        assert_eq!(f.queue.len(), 300);
        f.push(at(start, 0.5), &piece);
        // The short hole stays until the two sounds are too far from each other.
        assert_eq!((f.queue.len(), f.frames), (1180, 590));
        assert!(f.queue[300..980].iter().all(|v| *v == 0.) && f.queue[980..] == piece);
        // Nobody says anything.
        f.idle(at(start, 1.0), QUIET, LAG);
        assert_eq!(f.frames, 590);
        f.idle(at(start, 1.6), QUIET, LAG);
        assert_eq!(f.frames, 1190);
        assert!((f.over() + 0.01).abs() < 0.001);
    }

    #[test]
    fn music_alone_is_kept_bit_for_bit() {
        let start = Instant::now();
        let mut f = feed(48000, 2, start);
        let sound = wave(48000, 2, 0., 1., 440., 0.999);
        let mut desk = Desk::new(What::Music, [1., 1.]);
        let mut out = vec![];
        for (i, part) in sound.chunks(960).enumerate() {
            f.push(at(start, i as f64 * 0.01), part);
            out.extend(desk.mix(None, Some(&mut f), false).remove(0));
        }
        assert_eq!(out, sound);
    }

    #[test]
    fn a_microphone_with_two_sides_keeps_them() {
        let start = Instant::now();
        let sides = |sound: Vec<f32>| {
            let mut f = feed(48000, 2, start);
            f.push(start, &sound);
            Desk::new(What::Voice, [1., 1.]).mix(Some(&mut f), None, true).remove(0)
        };
        let (a, b) = (wave(48000, 1, 0., 0.5, 330., 0.5), wave(48000, 1, 0., 0.5, 210., 0.3));
        let both: Vec<f32> = a.iter().zip(&b).flat_map(|(a, b)| [*a, *b]).collect();
        assert_eq!(sides(both.clone()), both);
        // Only one of two is plugged in; the other hums a little.
        let one: Vec<f32> = a.iter().zip(&b).flat_map(|(a, b)| [b * 0.005, *a]).collect();
        assert_eq!(sides(one), a.iter().flat_map(|a| [*a, *a]).collect::<Vec<_>>());
    }

    #[test]
    fn voice_and_music_stay_together_on_clocks_that_differ() {
        let start = Instant::now();
        // The microphone is on one of two channels, has another rate, and counts a thousandth too fast.
        let (mut voice, mut music) = (feed(44100, 2, start), feed(48000, 2, start));
        let mut desk = Desk::new(What::Split, [1., 1.]);
        let (mut a, mut b) = (vec![], vec![]);
        // A click every second, on both.
        let click = |t: f64| if t.rem_euclid(1.) < 0.002 { 0.8f32 } else { 0. };
        let (mut v, mut m) = (0u64, 0u64);
        for i in 0..6000 {
            let t = i as f64 * 0.01;
            let end = t + 0.01;
            let mut heard = vec![];
            let from = v as f64 / 44144.1;
            while (v as f64) < end * 44144.1 {
                heard.extend([click(v as f64 / 44144.1), 0.]);
                v += 1;
            }
            voice.push(at(start, from), &heard);
            let mut played = vec![];
            let from = m as f64 / 48000.;
            while (m as f64) < end * 48000. {
                played.extend([click(m as f64 / 48000.); 2]);
                m += 1;
            }
            music.push(at(start, from), &played);
            let mut parts = desk.mix(Some(&mut voice), Some(&mut music), i == 5999);
            b.extend(parts.pop().unwrap());
            a.extend(parts.pop().unwrap());
        }
        assert_eq!((a.len(), b.len()), (2 * 48000 * 60, 2 * 48000 * 60));
        let onset = |all: &[f32], second: usize| {
            let from = (second * 48000 - 4000) * 2;
            all[from..from + 16000].iter().position(|v| *v > 0.3).map(|i| i as f64 / 2. / 48.)
        };
        for second in [1, 20, 40, 58] {
            let (x, y) = (onset(&a, second).unwrap(), onset(&b, second).unwrap());
            assert!((x - y).abs() < 45., "second {second}: {x} {y}");
        }
        // One used channel is as loud as it was.
        assert!(a.iter().copied().fold(0., f32::max) > 0.7);
    }

    #[test]
    fn two_loud_sounds_are_only_added() {
        let start = Instant::now();
        let folder = std::env::temp_dir().join(format!("lx-record-sum-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (one, two) in [(0.3, 0.4), (0.9, 0.8)] {
            let (mut voice, mut music) = (feed(48000, 1, start), feed(48000, 2, start));
            let (a, b) = (wave(48000, 1, 0., 1., 330., one), wave(48000, 2, 0., 1., 440., two));
            let mut desk = Desk::new(What::Both, [1., 1.]);
            let mut tape = Tape::new(&folder, format!("{one}"), 48000).unwrap();
            for i in 0..100 {
                voice.push(at(start, i as f64 * 0.01), &a[i * 480..(i + 1) * 480]);
                music.push(at(start, i as f64 * 0.01), &b[i * 960..(i + 1) * 960]);
                tape.write(&desk.mix(Some(&mut voice), Some(&mut music), i == 99)[0]).unwrap();
            }
            tape.close().unwrap();
            let by = (0.999 / tape.peak).min(1. / desk.scale);
            raise(&tape.files[0], by).unwrap();
            let sound: Vec<f32> = hound::WavReader::open(&tape.files[0]).unwrap().samples::<i32>().map(|v| v.unwrap() as f32 / 8388608.).collect();
            let sum: Vec<f32> = b.iter().enumerate().map(|(i, m)| m + a[i / 2]).collect();
            let top = sum.iter().fold(0f32, |a, v| a.max(v.abs()));
            // Quiet enough: not changed at all. Otherwise all of it is quieter by the same.
            let all = if top < 0.999 { 1. } else { 0.999 / top };
            assert_eq!(sound.len(), sum.len());
            assert!(sound.iter().zip(&sum).all(|(o, s)| (o - s * all).abs() < 1e-6), "{one}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_piece_goes_out_or_in_without_a_crack() {
        let start = Instant::now();
        for over in [0.05, -0.05] {
            let mut f = feed(48000, 1, start);
            f.push(start, &wave(48000, 1, 0., 1., 100., 0.5));
            let before = f.queue.len() as i64;
            f.shift(over);
            assert_eq!(f.queue.len() as i64 - before, (-over * 48000.) as i64);
            assert!((f.over() + over).abs() < 0.001);
            assert!(f.queue.windows(2).all(|w| (w[0] - w[1]).abs() < 0.012), "{over}");
        }
    }
}
