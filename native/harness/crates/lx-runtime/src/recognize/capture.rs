//! Twelve seconds of 16 kHz mono PCM from the speakers (WASAPI loopback) or the microphone. On macOS
//! `tap.rs` does the listening.
//! The device is opened only while a recognition the user started is running.
use crate::{record::Feed, Result};
use rodio::cpal::{
    self,
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, Sample, SampleFormat, SizedSample,
};
use std::{
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

pub const RATE: u32 = 16000;
const MIN_SECONDS: usize = 3;
/// Samples of a whole recording.
fn whole() -> usize {
    RATE as usize * crate::limits::LISTEN.get() as usize
}
fn timeout() -> Duration {
    crate::limits::LISTEN.seconds() + Duration::from_secs(3)
}
const QUIET: f64 = 32.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    /// Everything this computer plays.
    System,
    /// Only what this player and the programs it started play.
    Player,
    Microphone,
}

/// Averages every channel and every source sample that falls into one output sample.
pub(super) struct Resampler {
    step: f64,
    filled: f64,
    sum: f64,
    count: u32,
    pub(super) out: Vec<i16>,
}
impl Resampler {
    pub(super) fn new(rate: f64) -> Self {
        Self {
            step: f64::from(RATE) / rate,
            filled: 0.,
            sum: 0.,
            count: 0,
            out: Vec::with_capacity(whole()),
        }
    }
    pub(super) fn push(&mut self, value: f64) {
        self.sum += value;
        self.count += 1;
        self.filled += self.step;
        while self.filled >= 1. {
            self.filled -= 1.;
            let mean = self.sum / f64::from(self.count.max(1));
            self.out.push((mean * 32768.).round().clamp(-32768., 32767.) as i16);
            if self.filled < 1. {
                self.sum = 0.;
                self.count = 0;
            }
        }
    }
}

fn listen<T: SizedSample>(device: &cpal::Device, config: &cpal::StreamConfig, mut take: impl FnMut(Instant, &[f32]) + Send + 'static, failed: mpsc::Sender<String>) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let mut samples = Vec::new();
    Ok(device.build_input_stream(
        config,
        move |data: &[T], about| {
            samples.clear();
            samples.extend(data.iter().map(|v| f32::from_sample(*v)));
            // The first of them was heard a little ago.
            let ago = about.timestamp().callback.duration_since(&about.timestamp().capture).unwrap_or_default().min(Duration::from_secs(1));
            take(Instant::now().checked_sub(ago).unwrap_or_else(Instant::now), &samples);
        },
        move |e| {
            let _ = failed.send(e.to_string());
        },
        None,
    )?)
}
/// Starts to listen. `take` gets the samples of all channels in turn, and when the first of them was heard.
pub(crate) fn open_raw(device: &cpal::Device, config: &cpal::SupportedStreamConfig, take: impl FnMut(Instant, &[f32]) + Send + 'static, failed: mpsc::Sender<String>) -> Result<cpal::Stream> {
    let format = config.sample_format();
    let config = config.config();
    let stream = match format {
        SampleFormat::F32 => listen::<f32>(device, &config, take, failed),
        SampleFormat::I16 => listen::<i16>(device, &config, take, failed),
        SampleFormat::I32 => listen::<i32>(device, &config, take, failed),
        SampleFormat::U8 => listen::<u8>(device, &config, take, failed),
        other => Err(format!("不支持的录音格式 {other}").into()),
    }?;
    stream.play()?;
    Ok(stream)
}
/// The same with one value for every sample, all channels together.
pub(crate) fn open(device: &cpal::Device, config: &cpal::SupportedStreamConfig, mut take: impl FnMut(&mut dyn Iterator<Item = f64>) + Send + 'static, failed: mpsc::Sender<String>) -> Result<cpal::Stream> {
    let channels = config.channels().max(1) as usize;
    open_raw(device, config, move |_, samples| take(&mut samples.chunks_exact(channels).map(|f| f.iter().map(|v| f64::from(*v)).sum::<f64>() / channels as f64)), failed)
}
/// The microphone the user chose, for everything that listens: recordings, the pitch of the voice and finding songs.
/// Empty for that of the system.
static CHOSEN: Mutex<String> = Mutex::new(String::new());
pub fn choose_microphone(name: &str) {
    *hold(&CHOSEN) = name.into();
}
#[cfg(target_os = "macos")]
pub(crate) fn chosen() -> String {
    hold(&CHOSEN).clone()
}
/// Names of all microphones, and which one the system uses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Microphones {
    pub all: Vec<String>,
    pub usual: String,
}
static FOUND: Mutex<Option<Microphones>> = Mutex::new(None);
/// What the last search found.
pub fn microphones() -> Microphones {
    hold(&FOUND).clone().unwrap_or_default()
}
/// The first time somebody wants to see them. Not at the start: it takes a moment, and a program that looks at
/// microphones before anybody asked it to makes people wonder.
pub fn want_microphones() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(find_microphones);
}
/// What a device is called here. `None` for what is of no use for singing or listening.
#[cfg(not(target_os = "android"))]
pub(crate) fn title(name: &str, input: bool) -> Option<String> {
    // An iPhone has one microphone at a time and gives it no name.
    Some(if cfg!(target_os = "ios") && input && name == "Default Device" { "系统麦克风" } else { name }.into())
}
#[cfg(target_os = "android")]
pub(crate) use of_android as title;
/// A phone says `product:kind:place`, and names the line of its calls and the radio as well.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn of_android(name: &str, input: bool) -> Option<String> {
    // The product and the place may have colons of their own.
    let parts: Vec<&str> = name.split(':').collect();
    let (at, title) = parts.iter().enumerate().skip(1).find_map(|(at, kind)| {
        Some((at, match (*kind, input) {
            ("BuiltinMic", true) if parts.get(at + 1) == Some(&"back") => "内置麦克风（背面）",
            ("BuiltinMic", true) => "内置麦克风",
            ("WiredHeadset", true) => "有线耳机的麦克风",
            ("LineAnalog" | "LineDigital" | "AuxLine", true) => "线路输入",
            ("BuiltinSpeaker", false) => "扬声器",
            ("WiredHeadset" | "WiredHeadphones", false) => "有线耳机",
            ("LineAnalog" | "LineDigital" | "AuxLine", false) => "线路输出",
            ("Hdmi" | "HdmiArc" | "HdmiEarc", false) => "HDMI",
            ("UsbDevice" | "UsbHeadset" | "UsbAccessory" | "BleHeadset" | "Bus", _) | ("BluetoothSCO", true) | ("BluetoothA2DP" | "BleSpeaker" | "HearingAid" | "Dock", false) => "",
            _ => return None,
        }))
    })?;
    Some(if title.is_empty() { parts[..at].join(":") } else { title.into() })
}
/// Every name once.
pub(crate) fn once(all: impl Iterator<Item = String>) -> Vec<String> {
    all.fold(Vec::new(), |mut done, name| {
        if !done.contains(&name) {
            done.push(name);
        }
        done
    })
}
#[test]
fn devices_of_a_phone() {
    let all = ["default", "NP05J:BuiltinEarpiece", "NP05J:BuiltinSpeaker", "NP05J:Telephony", "NP05J:BuiltinMic:bottom", "NP05J:BuiltinMic:back", "NP05J:FmTuner", "USB: Audio:UsbDevice:card=1;device=0", "My Buds:BluetoothSCO:00:11:22:33:44:55", "My Buds:BluetoothA2DP:00:11:22:33:44:55", "NP05J:BuiltinMic:bottom"];
    let shown = |input| once(all.iter().filter_map(|n| of_android(n, input)));
    assert_eq!(shown(true), ["内置麦克风", "内置麦克风（背面）", "USB: Audio", "My Buds"]);
    assert_eq!(shown(false), ["扬声器", "USB: Audio", "My Buds"]);
}
/// Asking the system takes a moment, so nobody waits for it.
pub fn find_microphones() {
    let _ = std::thread::Builder::new().name("lx-microphones".into()).spawn(|| {
        let now = if test() {
            Microphones { all: vec!["Test microphone".into(), "Second microphone".into()], usual: "Test microphone".into() }
        } else {
            let host = cpal::default_host();
            let all = host.input_devices().map(|d| once(d.filter_map(|d| title(&d.name().ok()?, true)))).unwrap_or_default();
            Microphones { all, usual: host.default_input_device().and_then(|d| title(&d.name().ok()?, true)).unwrap_or_default() }
        };
        let new = Some(now);
        let mut old = hold(&FOUND);
        if *old != new {
            *old = new;
            drop(old);
            crate::pulse::wake();
        }
    });
}
/// How loud the microphone is right now, 0 to 1 as a meter shows it. `None` while none is open.
pub fn level() -> Option<f32> {
    let (peak, when) = (*hold(&LEVEL))?;
    let since = when.elapsed().as_secs_f32();
    // It falls as fast as a needle would.
    (since < 1.).then(|| ((20. * peak.max(1e-5).log10() + 54.) / 54. - since * 1.5).clamp(0., 1.))
}
static LEVEL: Mutex<Option<(f32, Instant)>> = Mutex::new(None);
pub(crate) fn heard(samples: &[f32]) {
    let peak = samples.iter().fold(0f32, |p, v| p.max(v.abs()));
    let mut now = hold(&LEVEL);
    // The highest of the last moment, or pieces of a few milliseconds would make it tremble.
    if now.is_none_or(|(old, when)| peak >= old || when.elapsed() > Duration::from_millis(70)) {
        *now = Some((peak, Instant::now()));
    }
}
pub(crate) fn microphone() -> Result<(cpal::Device, cpal::SupportedStreamConfig)> {
    let (host, chosen) = (cpal::default_host(), hold(&CHOSEN).clone());
    let own = if chosen.is_empty() { None } else { host.input_devices().ok().and_then(|mut all| all.find(|d| d.name().is_ok_and(|n| title(&n, true).is_some_and(|t| t == chosen)))) };
    // One that is not plugged in must not keep the user from singing.
    let device = own.or_else(|| host.default_input_device()).ok_or("未找到麦克风")?;
    let config = device.default_input_config().map_err(|e| format!("无法使用麦克风，请检查系统的麦克风权限（{e}）"))?;
    Ok((device, config))
}

pub fn audible(pcm: &[i16]) -> bool {
    let energy: f64 = pcm.iter().map(|v| f64::from(*v).powi(2)).sum();
    (energy / pcm.len().max(1) as f64).sqrt() >= QUIET
}

/// Starts to fill `sink`. The recording ends when the result is dropped. Problems go to `failed`.
#[cfg(target_os = "macos")]
fn begin(input: Input, _: &str, failed: mpsc::Sender<String>) -> Result<(super::tap::Helper, Arc<Mutex<Take>>)> {
    use super::tap::{self, Said};
    let sink = Arc::new(Mutex::new(Take::new(f64::from(RATE), false)));
    let filled = sink.clone();
    let helper = tap::start(input, move |said| match said {
        Said::Failed(e) => {
            let _ = failed.send(e);
        }
        Said::Ready => {
            if let Ok(mut s) = filled.lock() {
                s.since = Some(Instant::now());
            }
        }
        Said::Sound(more) => {
            if let Ok(mut s) = filled.lock() {
                let room = whole().saturating_sub(s.sound.out.len());
                s.sound.out.extend(more.into_iter().take(room));
            }
        }
    })?;
    Ok((helper, sink))
}
// ---- For whole recordings: every channel as it is. ----

/// Fills `feed` until the result is dropped. Problems go to `failed`. The system may ask the user first; the feed
/// has a rate once that is over.
#[cfg(target_os = "macos")]
pub(crate) fn stream(input: Input, _: &str, feed: Arc<Mutex<Feed>>, failed: mpsc::Sender<String>) -> Result<Stream> {
    use super::tap::{self, Raw};
    if test() {
        return Ok(Stream::new(Tone::start(input, feed)));
    }
    Ok(Stream::new(tap::start_raw(input, move |said| match said {
        Raw::Failed(e) => {
            let _ = failed.send(e);
        }
        Raw::Ready(rate, channels) => hold(&feed).ready(rate, channels),
        Raw::Sound(at, samples) => {
            if input == Input::Microphone {
                heard(&samples);
            }
            hold(&feed).push(at, &samples);
        }
    })?))
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn stream(input: Input, output: &str, feed: Arc<Mutex<Feed>>, failed: mpsc::Sender<String>) -> Result<Stream> {
    if test() {
        return Ok(Stream::new(Tone::start(input, feed)));
    }
    #[cfg(not(windows))]
    if input == Input::Player || input == Input::System && cfg!(any(target_os = "android", target_os = "ios")) {
        return Ok(Stream::new(crate::tee::Tap::start(feed)));
    }
    let (device, config) = source(input, output)?;
    #[cfg(windows)]
    if input == Input::Player {
        if let Ok(own) = super::own::start(std::process::id(), config.sample_rate().0, feed.clone(), failed.clone()) {
            return Ok(Stream::new(own));
        }
    }
    hold(&feed).ready(config.sample_rate().0, config.channels().into());
    let voice = input == Input::Microphone;
    // What Windows does to a microphone is made for calls: it takes a song for noise.
    cpal::plain_input(voice);
    let all = open_raw(&device, &config, move |at, samples| {
        if voice {
            heard(samples);
        }
        hold(&feed).push(at, samples);
    }, failed);
    cpal::plain_input(false);
    let all = all?;
    Ok(Stream { apart: input != Input::Player, ..Stream::new(all) })
}
/// The microphone open for its `level` alone. Closes when it is dropped.
pub struct Ear {
    stop: Arc<std::sync::atomic::AtomicBool>,
    error: Arc<Mutex<String>>,
}
impl Ear {
    pub fn open() -> Self {
        let ear = Self { stop: Default::default(), error: Default::default() };
        let (stop, error) = (ear.stop.clone(), ear.error.clone());
        std::thread::spawn(move || {
            let (tx, failed) = mpsc::channel();
            let trouble = match stream(Input::Microphone, "", Arc::new(Mutex::new(Feed::new(Duration::ZERO))), tx) {
                Ok(_open) => loop {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    if let Ok(e) = failed.recv_timeout(Duration::from_millis(100)) {
                        break e;
                    }
                },
                Err(e) => e.to_string(),
            };
            *hold(&error) = trouble;
            crate::pulse::wake();
        });
        ear
    }
    pub fn error(&self) -> Option<String> {
        Some(hold(&self.error).clone()).filter(|e| !e.is_empty())
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
/// Ends when it is dropped.
pub(crate) struct Stream {
    _open: Box<dyn std::any::Any>,
    /// False where the sound of the player could not be told from that of the others.
    pub apart: bool,
}
impl Stream {
    fn new(open: impl std::any::Any) -> Self {
        Self { _open: Box::new(open), apart: true }
    }
}
fn hold<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
/// Checks neither open the microphone of whoever runs them nor listen to the computer.
fn test() -> bool {
    std::env::var_os("LX_NULL_AUDIO").is_some()
}
/// Two tones instead: 440 Hz for what plays, 330 Hz for the voice.
struct Tone(Arc<std::sync::atomic::AtomicBool>);
impl Tone {
    fn start(input: Input, feed: Arc<Mutex<Feed>>) -> Self {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let (rate, channels, tone) = if input != Input::Microphone { (48000u32, 2, 440.) } else { (44100, 1, 330.) };
        hold(&feed).ready(rate, channels);
        std::thread::spawn(move || {
            let (start, mut frames) = (Instant::now(), 0u64);
            while !stopped.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let to = (start.elapsed().as_secs_f64() * f64::from(rate)) as u64;
                let sound: Vec<f32> = (frames..to).flat_map(|i| vec![((i as f64 / f64::from(rate) * tone * std::f64::consts::TAU).sin() * 0.3) as f32; channels]).collect();
                if input == Input::Microphone {
                    heard(&sound);
                }
                hold(&feed).push(start + Duration::from_secs_f64(frames as f64 / f64::from(rate)), &sound);
                frames = to;
            }
        });
        Self(stop)
    }
}
impl Drop for Tone {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The device to listen to and how. That of the speakers gives what they play.
#[cfg(not(target_os = "macos"))]
fn source(input: Input, output: &str) -> Result<(cpal::Device, cpal::SupportedStreamConfig)> {
    let host = cpal::default_host();
    Ok(match input {
        Input::System | Input::Player => {
            if !cfg!(windows) {
                return Err("此系统还不能听电脑的声音，请改用麦克风".into());
            }
            let device = if output.is_empty() {
                None
            } else {
                host.output_devices()?.find(|d| d.name().is_ok_and(|n| n == output))
            };
            let device = device
                .or_else(|| host.default_output_device())
                .ok_or("未找到系统播放设备")?;
            let config = device.default_output_config()?;
            (device, config)
        }
        Input::Microphone => microphone()?,
    })
}
#[cfg(not(target_os = "macos"))]
fn begin(input: Input, output: &str, failed: mpsc::Sender<String>) -> Result<(cpal::Stream, Arc<Mutex<Take>>)> {
    let (device, config) = source(input, output)?;
    let sink = Arc::new(Mutex::new(Take::new(f64::from(config.sample_rate().0), true)));
    let filled = sink.clone();
    let take = move |samples: &mut dyn Iterator<Item = f64>| {
        let Ok(mut sink) = filled.lock() else { return };
        if sink.sound.out.len() < whole() {
            samples.for_each(|v| sink.sound.push(v));
        }
    };
    Ok((open(&device, &config, take, failed)?, sink))
}
struct Take {
    sound: Resampler,
    /// Nothing before the user has answered whether we may listen.
    since: Option<Instant>,
}
impl Take {
    fn new(rate: f64, ready: bool) -> Self {
        Self { sound: Resampler::new(rate), since: ready.then(Instant::now) }
    }
}

/// `output` names the player's own output device. Empty means the system default.
/// Returns `None` when cancelled.
pub fn record(
    input: Input,
    output: &str,
    progress: impl Fn(f32),
    cancelled: impl Fn() -> bool,
) -> Result<Option<Vec<i16>>> {
    let (tx, failed) = mpsc::channel();
    let (recording, sink) = begin(input, output, tx)?;
    // Until the user has answered the question of the system.
    const QUESTION: Duration = Duration::from_secs(120);
    let started = Instant::now();
    let target = whole();
    let pcm = loop {
        if cancelled() {
            return Ok(None);
        }
        let error = failed.recv_timeout(Duration::from_millis(80)).ok();
        let mut state = sink.lock().map_err(|_| "录音已中断")?;
        let n = state.sound.out.len();
        progress((n as f32 / target as f32).min(1.));
        if n >= target || state.since.map_or(started.elapsed() > QUESTION, |at| at.elapsed() > timeout()) || error.is_some() {
            if let Some(e) = error.filter(|_| n < RATE as usize * MIN_SECONDS) {
                return Err(if cfg!(target_os = "macos") { e } else { format!("录音设备已断开（{e}）") }.into());
            }
            break std::mem::take(&mut state.sound.out);
        }
    };
    drop(recording);
    if pcm.len() < RATE as usize * MIN_SECONDS || !audible(&pcm) {
        return Err(match input {
            Input::System | Input::Player => "没有听到声音，请先播放歌曲再识别",
            Input::Microphone => "麦克风没有收到声音，请靠近音源后重试",
        }
        .into());
    }
    Ok(Some(pcm))
}

#[test]
fn the_meter_rises_and_falls() {
    heard(&[0.5, -1.]);
    assert!(level().unwrap() > 0.9);
    heard(&[0.001]);
    assert!(level().unwrap() > 0.9, "it does not tremble");
    std::thread::sleep(Duration::from_millis(80));
    heard(&[0.001]);
    assert!(level().unwrap() < 0.01);
}
#[test]
fn resamples_common_rates_without_drift() {
    for rate in [8000, 16000, 44100, 48000, 96000] {
        let mut r = Resampler::new(f64::from(rate));
        for i in 0..rate * 2 {
            r.push((f64::from(i) / f64::from(rate) * 200. * std::f64::consts::TAU).sin() * 0.5);
        }
        assert!((r.out.len() as i64 - 32000).abs() <= 1, "{rate} {}", r.out.len());
        let crossings = r.out.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        assert!((399..=401).contains(&crossings), "{rate} {crossings}");
        assert!(audible(&r.out));
    }
    assert!(!audible(&[3; 100]));
}
/// Needs a virtual cable with these names, so no real microphone opens: `LX_CABLE='CABLE Input|CABLE Output' cargo test -- --ignored cable`.
#[cfg(windows)]
#[test]
#[ignore]
fn a_cable_gives_the_sound_as_it_is() {
    use rodio::Source;
    let names = std::env::var("LX_CABLE").unwrap();
    let (into, out) = names.split_once('|').unwrap();
    let host = cpal::default_host();
    let player = host.output_devices().unwrap().find(|d| d.name().unwrap().starts_with(into)).unwrap();
    let ear = host.input_devices().unwrap().map(|d| d.name().unwrap()).find(|n| n.starts_with(out)).unwrap();
    choose_microphone(&ear);
    let play = rodio::OutputStreamBuilder::from_device(player).unwrap().open_stream().unwrap();
    play.mixer().add(rodio::source::SineWave::new(1000.).amplify(0.1));
    let heard = Arc::new(Mutex::new((0u32, Vec::<f32>::new())));
    for plain in [false, true] {
        let (device, config) = microphone().unwrap();
        let (sink, channels) = (heard.clone(), usize::from(config.channels()));
        *hold(&sink) = (config.sample_rate().0, vec![]);
        cpal::plain_input(plain);
        let stream = open_raw(&device, &config, move |_, s| hold(&sink).1.extend(s.iter().step_by(channels)), mpsc::channel().0).unwrap();
        cpal::plain_input(false);
        std::thread::sleep(Duration::from_millis(1500));
        drop(stream);
        let (rate, all) = std::mem::take(&mut *hold(&heard));
        let all = &all[all.len() / 2..];
        let sum = |tone: f64, turn: f64| all.iter().enumerate().map(|(i, v)| f64::from(*v) * (i as f64 / f64::from(rate) * tone * std::f64::consts::TAU + turn).sin()).sum::<f64>() / all.len() as f64 * 2.;
        let level = sum(1000., 0.).hypot(sum(1000., std::f64::consts::FRAC_PI_2));
        let power = all.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / all.len() as f64;
        println!("plain {plain}: {rate} Hz, level {level:.4}, everything else {:.1} dB", 10. * ((power - level * level / 2.).max(1e-15) / power).log10());
        assert!(level > 0.05);
    }
}
