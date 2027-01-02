//! What a song file really is, read from its first bytes, and whether that is what was asked for.
//! Rules and tables of the original (`actualQuality.ts`, `platformQualitys.ts`).
use std::io::{Read, Seek, SeekFrom};

/// Enough for the headers of every format here.
pub const HEAD: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spec {
    /// flac, wav, aiff, mp3, aac, ogg, opus, m4a or matroska
    pub format: &'static str,
    /// Hz, 0 when unknown.
    pub rate: u32,
    pub bits: Option<u16>,
    /// Bits per second, where the file says it.
    pub bitrate: Option<u32>,
    pub length: Option<u64>,
}

fn be(b: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(b.get(at..at + n)?.iter().fold(0, |v, x| v << 8 | *x as u64))
}
fn le(b: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(b.get(at..at + n)?.iter().rev().fold(0, |v, x| v << 8 | *x as u64))
}
fn find(b: &[u8], what: &[u8]) -> Option<usize> {
    b.windows(what.len()).position(|w| w == what)
}
/// Where the sound begins after an ID3 tag, which may be longer than what is here.
pub fn behind_tag(b: &[u8]) -> usize {
    if !b.starts_with(b"ID3") || b.len() < 10 {
        return 0;
    }
    let size = b[6..10].iter().fold(0usize, |v, x| v << 7 | (*x & 127) as usize);
    size + if b[5] & 16 != 0 { 20 } else { 10 }
}

fn flac(b: &[u8]) -> Option<Spec> {
    if !b.starts_with(b"fLaC") {
        return None;
    }
    let mut spec = Spec { format: "flac", ..Default::default() };
    let mut at = 4;
    while let (Some(kind), Some(size)) = (b.get(at), be(b, at + 1, 3)) {
        if kind & 127 == 0 && size >= 18 {
            let v = be(b, at + 14, 8)?;
            spec.rate = (v >> 44) as u32;
            spec.bits = Some((v >> 36 & 31) as u16 + 1);
            break;
        }
        if kind & 128 != 0 {
            break;
        }
        at += 4 + size as usize;
    }
    Some(spec)
}
fn riff(b: &[u8]) -> bool {
    matches!(b.get(..4), Some(b"RIFF" | b"RF64" | b"BW64"))
}
fn is_wave(b: &[u8]) -> bool {
    riff(b) && b.get(8..12) == Some(b"WAVE")
}
fn wave(b: &[u8]) -> Option<Spec> {
    if !is_wave(b) {
        return None;
    }
    let mut spec = Spec { format: "wav", ..Default::default() };
    let mut chunk = &b[12..];
    while let Some(size) = le(chunk, 4, 4) {
        if chunk.starts_with(b"fmt ") {
            // A bounded quality probe may end halfway through fmt.
            spec.rate = le(chunk, 12, 4).unwrap_or_default() as u32;
            spec.bits = le(chunk, 22, 2).map(|bits| bits as u16);
            break;
        }
        let next = 8 + size + (size & 1);
        if next > chunk.len() as u64 { break; }
        chunk = &chunk[next as usize..];
    }
    Some(spec)
}
fn aiff(b: &[u8]) -> Option<Spec> {
    if !b.starts_with(b"FORM") || !matches!(b.get(8..12)?, b"AIFF" | b"AIFC") {
        return None;
    }
    let mut spec = Spec { format: "aiff", ..Default::default() };
    let mut at = 12;
    while let Some(size) = be(b, at + 4, 4) {
        if &b[at..at + 4] == b"COMM" {
            spec.bits = Some(be(b, at + 14, 2)? as u16);
            let power = be(b, at + 16, 2)? as i32 - 16383 - 63;
            spec.rate = (be(b, at + 18, 8)? as f64 * 2f64.powi(power)).round() as u32;
            break;
        }
        at += 8 + (size + (size & 1)) as usize;
    }
    Some(spec)
}
const AAC_RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
/// A frame of ADTS or MPEG audio: its spec and its length in bytes.
fn frame(b: &[u8]) -> Option<(Spec, usize)> {
    if b.len() < 7 || b[0] != 255 || b[1] & 224 != 224 {
        return None;
    }
    if b[1] & 0xf6 == 0xf0 {
        let rate = *AAC_RATES.get((b[2] >> 2 & 15) as usize)?;
        let size = (b[3] as usize & 3) << 11 | (b[4] as usize) << 3 | b[5] as usize >> 5;
        let bitrate = (size as u64 * 8 * rate as u64 / 1024) as u32;
        return (size >= 7).then_some((Spec { format: "aac", rate, bitrate: Some(bitrate), ..Default::default() }, size));
    }
    let (version, layer) = (b[1] >> 3 & 3, b[1] >> 1 & 3);
    let rate = [44100, 48000, 32000].get((b[2] >> 2 & 3) as usize)? >> match version { 3 => 0, 2 => 1, 0 => 2, _ => return None };
    // Only layer III matters here.
    if layer != 1 {
        return None;
    }
    let table: [u32; 16] = if version == 3 {
        [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0]
    } else {
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0]
    };
    let kbps = table[(b[2] >> 4) as usize];
    let size = (if version == 3 { 144 } else { 72 }) * kbps * 1000 / rate + (b[2] >> 1 & 1) as u32;
    (kbps > 0).then_some((Spec { format: "mp3", rate, bitrate: Some(kbps * 1000), ..Default::default() }, size as usize))
}
fn frames(b: &[u8]) -> Option<Spec> {
    let start = behind_tag(b);
    let b = b.get(start..)?;
    (0..b.len().saturating_sub(7).min(HEAD)).find_map(|at| {
        let (mut spec, size) = frame(&b[at..])?;
        // Two frames in a row are no coincidence.
        frame(b.get(at + size..)?).filter(|(next, _)| next.format == spec.format && next.rate == spec.rate)?;
        // The header of a file with a changing bitrate holds the number of frames and bytes.
        let head = &b[at..at + size.min(200)];
        if let Some(x) = find(head, b"Xing").filter(|_| spec.format == "mp3") {
            let flags = be(head, x + 4, 4)?;
            if let (3, Some(count), Some(bytes)) = (flags & 3, be(head, x + 8, 4), be(head, x + 12, 4)) {
                let samples = if spec.rate >= 32000 { 1152 } else { 576 };
                spec.bitrate = (bytes * 8 * spec.rate as u64).checked_div(count * samples).map(|v| v as u32);
            }
        }
        Some(spec)
    })
}
fn boxed(b: &[u8]) -> Option<Spec> {
    if b.get(4..8)? != b"ftyp" {
        return None;
    }
    let rate = [&b"mp4a"[..], b"enca", b"alac", b"ac-3", b"ec-3", b"Opus", b"fLaC"].iter().find_map(|kind| {
        let at = find(b, kind)?;
        be(b, at + 28, 2).map(|v| v as u32).filter(|v| *v >= 8000)
    });
    Some(Spec { format: "m4a", rate: rate.unwrap_or(0), ..Default::default() })
}
fn ogg(b: &[u8]) -> Option<Spec> {
    if !b.starts_with(b"OggS") {
        return None;
    }
    if find(&b[..b.len().min(4096)], b"OpusHead").is_some() {
        return Some(Spec { format: "opus", rate: 48000, ..Default::default() });
    }
    let at = find(&b[..b.len().min(4096)], b"\x01vorbis");
    Some(Spec {
        format: "ogg",
        rate: at.and_then(|at| le(b, at + 12, 4)).unwrap_or(0) as u32,
        bitrate: at.and_then(|at| le(b, at + 20, 4)).map(|v| v as u32).filter(|v| (1..2_000_000).contains(v)),
        ..Default::default()
    })
}

/// Reads the start of a file. `None` when this is no sound file.
pub fn read(b: &[u8]) -> Option<Spec> {
    if b.starts_with(b"\x1a\x45\xdf\xa3") {
        return Some(Spec { format: "matroska", ..Default::default() });
    }
    // Some FLAC files carry an ID3 tag too.
    let tagged = b.get(behind_tag(b)..).and_then(flac);
    let mut spec = tagged.or_else(|| wave(b)).or_else(|| aiff(b)).or_else(|| ogg(b)).or_else(|| boxed(b)).or_else(|| frames(b))?;
    if !(8000..=384_000).contains(&spec.rate) {
        spec.rate = 0;
    }
    Some(spec)
}
/// Reads a file on this computer.
pub fn of_file(mut file: impl Read + Seek, length: u64) -> Option<Spec> {
    let (_, head) = file_head(&mut file)?;
    Some(Spec { length: Some(length), ..read(&head)? })
}

fn file_head(file: &mut (impl Read + Seek)) -> Option<(u64, Vec<u8>)> {
    let mut head = vec![0; 10];
    file.read_exact(&mut head).ok()?;
    // Pictures in the tag can be larger than the rest of the head.
    let start = file.seek(SeekFrom::Start(behind_tag(&head) as u64)).ok()?;
    head.clear();
    file.take(HEAD as u64 / 2).read_to_end(&mut head).ok()?;
    Some((start, head))
}

/// A decoder can treat early EOF as a normal end. Only compare a finished
/// file to a known data chunk length, never to an estimated playing time.
pub(crate) fn playback_spec(mut file: impl Read + Seek, length: u64, path: &std::path::Path) -> crate::Result<Option<Spec>> {
    // A RIFF header needs a fourcc, length and form type. A truncated
    // signature may be all that is left, before even the ID3 probe can run.
    if length < 12 {
        let mut magic = [0; 4];
        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
            || (file.read_exact(&mut magic).is_ok() && riff(&magic))
        {
            return Err("音频文件不完整".into());
        }
        return Ok(None);
    }
    let Some((start, head)) = file_head(&mut file) else { return Ok(None) };
    // Integrity is a property of the container, independent of how much
    // of its optional quality information fits in the initial read.
    if is_wave(&head) {
        check_wave_data(&mut file, &head, start, length)?;
    }
    Ok(read(&head).map(|info| Spec { length: Some(length), ..info }))
}

fn check_wave_data(file: &mut (impl Read + Seek), head: &[u8], start: u64, length: u64) -> crate::Result<()> {
    // Use the bytes already read for quality. Seek over large artwork or
    // metadata instead of reading its contents to find the next chunk.
    let mut read_at = |offset: u64, buf: &mut [u8]| -> std::io::Result<()> {
        if let Some(bytes) = usize::try_from(offset).ok().and_then(|at| head.get(at..)?.get(..buf.len())) {
            buf.copy_from_slice(bytes);
            Ok(())
        } else {
            file.seek(SeekFrom::Start(start + offset))?;
            file.read_exact(buf)
        }
    };
    let mut offset = 12u64;
    while start + offset + 8 <= length {
        let mut header = [0; 8];
        read_at(offset, &mut header)?;
        let size = u64::from(u32::from_le_bytes(header[4..].try_into().unwrap()));
        offset += 8;
        let available = length - start - offset;
        // RF64 and streaming writers can use all-ones for an unknown size.
        if size != u32::MAX as u64 && size > available {
            break;
        }
        if &header[..4] == b"data" {
            if available == 0 { break; }
            return Ok(());
        }
        // Segmented WAV can store samples inside LIST/wavl instead of
        // a top-level data chunk. Leave that format to the decoder.
        if &header[..4] == b"LIST" && size >= 4 && available >= 4 {
            let mut kind = [0; 4];
            read_at(offset, &mut kind)?;
            if &kind == b"wavl" { return Ok(()); }
        }
        if size == u32::MAX as u64 { return Ok(()); }
        offset += size + (size & 1);
    }
    // The file ended before the complete sample header or its payload.
    Err("音频文件不完整".into())
}

impl Spec {
    pub(crate) fn lossy(&self) -> bool {
        matches!(self.format, "mp3" | "aac" | "ogg" | "opus")
    }
    /// The container alone proves the codec.
    pub(crate) fn known(&self) -> bool {
        self.rate > 0 && (self.lossy() || matches!(self.format, "flac" | "wav" | "aiff"))
    }
    fn speed(&self, seconds: u64) -> Option<u32> {
        self.bitrate.or_else(|| (self.length? * 8).checked_div(seconds).map(|v| v as u32))
    }
    /// The level this file reaches by its own numbers.
    pub fn level(&self, seconds: u64) -> Option<&'static str> {
        if !self.known() {
            return None;
        }
        if self.lossy() {
            return match self.speed(seconds)? {
                ..=180_000 => Some("128k"),
                280_000.. => Some("320k"),
                _ => None,
            };
        }
        Some(match self.bits {
            Some(bits) if bits < 24 => "flac",
            None if self.rate < 88_200 => "flac",
            _ => "hires",
        })
    }
    /// The level to show for a song asked for as `wanted`, and whether it is less than that.
    pub fn against(&self, wanted: &str, seconds: u64) -> (Option<&'static str>, bool) {
        let same = LABELS.iter().find(|l| l.0 == wanted).map(|l| l.0);
        let own = self.level(seconds);
        let (Some(asked), true) = (same, self.known()) else { return (same.or(own), false) };
        let lossless = !matches!(asked, "128k" | "192k" | "320k");
        if self.lossy() {
            if lossless {
                return (own.or(Some("128k")), true);
            }
            let rank = |q: &str| LABELS.iter().position(|l| l.0 == q);
            return if own.is_some_and(|o| rank(o) > rank(asked)) { (own, true) } else { (same, false) };
        }
        if matches!(asked, "master" | "hires" | "flac24bit") && self.bits.is_some_and(|b| b < 24) {
            return (Some("flac"), true);
        }
        (same, false)
    }
    pub fn text(&self) -> String {
        let mut out = self.format.to_uppercase();
        if self.rate > 0 {
            out += &format!(" · {}kHz", self.rate as f64 / 1000.);
        }
        match (self.bits, self.bitrate) {
            (Some(bits), _) => out += &format!(" · {bits}bit"),
            (_, Some(rate)) => out += &format!(" · {}kbps", rate / 1000),
            _ => {}
        }
        if let Some(n) = self.length {
            out += &format!(" · {:.1}MB", n as f64 / 1048576.);
        }
        out
    }
}

/// Best first: key, full name, short name.
const LABELS: [(&str, &str, &str); 9] = [
    ("master", "臻品母带", "母带"), ("atmos_plus", "臻品音质 2.0", "臻品 2.0"), ("atmos", "臻品音质", "臻品"), ("hires", "Hi-Res 24bit", "Hi-Res"),
    ("flac24bit", "Hi-Res 24bit", "Hi-Res"), ("flac", "FLAC 无损", "无损"), ("320k", "320K 高品", "320K"), ("192k", "192K 较高", "192K"), ("128k", "128K 标准", "128K"),
];
pub fn known(q: &str) -> bool {
    LABELS.iter().any(|l| l.0 == q)
}
pub fn label(q: &str) -> &'static str {
    LABELS.iter().find(|l| l.0 == q).map_or("未知音质", |l| l.1)
}
pub fn short(q: &str) -> &'static str {
    LABELS.iter().find(|l| l.0 == q).map_or("", |l| l.2)
}

enum Need {
    /// Highest bitrate is not checked, as in the original.
    Rate(u32),
    Bits(u16),
    /// Dolby, DTS and 3D sound cannot be told from the file.
    Unprovable,
}
/// One level of a platform under its own name.
pub struct Level {
    pub name: &'static str,
    /// What scripts call it; `None` when they cannot ask for it.
    pub ours: Option<&'static str>,
    need: Need,
    pub note: &'static str,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Pass,
    Less,
    Unknown,
}
impl Level {
    pub fn judge(&self, spec: &Spec, seconds: u64) -> (Verdict, Option<&'static str>) {
        let less = (Verdict::Less, spec.level(seconds));
        match self.need {
            Need::Unprovable => (Verdict::Unknown, None),
            _ if !spec.known() => (Verdict::Unknown, None),
            Need::Bits(_) if spec.lossy() => less,
            Need::Bits(n) if spec.bits.is_some_and(|b| b < n) => less,
            Need::Rate(least) if spec.lossy() => match spec.speed(seconds) {
                None => (Verdict::Unknown, None),
                Some(rate) if rate < least => less,
                _ => (Verdict::Pass, self.ours),
            },
            _ => (Verdict::Pass, self.ours),
        }
    }
}
/// The levels of a platform, lowest first.
pub fn levels(platform: &str) -> Vec<Level> {
    use Need::*;
    let all: &[(&str, &str, Need)] = match platform {
        "kw" => &[("流畅音质", "", Rate(0)), ("高品音质", "128k", Rate(96_000)), ("超品音质", "320k", Rate(280_000)), ("无损音质", "flac", Bits(16)),
            ("Hi-Res 音质", "hires", Bits(24)), ("至臻音质", "atmos_plus", Bits(24)), ("至臻母带", "master", Bits(24)), ("杜比全景声", "atmos", Unprovable), ("DTS:X 音质", "atmos", Unprovable)],
        "kg" => &[("标准音质", "128k", Rate(96_000)), ("高品音质", "320k", Rate(280_000)), ("无损音质", "flac", Bits(16)), ("Hi-Res 音质", "hires", Bits(24)),
            ("蝰蛇超清", "master", Bits(24)), ("蝰蛇母带", "master", Bits(24)), ("蝰蛇全景声", "atmos", Unprovable), ("杜比全景声", "atmos", Unprovable)],
        "tx" => &[("流畅音质", "", Rate(0)), ("标准音质", "128k", Rate(96_000)), ("HQ 高品质", "320k", Rate(280_000)), ("SQ 无损音质", "flac", Bits(16)),
            ("Hi-Res", "hires", Bits(24)), ("臻品母带", "master", Bits(24)), ("臻品音质 2.0", "atmos_plus", Bits(24)), ("臻品全景声 5.1", "atmos", Unprovable),
            ("臻品全景声 7.1.4", "", Unprovable), ("杜比全景声", "atmos", Unprovable), ("DTS:X", "", Unprovable)],
        "wy" => &[("标准", "128k", Rate(96_000)), ("较高", "192k", Rate(160_000)), ("极高", "320k", Rate(280_000)), ("无损", "flac", Bits(16)), ("Hi-Res", "hires", Bits(24)),
            ("高清臻音", "hires", Bits(24)), ("超清母带", "master", Bits(24)), ("沉浸环绕声", "", Unprovable), ("杜比全景声", "atmos", Unprovable)],
        "mg" => &[("全曲试听", "", Rate(0)), ("标准音质", "128k", Rate(96_000)), ("高清音质", "320k", Rate(280_000)), ("无损音质", "flac", Bits(16)), ("至臻音质", "hires", Bits(24)),
            ("至臻母带", "master", Bits(24)), ("3D Audio", "atmos", Unprovable)],
        _ => &[],
    };
    all.iter()
        .map(|(name, ours, need)| Level {
            name,
            ours: (!ours.is_empty()).then_some(ours),
            need: match need { Rate(n) => Rate(*n), Bits(n) => Bits(*n), Unprovable => Unprovable },
            note: if *name == "蝰蛇母带" { "部分曲目没有该档位，会回落成 320K" } else { "" },
        })
        .collect()
}

/// Reads the start of a song on a server.
pub(crate) fn probe(url: &str) -> crate::Result<Spec> {
    let part = |from: u64| -> crate::Result<(Vec<u8>, Option<u64>)> {
        if crate::bili::media_headers(url).is_some() {
            let (mut remote, mut data) = (crate::video::Remote::open(url)?, Vec::new());
            remote.seek(SeekFrom::Start(from))?;
            let total = remote.length;
            remote.take(HEAD as u64).read_to_end(&mut data)?;
            return Ok((data, Some(total)));
        }
        let response = crate::net::get_part(url, from, HEAD as u64)?;
        let total = match response.status {
            206 => response.range().and_then(|r| r.rsplit('/').next()?.parse().ok()),
            200 => response.len(),
            status => return Err(format!("音频服务器返回 HTTP {status}").into()),
        };
        // A server that ignores the range starts at the beginning.
        let skip = if response.status == 200 { from.min(32 << 20) } else { 0 };
        let mut data = Vec::new();
        response.take(skip + HEAD as u64).read_to_end(&mut data)?;
        Ok((data.split_off((skip as usize).min(data.len())), total))
    };
    let (mut head, total) = part(0)?;
    let tag = behind_tag(&head);
    if tag + 8192 > head.len() && tag > 0 {
        head = part(tag as u64)?.0;
    }
    if head.is_empty() {
        return Err("未读取到音频数据".into());
    }
    let spec = read(&head).ok_or("返回的内容不是音频")?;
    Ok(Spec { length: total, ..spec })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mp3(kbps: u8, count: usize) -> Vec<u8> {
        let mut one = vec![0xff, 0xfb, kbps << 4, 0];
        one.resize(frame(&[0xff, 0xfb, kbps << 4, 0, 0, 0, 0]).unwrap().1, 0);
        one.repeat(count)
    }
    #[test]
    fn wave_short_headers_are_rejected_only_for_finished_files() {
        use std::io::Cursor;
        let wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x04\0\0\0\x00\x00\x00\x00";
        for len in 0..wav.len() {
            let cut = &wav[..len];
            let err = playback_spec(Cursor::new(cut), len as u64, "song.WAV".as_ref()).unwrap_err();
            assert_eq!(err.to_string(), "音频文件不完整", "cut at {len}");
        }
        assert!(of_file(Cursor::new(&wav[..4]), 48).is_none());
        assert!(of_file(Cursor::new(&wav[..36]), 48).is_some());
        let mut segmented = [&wav[..36], b"LIST\x10\0\0\0wavldata\x04\0\0\0\x00\x00\x00\x00"].concat();
        let riff_size = (segmented.len() as u32 - 8).to_le_bytes();
        segmented[4..8].copy_from_slice(&riff_size);
        assert!(playback_spec(Cursor::new(&segmented), segmented.len() as u64, "song.wav".as_ref()).is_ok());
        assert!(playback_spec(Cursor::new(b"RF64"), 4, "cache".as_ref()).is_err());
        assert!(playback_spec(Cursor::new(b"abcd"), 4, "plugin.custom".as_ref()).unwrap().is_none());
    }

    #[test]
    fn wave_chunks_across_the_quality_probe_are_checked_independently() {
        use std::io::Cursor;
        let check = |file: &[u8]| playback_spec(Cursor::new(file), file.len() as u64, "song.bin".as_ref());
        // Sweep both the format and data headers across the read boundary.
        for fmt in (HEAD / 2 - 36..=HEAD / 2 + 4).step_by(2) {
            let mut wav = b"RIFF\0\0\0\0WAVEJUNK".to_vec();
            wav.extend(((fmt - 20) as u32).to_le_bytes());
            wav.resize(fmt, 0);
            wav.extend(b"fmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x04\0\0\0");
            wav[4..8].copy_from_slice(&((fmt + 32 + 4 - 8) as u32).to_le_bytes());
            wav.extend([0, 0]);
            assert_eq!(check(&wav).unwrap_err().to_string(), "音频文件不完整", "fmt at {fmt}");
            wav.extend([0, 0]);
            assert_eq!(check(&wav).unwrap().unwrap().format, "wav", "fmt at {fmt}");
        }
    }

    #[test]
    fn wave_payload_is_measured_from_its_chunk_not_the_duration_or_riff_size() {
        use std::io::Cursor;
        let check = |file: &[u8]| playback_spec(Cursor::new(file), file.len() as u64, "song.wav".as_ref());
        for padding in [3usize, HEAD + 1] {
            let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
            wav.extend(8000u32.to_le_bytes());
            wav.extend(16000u32.to_le_bytes());
            wav.extend(b"\x02\0\x10\0JUNK");
            wav.extend((padding as u32).to_le_bytes());
            wav.extend(vec![0; padding + 1]); // odd-sized chunks include a pad
            wav.extend(b"data\x04\0\0\0");
            let data = wav.len();
            for n in [0, 2, 4] {
                wav.resize(data + n, 0);
                if n == 4 {
                    assert_eq!(check(&wav).unwrap().unwrap().format, "wav");
                } else {
                    assert_eq!(check(&wav).unwrap_err().to_string(), "音频文件不完整");
                    assert!(of_file(Cursor::new(&wav), (data + 4) as u64).is_some());
                }
            }
            wav[data - 4..data].copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(check(&wav).is_ok()); // unknown streaming length
        }
    }

    #[test]
    fn reads_headers() {
        // STREAMINFO: 96 kHz, two channels, 24 bit.
        let mut b = b"fLaC\x80\0\0\x22".to_vec();
        b.extend([0; 10]);
        b.extend((96_000u64 << 44 | 1 << 41 | 23 << 36 | 5).to_be_bytes());
        b.extend([0; 16]);
        let spec = read(&b).unwrap();
        assert_eq!((spec.format, spec.rate, spec.bits), ("flac", 96_000, Some(24)));
        assert_eq!(spec.level(200), Some("hires"));
        assert_eq!(spec.against("master", 200), (Some("master"), false));
        let plain = Spec { bits: Some(16), rate: 44_100, length: Some(30 << 20), ..spec };
        assert_eq!(plain.against("master", 200), (Some("flac"), true));
        assert_eq!(plain.against("320k", 200), (Some("320k"), false));
        assert_eq!(plain.text(), "FLAC · 44.1kHz · 16bit · 30.0MB");

        // A tag with a picture larger than the head, then 320 kbps.
        let mut tagged = b"ID3\x03\0\0\0\x20\0\0".to_vec();
        tagged.resize(10 + (0x20 << 14), 0xff);
        tagged.extend(mp3(14, 400));
        let n = tagged.len() as u64;
        let spec = of_file(std::io::Cursor::new(&tagged), n).unwrap();
        assert_eq!((spec.format, spec.rate, spec.bitrate), ("mp3", 44_100, Some(320_000)));
        assert_eq!(spec.against("flac", 10), (Some("320k"), true));
        let low = read(&mp3(9, 4)).unwrap();
        assert_eq!(low.against("320k", 10), (Some("128k"), true));
        // 192 kbps is between two levels: nothing is claimed.
        assert_eq!(read(&mp3(11, 4)).unwrap().against("320k", 10), (Some("320k"), false));

        let mut wav = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0\x01\0\x02\0".to_vec();
        wav.extend(48_000u32.to_le_bytes());
        wav.extend([0, 0, 0, 0, 6, 0, 24, 0]);
        let spec = read(&wav).unwrap();
        assert_eq!((spec.rate, spec.bits), (48_000, Some(24)));
        assert_eq!(read(b"<html><body>not found, sorry</body></html>"), None);
        assert_eq!(read(b""), None);
        assert_eq!(read(b"RIFF"), None);
        assert_eq!(read(b"fLaC").unwrap().level(1), None);
    }
    #[test]
    fn judges_by_platform() {
        let of = |p: &str, name: &str| levels(p).into_iter().find(|l| l.name == name).unwrap();
        let spec = |format, bits, bitrate| Spec { format, rate: 48_000, bits, bitrate, length: Some(10 << 20) };
        let full = spec("flac", Some(24), None);
        assert_eq!(of("tx", "SQ 无损音质").judge(&full, 200), (Verdict::Pass, Some("flac")));
        assert_eq!(of("tx", "臻品母带").judge(&spec("flac", Some(16), None), 200), (Verdict::Less, Some("flac")));
        assert_eq!(of("tx", "臻品全景声 5.1").judge(&full, 200), (Verdict::Unknown, None));
        assert_eq!(of("kg", "蝰蛇母带").judge(&spec("mp3", None, Some(320_000)), 200), (Verdict::Less, Some("320k")));
        assert_eq!(of("wy", "较高").judge(&spec("mp3", None, Some(192_000)), 200), (Verdict::Pass, Some("192k")));
        assert_eq!(of("mg", "标准音质").judge(&spec("m4a", None, None), 200), (Verdict::Unknown, None));
        assert!(levels("bili").is_empty());
    }
}
