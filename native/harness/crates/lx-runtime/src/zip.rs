//! Zip archives: enough to read those other programs make and to write small ones.
use crate::Result;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path};

const BAD: &str = "压缩包已损坏";

/// Gives every entry with its name, whether it is a folder, its content and its length. Names never lead out
/// of the archive. Fails when all together are longer than `most`.
pub(crate) fn each(mut from: impl Read + Seek, most: u64, take: &mut dyn FnMut(&str, bool, &mut dyn Read, u64) -> Result<()>) -> Result<()> {
    let two = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]) as usize;
    let four = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as u64;
    let length = from.seek(SeekFrom::End(0))?;
    // The end record, behind which there may be a comment.
    let mut tail = vec![0; length.min(22 + 65535) as usize];
    from.seek(SeekFrom::End(-(tail.len() as i64)))?;
    from.read_exact(&mut tail)?;
    let end = (0..tail.len().saturating_sub(21)).rev().find(|&at| tail[at..].starts_with(b"PK\x05\x06")).ok_or(BAD)?;
    let (count, size, start) = (two(&tail, end + 10), four(&tail, end + 12), four(&tail, end + 16));
    if start + size > length {
        return Err(BAD.into());
    }
    let mut list = vec![0; size as usize];
    from.seek(SeekFrom::Start(start))?;
    from.read_exact(&mut list)?;
    let (mut at, mut all) = (0, 0u64);
    for _ in 0..count {
        let entry = list.get(at..at + 46).filter(|e| e.starts_with(b"PK\x01\x02")).ok_or(BAD)?;
        let (way, packed, full, place) = (two(entry, 10), four(entry, 20), four(entry, 24), four(entry, 42));
        let (name, extra, note) = (two(entry, 28), two(entry, 30), two(entry, 32));
        // The system packs Chinese names in the way of the own country, which only it can read.
        let name = std::str::from_utf8(list.get(at + 46..at + 46 + name).ok_or(BAD)?).map_err(|_| "压缩包里有中文文件名，编码不是 UTF-8。请改成英文文件名再打包")?;
        at += 46 + name.len() + extra + note;
        if name.contains(['\\', ':', '\0']) || !Path::new(name).components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(BAD.into());
        }
        if name.ends_with('/') {
            take(name, true, &mut std::io::empty(), 0)?;
            continue;
        }
        all += full;
        if all > most {
            return Err("内容过大".into());
        }
        let mut head = [0; 30];
        from.seek(SeekFrom::Start(place))?;
        from.read_exact(&mut head)?;
        if !head.starts_with(b"PK\x03\x04") {
            return Err(BAD.into());
        }
        from.seek(SeekFrom::Current((two(&head, 26) + two(&head, 28)) as i64))?;
        let packed = (&mut from).take(packed);
        let content: Box<dyn Read + '_> = match way {
            0 => Box::new(packed),
            8 => Box::new(flate2::read::DeflateDecoder::new(packed)),
            _ => return Err("不支持这种压缩方式".into()),
        };
        // One byte more than announced shows that there is more.
        let mut content = Counted { from: content.take(full + 1), read: 0 };
        take(name, false, &mut content, full)?;
        if content.read != full {
            return Err(BAD.into());
        }
    }
    Ok(())
}
struct Counted<R> {
    from: R,
    read: u64,
}
impl<R: Read> Read for Counted<R> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(to)?;
        self.read += n as u64;
        Ok(n)
    }
}

/// The names are those inside the archive. The same files always give the same archive.
pub(crate) fn write(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let (mut all, mut list) = (vec![], vec![]);
    for (name, data) in files {
        let mut packed = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
        packed.write_all(data)?;
        let packed = packed.finish()?;
        let (way, body): (u16, &[u8]) = if packed.len() < data.len() { (8, &packed) } else { (0, data) };
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let place = u32::try_from(all.len())?;
        let mut common = vec![];
        // The version that reads it, and that names are UTF-8.
        common.extend(20u16.to_le_bytes());
        common.extend(0x0800u16.to_le_bytes());
        common.extend(way.to_le_bytes());
        // The first day such an archive can name.
        common.extend([0, 0, 0x21, 0]);
        common.extend(crc.sum().to_le_bytes());
        common.extend(u32::try_from(body.len())?.to_le_bytes());
        common.extend(u32::try_from(data.len())?.to_le_bytes());
        common.extend(u16::try_from(name.len())?.to_le_bytes());
        common.extend(0u16.to_le_bytes());
        all.extend(b"PK\x03\x04");
        all.extend(&common);
        all.extend(name.as_bytes());
        all.extend(body);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&common);
        list.extend([0; 10]);
        list.extend(place.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let start = u32::try_from(all.len())?;
    all.extend(&list);
    all.extend(b"PK\x05\x06\0\0\0\0");
    all.extend([u16::try_from(files.len())?.to_le_bytes(); 2].concat());
    all.extend(u32::try_from(list.len())?.to_le_bytes());
    all.extend(start.to_le_bytes());
    all.extend([0, 0]);
    Ok(all)
}
