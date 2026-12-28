//! Turns a song into another audio format: WAV by itself, FLAC, ALAC, MP3 and AAC with the encoders
//! of Windows or macOS, and what they lack or the decoder cannot read with `ffmpeg` or MPV when there is one.
#[cfg(target_os = "macos")]
#[path = "apple.rs"]
mod system;
mod queue;
mod resample;
pub(crate) use resample::Resampler as Rates;
pub use queue::quiet_thread as quiet;
pub use queue::{add, list, news, recover, remove, retry, revision, stop, Task};

use crate::{quality, Result};
use lofty::{config::WriteOptions, prelude::*};
use rodio::{Decoder, Source};
use std::{
    fs::{self, File},
    io::BufWriter,
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Flac,
    Alac,
    Wav,
    Wavpack,
    Mp3,
    Aac,
}
pub const ALL: [Format; 6] = [Format::Flac, Format::Alac, Format::Wav, Format::Wavpack, Format::Mp3, Format::Aac];
impl Format {
    /// The names of the original.
    pub fn id(self) -> &'static str {
        ["flac", "alac", "wav", "wavpack", "mp3", "aac"][self as usize]
    }
    pub fn named(id: &str) -> Option<Self> {
        ALL.into_iter().find(|f| f.id() == id)
    }
    pub fn label(self) -> &'static str {
        ["FLAC", "ALAC / M4A", "WAV", "WavPack", "MP3（320 kbps）", "AAC / M4A（192 kbps）"][self as usize]
    }
    pub fn ext(self) -> &'static str {
        ["flac", "m4a", "wav", "wv", "mp3", "m4a"][self as usize]
    }
    fn lossy(self) -> bool {
        matches!(self, Self::Mp3 | Self::Aac)
    }
    /// Whether this computer can write it.
    pub fn usable(self) -> bool {
        match self {
            Self::Wav => true,
            _ => self.by_system() || ffmpeg().is_some() || crate::mpv::installed(),
        }
    }
    /// Whether the system brings the encoder.
    fn by_system(self) -> bool {
        match self {
            Self::Flac | Self::Alac | Self::Aac => cfg!(any(windows, target_os = "macos")),
            Self::Mp3 => cfg!(windows),
            Self::Wav | Self::Wavpack => false,
        }
    }
}

/// Beside the program or on the search path.
fn ffmpeg() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
            let own = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_owned()));
            let path = std::env::var_os("PATH").unwrap_or_default();
            // A program opened from the Finder does not get the search path of the shell.
            let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from).into_iter().filter(|_| cfg!(target_os = "macos"));
            own.into_iter().chain(std::env::split_paths(&path)).chain(usual).filter(|p| p.is_absolute()).map(|dir| dir.join(name)).find(|p| p.is_file())
        })
        .as_deref()
}

/// Where samples go.
enum Out {
    Wave(hound::WavWriter<BufWriter<File>>),
    #[cfg(any(windows, target_os = "macos"))]
    System(system::Encoder),
}
impl Out {
    fn open(to: &Path, format: Format, channels: u16, rate: u32, bits: u16) -> Result<Self> {
        if format == Format::Wav {
            let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: bits, sample_format: hound::SampleFormat::Int };
            return Ok(Self::Wave(hound::WavWriter::new(BufWriter::new(File::create(to)?), spec)?));
        }
        #[cfg(any(windows, target_os = "macos"))]
        return Ok(Self::System(system::Encoder::open(to, format, channels, rate, bits)?));
        #[cfg(not(any(windows, target_os = "macos")))]
        Err("这个系统需要 ffmpeg 才能转换为该格式".into())
    }
    fn write(&mut self, samples: &[f32], bits: u16) -> Result<()> {
        // Decoders divide by this number, so lossless audio comes out bit for bit.
        let full = (1i64 << (bits - 1)) as f64;
        let whole = |v: &f32| (*v as f64 * full).round().clamp(-full, full - 1.) as i32;
        match self {
            Self::Wave(out) => {
                for v in samples {
                    out.write_sample(whole(v))?;
                }
                Ok(())
            }
            #[cfg(any(windows, target_os = "macos"))]
            Self::System(out) => {
                let bytes = bits as usize / 8;
                let mut raw = Vec::with_capacity(samples.len() * bytes);
                for v in samples {
                    raw.extend_from_slice(&whole(v).to_le_bytes()[..bytes]);
                }
                out.write(&raw)
            }
        }
    }
    fn finish(self) -> Result<()> {
        match self {
            Self::Wave(out) => Ok(out.finalize()?),
            #[cfg(any(windows, target_os = "macos"))]
            Self::System(out) => out.finish(),
        }
    }
}

/// Converts `from` and gives the result its name only when it is complete. `progress` gets the
/// percentage and returns false to stop.
pub fn run(from: &Path, to: &Path, format: Format, progress: &mut dyn FnMut(u8) -> bool) -> Result<()> {
    if to.exists() {
        return Err("同名文件已存在".into());
    }
    let name = to.file_name().ok_or("无效的输出路径")?.to_string_lossy();
    let part = to.with_file_name(format!("{name}.lxpart.{}", format.ext()));
    let result = write(from, &part, format, progress).and_then(|()| {
        // A song without its title is still worth keeping.
        let _ = copy_tags(from, &part);
        fs::rename(&part, to).map_err(Into::into)
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn write(from: &Path, to: &Path, format: Format, progress: &mut dyn FnMut(u8) -> bool) -> Result<()> {
    if format.by_system() || format == Format::Wav {
        let file = File::open(from)?;
        match Decoder::try_from(file) {
            Ok(audio) => return encode(audio, from, to, format, progress),
            Err(e) if ffmpeg().is_none() && !crate::mpv::installed() => return Err(format!("无法解码这个文件（{e}）").into()),
            Err(_) => {}
        }
    }
    external(from, to, format, progress)
}

fn encode(audio: impl Source, from: &Path, to: &Path, format: Format, progress: &mut dyn FnMut(u8) -> bool) -> Result<()> {
    let (channels, rate) = (audio.channels(), audio.sample_rate());
    let length = audio.total_duration();
    let spec = File::open(from).ok().and_then(|f| quality::of_file(&f, f.metadata().ok()?.len()));
    let deep = spec.is_some_and(|s| !s.lossy() && s.bits.is_some_and(|b| b > 16));
    let bits = if deep && !format.lossy() { 24 } else { 16 };
    if channels > 2 && !format.lossy() && format != Format::Wav {
        return Err("多声道音频只能转换为 WAV、MP3 或 AAC".into());
    }
    let out_channels = if format.lossy() { channels.min(2) } else { channels };
    // The encoders know a handful of rates; anything else goes to the next one of its family.
    let kept = match format {
        Format::Wav | Format::Wavpack => true,
        Format::Mp3 => matches!(rate, 32000 | 44100 | 48000),
        Format::Aac => matches!(rate, 44100 | 48000),
        Format::Flac | Format::Alac => matches!(rate, 44100 | 48000 | 88200 | 96000 | 176_400 | 192_000),
    };
    let times = if format.lossy() || rate < 192_000 { 1 } else { 4 };
    let out_rate = if kept { rate } else { times * if rate % 11025 == 0 { 44100 } else { 48000 } };
    let mut out = Out::open(to, format, out_channels, out_rate, bits)?;
    let mut turn = (rate != out_rate).then(|| resample::Resampler::new(rate, out_rate, out_channels as usize));
    let block = rate as usize / 5 * channels as usize;
    let (mut samples, mut ready) = (Vec::with_capacity(block), Vec::new());
    let mut frames = 0u64;
    let mut shown = u8::MAX;
    let mut audio = audio;
    loop {
        samples.clear();
        samples.extend(audio.by_ref().take(block));
        samples.truncate(samples.len() / channels as usize * channels as usize);
        let end = samples.len() < block;
        frames += (samples.len() / channels as usize) as u64;
        if channels > out_channels {
            fold(&mut samples, channels as usize);
        }
        match &mut turn {
            Some(turn) => {
                ready.clear();
                turn.push(&samples, end, &mut ready);
                out.write(&ready, bits)?;
            }
            None if samples.is_empty() => {}
            None => out.write(&samples, bits)?,
        }
        let percent = length.map_or(0., |d| frames as f64 * 100. / rate as f64 / d.as_secs_f64().max(0.001)).min(99.) as u8;
        if percent != shown {
            shown = percent;
            if !progress(percent) {
                return Err("已取消".into());
            }
        }
        if end {
            break;
        }
    }
    // The decoder ends quietly at damaged data. The source may be deleted next, so half a song is an error.
    let seconds = frames as f64 / rate as f64;
    if frames == 0 || length.is_some_and(|d| seconds + 2. < d.as_secs_f64()) {
        return Err(format!("音频不完整，只能解码前 {seconds:.0} 秒").into());
    }
    out.finish()
}
/// Front, centre and surround to two channels.
pub(crate) fn fold(samples: &mut Vec<f32>, channels: usize) {
    let mut out = Vec::with_capacity(samples.len() / channels * 2);
    for frame in samples.chunks_exact(channels) {
        let side = |first: usize| {
            let centre = frame.get(2).copied().unwrap_or(0.) * 0.707;
            // Channel 3 is the bass channel; behind it left and right alternate.
            let back: f32 = frame.iter().skip(4 + first).step_by(2).sum();
            (frame[first] + centre + back * 0.707) * 0.5
        };
        out.extend([side(0), side(1)]);
    }
    *samples = out;
}

fn external(from: &Path, to: &Path, format: Format, progress: &mut dyn FnMut(u8) -> bool) -> Result<()> {
    use std::{io::Read, process::{Command, Stdio}};
    let Some(program) = ffmpeg() else { return by_mpv(from, to, format, progress) };
    let codec: &[&str] = match format {
        Format::Flac => &["flac"],
        Format::Alac => &["alac"],
        Format::Wav => &["pcm_s24le"],
        Format::Wavpack => &["wavpack"],
        Format::Mp3 => &["libmp3lame", "-b:a", "320k"],
        Format::Aac => &["aac", "-b:a", "192k"],
    };
    let mut command = Command::new(program);
    command.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-progress", "pipe:1", "-y", "-i"]).arg(from);
    command.args(["-map", "0:a:0", "-map_metadata", "0", "-c:a"]).args(codec).arg(to);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::process::hide_window(&mut command);
    let mut child = command.spawn()?;
    let mut errors = child.stderr.take().ok_or("ffmpeg 没有输出")?;
    let reason = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = errors.by_ref().take(64 * 1024).read_to_string(&mut text);
        let _ = std::io::copy(&mut errors, &mut std::io::sink());
        text
    });
    let seconds = lofty::read_from_path(from).map_or(0., |f| f.properties().duration().as_secs_f64());
    let lines = std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().ok_or("ffmpeg 没有输出")?));
    for line in lines.map_while(|l| l.ok()) {
        let Some(at) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) else { continue };
        if !progress(if seconds > 0. { (at / 10_000. / seconds).clamp(0., 99.) as u8 } else { 0 }) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("已取消".into());
        }
    }
    if child.wait()?.success() {
        return Ok(());
    }
    let reason = reason.join().unwrap_or_default();
    Err(format!("ffmpeg：{}", reason.lines().last().unwrap_or("转换失败")).into())
}

/// MPV writes files too, and is more often there than `ffmpeg`.
fn by_mpv(from: &Path, to: &Path, format: Format, progress: &mut dyn FnMut(u8) -> bool) -> Result<()> {
    use std::{io::Read, process::{Command, Stdio}, time::Duration};
    if format.by_system() {
        // The system writes these better, so only the reading is left to MPV.
        let wave = to.with_extension("lxpart.wav");
        let done = by_mpv(from, &wave, Format::Wav, &mut |p| progress(p / 2)).and_then(|()| {
            encode(Decoder::try_from(File::open(&wave)?)?, &wave, to, format, &mut |p| progress(50 + p / 2))
        });
        let _ = fs::remove_file(wave);
        return done;
    }
    let program = crate::mpv::executable().map_err(|_| "转换这个格式需要 MPV 或 ffmpeg，可以在设置的「播放」里安装 MPV")?;
    // One channel stays one: MPV makes it quieter when it spreads it over two.
    let codec: &[&str] = match format {
        Format::Flac => &["--of=flac", "--oac=flac"],
        Format::Alac => &["--of=ipod", "--oac=alac"],
        Format::Wav => &["--of=wav", "--oac=pcm_s24le"],
        Format::Wavpack => &["--of=wv", "--oac=wavpack"],
        Format::Mp3 => &["--of=mp3", "--oac=libmp3lame", "--oacopts=b=320k", "--audio-channels=mono,stereo"],
        Format::Aac => &["--of=ipod", "--oac=aac", "--oacopts=b=192k", "--audio-channels=mono,stereo"],
    };
    let mut out = std::ffi::OsString::from("--o=");
    out.push(to);
    let mut command = Command::new(program);
    command.args(["--no-config", "--vid=no", "--sid=no", "--load-scripts=no", "--input-terminal=no", "--msg-level=all=error", "--term-status-msg="]);
    command.args(codec).arg(out).arg("--").arg(from);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    crate::process::hide_window(&mut command);
    let mut child = command.spawn()?;
    // It complains there.
    let mut errors = child.stdout.take().ok_or("MPV 没有输出")?;
    let reason = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = errors.by_ref().take(64 * 1024).read_to_string(&mut text);
        let _ = std::io::copy(&mut errors, &mut std::io::sink());
        text
    });
    let seconds = lofty::read_from_path(from).map_or(0., |f| f.properties().duration().as_secs_f64());
    // Only known for these: how large the file will be.
    let whole = seconds * match format { Format::Mp3 => 40_000., Format::Aac => 24_000., _ => 0. };
    let ended = loop {
        if let Some(ended) = child.try_wait()? {
            break ended;
        }
        let done = fs::metadata(to).map_or(0., |m| m.len() as f64);
        if !progress(if whole > 0. { (done * 100. / whole).clamp(0., 99.) as u8 } else { 0 }) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("已取消".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if ended.success() && fs::metadata(to).is_ok_and(|m| m.len() > 0) {
        return Ok(());
    }
    let reason = reason.join().unwrap_or_default();
    Err(format!("MPV：{}", reason.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("转换失败")).into())
}

fn copy_tags(from: &Path, to: &Path) -> Result<()> {
    let source = lofty::read_from_path(from)?;
    let Some(tag) = source.primary_tag().or_else(|| source.first_tag()) else { return Ok(()) };
    let mut tag = tag.clone();
    tag.re_map(lofty::probe::Probe::open(to)?.guess_file_type()?.file_type().ok_or("未知格式")?.primary_tag_type());
    tag.save_to_path(to, WriteOptions::default())?;
    Ok(())
}

#[cfg(windows)]
mod system {
    use super::Format;
    use crate::Result;
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};

    extern "C" {
        fn lx_encode_open(path: *const u16, kind: i32, channels: u32, rate: u32, bits: u32, error: *mut i32) -> *mut c_void;
        fn lx_encode_write(encoder: *mut c_void, pcm: *const c_void, frames: u32) -> i32;
        fn lx_encode_close(encoder: *mut c_void, whole: i32) -> i32;
    }
    fn check(code: i32) -> Result<()> {
        match code as u32 {
            _ if code >= 0 => Ok(()),
            0xC00D36B4 | 0xC00D5212 => Err("系统编码器不支持这种采样率或声道数".into()),
            0x8007007E => Err("系统缺少媒体功能（Media Foundation）".into()),
            0x80070070 => Err("磁盘空间不足".into()),
            0x80070005 => Err("没有写入权限".into()),
            code => Err(format!("系统编码器出错（{code:08X}）").into()),
        }
    }
    /// Stays on the thread that made it.
    pub struct Encoder {
        raw: *mut c_void,
        frame: usize,
    }
    impl Encoder {
        pub fn open(to: &Path, format: Format, channels: u16, rate: u32, bits: u16) -> Result<Self> {
            let kind = match format {
                Format::Flac => 0,
                Format::Alac => 1,
                Format::Mp3 => 2,
                Format::Aac => 3,
                _ => return Err("系统没有这种编码器".into()),
            };
            let path: Vec<u16> = to.as_os_str().encode_wide().chain([0]).collect();
            let mut error = 0;
            let raw = unsafe { lx_encode_open(path.as_ptr(), kind, channels.into(), rate, bits.into(), &mut error) };
            check(error)?;
            if raw.is_null() {
                return Err("系统编码器没有启动".into());
            }
            Ok(Self { raw, frame: channels as usize * bits as usize / 8 })
        }
        pub fn write(&mut self, pcm: &[u8]) -> Result<()> {
            // Small pieces: the MP3 and AAC encoders take a second at most.
            for part in pcm.chunks(self.frame * 8192) {
                check(unsafe { lx_encode_write(self.raw, part.as_ptr().cast(), (part.len() / self.frame) as u32) })?;
            }
            Ok(())
        }
        pub fn finish(mut self) -> Result<()> {
            check(unsafe { lx_encode_close(std::mem::replace(&mut self.raw, std::ptr::null_mut()), 1) })
        }
    }
    impl Drop for Encoder {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                unsafe { lx_encode_close(self.raw, 0) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lx-convert-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }
    fn tone(path: &Path, rate: u32, bits: u16, channels: u16) -> Vec<i32> {
        let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: bits, sample_format: hound::SampleFormat::Int };
        let mut out = hound::WavWriter::create(path, spec).unwrap();
        let full = ((1i64 << (bits - 1)) - 1) as f64;
        let all: Vec<i32> = (0..rate as usize * 2 * channels as usize)
            .map(|i| {
                let at = (i / channels as usize) as f64 / rate as f64;
                ((at * std::f64::consts::TAU * if i % channels as usize == 0 { 440. } else { 660. }).sin() * 0.6 * full) as i32
            })
            .collect();
        all.iter().for_each(|v| out.write_sample(*v).unwrap());
        out.finalize().unwrap();
        all
    }
    fn whole(path: &Path, bits: u32) -> Vec<i32> {
        Decoder::try_from(File::open(path).unwrap()).unwrap().map(|v| (v as f64 * (1i64 << (bits - 1)) as f64).round() as i32).collect()
    }
    /// The strength of a tone in the left channel.
    fn strength(path: &Path, tone: f64) -> f64 {
        let audio = Decoder::try_from(File::open(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let (rate, channels) = (audio.sample_rate() as f64, audio.channels() as usize);
        let left: Vec<f32> = audio.step_by(channels).skip(rate as usize / 2).take(rate as usize).collect();
        let part = |f: fn(f64) -> f64| left.iter().enumerate().map(|(i, v)| *v as f64 * f(i as f64 * tone / rate * std::f64::consts::TAU)).sum::<f64>() * 2. / left.len() as f64;
        part(f64::sin).hypot(part(f64::cos))
    }

    #[test]
    fn lossless_formats_keep_every_sample() {
        let dir = folder("exact");
        for (rate, bits) in [(44100, 16), (96000, 24)] {
            let from = dir.join(format!("a{bits}.wav"));
            let all = tone(&from, rate, bits, 2);
            for format in [Format::Wav, Format::Flac, Format::Alac] {
                let to = dir.join(format!("{bits}-{}.{}", format.id(), format.ext()));
                run(&from, &to, format, &mut |_| true).unwrap();
                let got = whole(&to, bits.into());
                assert!(got.len() >= all.len() && got[..all.len()] == all, "{format:?} {bits}");
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    #[ignore = "needs MPV"]
    fn mpv_writes_what_the_system_cannot() {
        let dir = folder("mpv");
        for (rate, bits, channels) in [(44100, 16, 2), (48000, 24, 2), (48000, 16, 1)] {
            let from = dir.join(format!("{rate}-{bits}-{channels} 歌%d.wav"));
            tone(&from, rate, bits, channels);
            for format in [Format::Mp3, Format::Aac, Format::Flac, Format::Wavpack] {
                let to = dir.join(format!("{rate}-{bits}-{channels}-{} 歌%d.{}", format.id(), format.ext()));
                by_mpv(&from, &to, format, &mut |_| true).unwrap();
                if format != Format::Wavpack {
                    let level = strength(&to, 440.);
                    assert!((level - 0.6).abs() < 0.03, "{format:?} {rate} {bits} {channels}: {level}");
                }
            }
        }
        assert!(by_mpv(&dir.join("missing"), &dir.join("x.mp3"), Format::Mp3, &mut |_| true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn lossy_formats_sound_the_same() {
        let dir = folder("lossy");
        for (rate, channels) in [(44100, 2), (96000, 2), (48000, 1), (32000, 2), (48000, 6)] {
            let from = dir.join(format!("{rate}-{channels}.wav"));
            tone(&from, rate, 16, channels);
            for format in [Format::Mp3, Format::Aac] {
                let to = dir.join(format!("{rate}-{channels}-{}.{}", format.id(), format.ext()));
                run(&from, &to, format, &mut |_| true).unwrap();
                // ffmpeg keeps all six channels, which the decoder of this program does not read.
                if cfg!(target_os = "linux") && channels == 6 {
                    assert!(fs::metadata(&to).unwrap().len() > 10_000);
                    continue;
                }
                let level = strength(&to, 440.);
                assert!(channels == 6 || (level - 0.6).abs() < 0.03, "{format:?} {rate} {channels}: {level}");
            }
            // Rates that the lossless encoders do not know either.
            if rate == 32000 {
                let to = dir.join("low.flac");
                run(&from, &to, Format::Flac, &mut |_| true).unwrap();
                assert!((strength(&to, 440.) - 0.6).abs() < 0.01);
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn tags_go_along_and_a_stop_leaves_nothing() {
        let dir = folder("tags");
        let from = dir.join("a.wav");
        tone(&from, 44100, 16, 2);
        let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::Id3v2);
        tag.set_title("晴天".into());
        tag.set_artist("甲;乙".into());
        tag.insert_text(ItemKey::Lyrics, "[00:01.00]词".into());
        tag.save_to_path(&from, WriteOptions::default()).unwrap();
        for format in [Format::Flac, Format::Alac, Format::Mp3, Format::Aac, Format::Wav] {
            let to = dir.join(format!("b-{}.{}", format.id(), format.ext()));
            run(&from, &to, format, &mut |_| true).unwrap();
            let file = lofty::read_from_path(&to).unwrap();
            let tag = file.primary_tag().unwrap();
            assert_eq!((tag.title().as_deref(), tag.artist().as_deref(), tag.get_string(&ItemKey::Lyrics)), (Some("晴天"), Some("甲;乙"), Some("[00:01.00]词")), "{format:?}");
            assert!(whole(&to, 16).len() >= 88200, "still plays: {format:?}");
        }
        let to = dir.join("c.flac");
        for format in [Format::Flac, Format::Alac, Format::Mp3, Format::Aac].into_iter().cycle().take(24) {
            assert!(run(&from, &to, format, &mut |p| p < 30).unwrap_err().to_string().contains("取消"));
        }
        assert!(run(&dir.join("missing"), &to, Format::Flac, &mut |_| true).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().contains("lxpart")).count(), 0);
        assert!(!to.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
