//! Twelve seconds of 16 kHz mono PCM from the speakers (WASAPI loopback) or the microphone. On macOS
//! `tap.rs` does the listening.
//! The device is opened only while a recognition the user started is running.
use crate::Result;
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
const SECONDS: usize = 12;
const MIN_SECONDS: usize = 3;
const TIMEOUT: Duration = Duration::from_secs(15);
const QUIET: f64 = 32.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Input {
    System,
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
            out: Vec::with_capacity(RATE as usize * SECONDS),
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

fn listen<T: SizedSample>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut take: impl FnMut(&mut dyn Iterator<Item = f64>) + Send + 'static,
    failed: mpsc::Sender<String>,
) -> Result<cpal::Stream>
where
    f64: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    Ok(device.build_input_stream(
        config,
        move |data: &[T], _| {
            take(&mut data.chunks_exact(channels).map(|frame| frame.iter().map(|v| f64::from_sample(*v)).sum::<f64>() / channels as f64));
        },
        move |e| {
            let _ = failed.send(e.to_string());
        },
        None,
    )?)
}

/// Starts to listen. `take` gets every sample once, all channels together.
pub(crate) fn open(device: &cpal::Device, config: &cpal::SupportedStreamConfig, take: impl FnMut(&mut dyn Iterator<Item = f64>) + Send + 'static, failed: mpsc::Sender<String>) -> Result<cpal::Stream> {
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
pub(crate) fn microphone() -> Result<(cpal::Device, cpal::SupportedStreamConfig)> {
    let device = cpal::default_host().default_input_device().ok_or("未找到麦克风")?;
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
                let room = (RATE as usize * SECONDS).saturating_sub(s.sound.out.len());
                s.sound.out.extend(more.into_iter().take(room));
            }
        }
    })?;
    Ok((helper, sink))
}
#[cfg(not(target_os = "macos"))]
fn begin(input: Input, output: &str, failed: mpsc::Sender<String>) -> Result<(cpal::Stream, Arc<Mutex<Take>>)> {
    let host = cpal::default_host();
    let (device, config) = match input {
        Input::System => {
            if !cfg!(windows) {
                return Err("此系统还不能识别电脑声音，请改用麦克风".into());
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
    };
    let sink = Arc::new(Mutex::new(Take::new(f64::from(config.sample_rate().0), true)));
    let filled = sink.clone();
    let take = move |samples: &mut dyn Iterator<Item = f64>| {
        let Ok(mut sink) = filled.lock() else { return };
        if sink.sound.out.len() < RATE as usize * SECONDS {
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
    let target = RATE as usize * SECONDS;
    let pcm = loop {
        if cancelled() {
            return Ok(None);
        }
        let error = failed.recv_timeout(Duration::from_millis(80)).ok();
        let mut state = sink.lock().map_err(|_| "录音已中断")?;
        let n = state.sound.out.len();
        progress((n as f32 / target as f32).min(1.));
        if n >= target || state.since.map_or(started.elapsed() > QUESTION, |at| at.elapsed() > TIMEOUT) || error.is_some() {
            if let Some(e) = error.filter(|_| n < RATE as usize * MIN_SECONDS) {
                return Err(if cfg!(target_os = "macos") { e } else { format!("录音设备已断开（{e}）") }.into());
            }
            break std::mem::take(&mut state.sound.out);
        }
    };
    drop(recording);
    if pcm.len() < RATE as usize * MIN_SECONDS || !audible(&pcm) {
        return Err(match input {
            Input::System => "没有听到声音，请先播放歌曲再识别",
            Input::Microphone => "麦克风没有收到声音，请靠近音源后重试",
        }
        .into());
    }
    Ok(Some(pcm))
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
