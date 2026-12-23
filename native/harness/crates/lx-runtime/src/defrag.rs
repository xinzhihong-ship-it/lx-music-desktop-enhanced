//! Rewrites a fragmented MP4 with one sound track as a plain one. Streaming sites deliver fragments,
//! where neither the length nor seeking works in the decoder, and tag editors refuse the file.
use crate::Result;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

const HEADER_LIMIT: u64 = 16 * 1024 * 1024;
const PER_CHUNK: usize = 64;

struct Sample {
    offset: u64,
    size: u32,
    duration: u32,
}
struct Track {
    moov: Vec<u8>,
    samples: Vec<Sample>,
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}
fn be64(d: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(d.get(at..at + 8)?.try_into().ok()?))
}
/// Boxes directly inside `d`: name, whole box, content.
fn boxes(mut d: &[u8]) -> Vec<(&[u8], &[u8], &[u8])> {
    let mut all = Vec::new();
    while let Some(size) = be32(d, 0).map(|n| n as usize).filter(|n| *n >= 8 && *n <= d.len()) {
        all.push((&d[4..8], &d[..size], &d[8..size]));
        d = &d[size..];
    }
    all
}
fn find<'a>(d: &'a [u8], path: &[&[u8; 4]]) -> Option<(&'a [u8], &'a [u8])> {
    let (first, rest) = path.split_first()?;
    let (_, whole, content) = boxes(d).into_iter().find(|b| b.0 == first.as_slice())?;
    if rest.is_empty() { Some((whole, content)) } else { find(content, rest) }
}
fn atom(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let size = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend((size as u32).to_be_bytes());
    out.extend(name);
    parts.iter().for_each(|p| out.extend(*p));
    out
}
fn table(name: &[u8; 4], numbers: impl IntoIterator<Item = u32>) -> Vec<u8> {
    let body: Vec<u8> = [0].into_iter().chain(numbers).flat_map(u32::to_be_bytes).collect();
    atom(name, &[&body])
}

/// Samples of one fragment. `start` is the position of its header in the file.
fn fragment(moof: &[u8], start: u64, defaults: (u32, u32), out: &mut Vec<Sample>) -> Option<()> {
    for (_, _, traf) in boxes(moof).into_iter().filter(|b| b.0 == b"traf") {
        let head = find(traf, &[b"tfhd"])?.1;
        let flags = be32(head, 0)? & 0xff_ffff;
        let mut at = 8;
        let mut base = start;
        let (mut duration, mut size) = defaults;
        if flags & 1 != 0 {
            base = be64(head, at)?;
            at += 8;
        }
        if flags & 2 != 0 {
            at += 4;
        }
        if flags & 8 != 0 {
            duration = be32(head, at)?;
            at += 4;
        }
        if flags & 16 != 0 {
            size = be32(head, at)?;
        }
        let mut next = base;
        for (_, _, run) in boxes(traf).into_iter().filter(|b| b.0 == b"trun") {
            let flags = be32(run, 0)? & 0xff_ffff;
            let count = be32(run, 4)?;
            let mut at = 8;
            if flags & 1 != 0 {
                next = base.checked_add_signed(i64::from(be32(run, at)? as i32))?;
                at += 4;
            }
            if flags & 4 != 0 {
                at += 4;
            }
            for _ in 0..count {
                let mut sample = Sample { offset: next, size, duration };
                if flags & 0x100 != 0 {
                    sample.duration = be32(run, at)?;
                    at += 4;
                }
                if flags & 0x200 != 0 {
                    sample.size = be32(run, at)?;
                    at += 4;
                }
                at += 4 * ((flags & 0x400 != 0) as usize + (flags & 0x800 != 0) as usize);
                // Without a size the count is not limited by the length of the box.
                if sample.size == 0 {
                    return None;
                }
                next += u64::from(sample.size);
                out.push(sample);
            }
        }
    }
    Some(())
}

/// Nothing when the file is not a fragmented MP4 with a single track.
fn read(file: &mut (impl Read + Seek)) -> Result<Option<Track>> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut track = Track { moov: Vec::new(), samples: Vec::new() };
    let mut defaults = (0, 0);
    let mut at = 0;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        file.read_exact(&mut head[..8])?;
        let mut size = u64::from(be32(&head, 0).unwrap());
        let mut skip = 8;
        if size == 1 {
            file.read_exact(&mut head[8..])?;
            size = be64(&head, 8).unwrap();
            skip = 16;
        } else if size == 0 {
            size = end - at;
        }
        if at == 0 && &head[4..8] != b"ftyp" {
            return Ok(None);
        }
        if size < skip || size > end - at {
            return Err("音频文件不完整".into());
        }
        let name = [head[4], head[5], head[6], head[7]];
        if matches!(&name, b"moov" | b"moof") {
            if size > HEADER_LIMIT {
                return Ok(None);
            }
            let mut body = vec![0; (size - skip) as usize];
            file.read_exact(&mut body)?;
            if &name == b"moov" {
                if boxes(&body).iter().filter(|b| b.0 == b"trak").count() != 1 {
                    return Ok(None);
                }
                let Some((_, extends)) = find(&body, &[b"mvex", b"trex"]) else { return Ok(None) };
                defaults = (be32(extends, 12).unwrap_or(0), be32(extends, 16).unwrap_or(0));
                track.moov = body;
            } else if fragment(&body, at, defaults, &mut track.samples).is_none() {
                return Err("音频文件的分段信息无法读取".into());
            }
        }
        at += size;
    }
    let inside = |s: &Sample| s.offset + u64::from(s.size) <= end;
    if track.moov.is_empty() || track.samples.is_empty() {
        return Ok(None);
    }
    if !track.samples.iter().all(inside) {
        return Err("音频文件不完整".into());
    }
    Ok(Some(track))
}

/// A header box with its duration field filled in. Both versions keep it right before fixed positions.
fn timed(whole: &[u8], short: usize, long: usize, duration: u64) -> Vec<u8> {
    let mut out = whole.to_vec();
    let place = if out[8] == 1 { out.get_mut(8 + long..16 + long) } else { out.get_mut(8 + short..12 + short) };
    if let Some(place) = place {
        let bytes = duration.to_be_bytes();
        let from = 8 - place.len();
        place.copy_from_slice(&bytes[from..]);
    }
    out
}

fn header(track: &Track) -> Option<Vec<u8>> {
    let moov = &track.moov[..];
    let trak = find(moov, &[b"trak"])?.1;
    let mdia = find(trak, &[b"mdia"])?.1;
    let minf = find(mdia, &[b"minf"])?.1;
    let part = |d, name| find(d, &[name]).map(|b| b.0);
    let (mvhd, mdhd) = (part(moov, b"mvhd")?, part(mdia, b"mdhd")?);
    let scale = |d: &[u8]| be32(d, if d[8] == 1 { 8 + 20 } else { 8 + 12 });
    let length: u64 = track.samples.iter().map(|s| u64::from(s.duration)).sum();
    let movie = (u128::from(length) * u128::from(scale(mvhd)?) / u128::from(scale(mdhd)?.max(1))) as u64;

    let mut times: Vec<(u32, u32)> = Vec::new();
    for s in &track.samples {
        match times.last_mut() {
            Some(last) if last.1 == s.duration => last.0 += 1,
            _ => times.push((1, s.duration)),
        }
    }
    let count = track.samples.len();
    let (full, rest) = (count / PER_CHUNK, count % PER_CHUNK);
    let mut chunks = Vec::new();
    if full > 0 {
        chunks.extend([1, PER_CHUNK as u32, 1]);
    }
    if rest > 0 {
        chunks.extend([full as u32 + 1, rest as u32, 1]);
    }
    let ftyp = atom(b"ftyp", &[b"M4A \0\0\x02\0M4A mp42isom"]);
    let build = |first: u32| {
        let mut offsets = Vec::new();
        let mut at = first;
        for group in track.samples.chunks(PER_CHUNK) {
            offsets.push(at);
            at += group.iter().map(|s| s.size).sum::<u32>();
        }
        let stbl = atom(b"stbl", &[
            find(minf, &[b"stbl", b"stsd"])?.0,
            &table(b"stts", [times.len() as u32].into_iter().chain(times.iter().flat_map(|t| [t.0, t.1]))),
            &table(b"stsc", [chunks.len() as u32 / 3].into_iter().chain(chunks.iter().copied())),
            &table(b"stsz", [0, count as u32].into_iter().chain(track.samples.iter().map(|s| s.size))),
            &table(b"stco", [offsets.len() as u32].into_iter().chain(offsets.iter().copied())),
        ]);
        let minf = atom(b"minf", &[part(minf, b"smhd")?, part(minf, b"dinf")?, &stbl]);
        let mdia = atom(b"mdia", &[&timed(mdhd, 16, 24, length), part(mdia, b"hdlr")?, &minf]);
        let trak = atom(b"trak", &[&timed(part(trak, b"tkhd")?, 20, 28, movie), &mdia]);
        Some([ftyp.clone(), atom(b"moov", &[&timed(mvhd, 16, 24, movie), &trak])].concat())
    };
    let size = build(0)?.len() as u32 + 8;
    build(size)
}

/// Rewrite `path` in place when it is fragmented. Tells whether it was.
pub(crate) fn plain(path: &Path) -> Result<bool> {
    let mut source = BufReader::new(File::open(path)?);
    let Some(track) = read(&mut source)? else { return Ok(false) };
    let total: u64 = track.samples.iter().map(|s| u64::from(s.size)).sum();
    if total > u64::from(u32::MAX / 2) {
        return Ok(false);
    }
    let Some(header) = header(&track) else { return Ok(false) };
    let temp = path.with_extension("plain");
    let write = || -> Result<()> {
        let mut out = BufWriter::new(File::create(&temp)?);
        out.write_all(&header)?;
        out.write_all(&(total as u32 + 8).to_be_bytes())?;
        out.write_all(b"mdat")?;
        let mut at = u64::MAX;
        let mut buf = Vec::new();
        for s in &track.samples {
            if s.offset != at {
                source.seek(SeekFrom::Start(s.offset))?;
            }
            buf.resize(s.size as usize, 0);
            source.read_exact(&mut buf)?;
            out.write_all(&buf)?;
            at = s.offset + u64::from(s.size);
        }
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Ok(())
    };
    let done = { let mut write = write; write() };
    if let Err(e) = done.and_then(|()| Ok(std::fs::rename(&temp, path)?)) {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;
    use std::time::Duration;

    #[test]
    fn fragments_become_a_seekable_file() {
        // Four seconds of 440 Hz as AAC in half-second fragments.
        let dir = std::env::temp_dir().join(format!("lx-defrag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.part");
        std::fs::write(&path, include_bytes!("../assets/fragmented.m4a")).unwrap();
        assert!(plain(&path).unwrap());
        assert!(!plain(&path).unwrap());
        let open = || rodio::Decoder::try_from(File::open(&path).unwrap()).unwrap();
        let seconds = |d: rodio::Decoder<BufReader<File>>| {
            let rate = d.sample_rate() as f32 * d.channels() as f32;
            d.count() as f32 / rate
        };
        let length = open().total_duration().unwrap().as_secs_f32();
        assert!((3.9..4.2).contains(&length), "{length}");
        assert!((3.9..4.2).contains(&seconds(open())));
        let mut late = open();
        late.try_seek(Duration::from_secs(3)).unwrap();
        let left = seconds(late);
        assert!((0.9..1.2).contains(&left), "{left}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn broken_files_are_refused() {
        let good = include_bytes!("../assets/fragmented.m4a");
        let path = std::env::temp_dir().join(format!("lx-defrag-{}.part", std::process::id()));
        for cut in [0, 7, 40, 700, good.len() / 2, good.len() - 5] {
            std::fs::write(&path, &good[..cut]).unwrap();
            let _ = plain(&path);
            std::fs::write(&path, good.iter().enumerate().map(|(i, b)| if i % 97 == cut % 97 { !b } else { *b }).collect::<Vec<_>>()).unwrap();
            let _ = plain(&path);
        }
        std::fs::write(&path, &good[..good.len() - 5]).unwrap();
        assert!(plain(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
