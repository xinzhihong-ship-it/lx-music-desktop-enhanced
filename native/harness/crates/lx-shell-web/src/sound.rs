//! Songs for the browser, with the part it asks for. A song that is still on its way is sent as it
//! arrives.
use lx_contract::{OpenSound, SoundFile};
use std::io::{Read, Result, SeekFrom, Write};
use std::net::TcpStream;
use std::time::Duration;

/// First byte and how many, from a `Range` header. `Err` if there is no such part.
fn part(range: &str, length: u64) -> std::result::Result<Option<(u64, u64)>, ()> {
    let Some((from, to)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-')) else { return Ok(None) };
    let number = |text: &str| text.trim().parse::<u64>().ok();
    // Several parts at once are allowed to be answered with everything.
    let (first, last) = match (number(from), number(to)) {
        (Some(from), Some(to)) if to >= from => (from, to.min(length.saturating_sub(1))),
        (Some(from), None) if to.trim().is_empty() => (from, length.saturating_sub(1)),
        (None, Some(count)) if from.trim().is_empty() && count > 0 => (length.saturating_sub(count), length.saturating_sub(1)),
        _ => return Ok(None),
    };
    if first < length { Ok(Some((first, last - first + 1))) } else { Err(()) }
}

/// A file of this computer.
pub(crate) fn file(path: std::path::PathBuf, mime: &'static str) -> OpenSound {
    Box::new(move || {
        let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
        let length = file.metadata().map_err(|e| e.to_string())?.len();
        Ok(SoundFile { bytes: Box::new(file), length, mime })
    })
}
pub(crate) fn send(stream: &mut TcpStream, open: Option<OpenSound>, range: &str, only_head: bool) -> Result<()> {
    let Some(open) = open else {
        return super::write_response(stream, "404 Not Found", "text/plain; charset=utf-8", "这首歌已经不在播放".as_bytes());
    };
    let SoundFile { mut bytes, length, mime } = match open() {
        Ok(song) => song,
        Err(e) => return super::write_response(stream, "500 Internal Server Error", "text/plain; charset=utf-8", e.as_bytes()),
    };
    let cache = if mime.starts_with("video/") { "no-store" } else { "private, max-age=3600" };
    let common = format!("Content-Type: {mime}\r\nAccept-Ranges: bytes\r\nCache-Control: {cache}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n");
    let (status, first, count, extra) = match part(range, length) {
        Err(()) => {
            return stream.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{length}\r\nContent-Length: 0\r\n{common}\r\n").as_bytes());
        }
        Ok(Some((first, count))) => ("206 Partial Content", first, count, format!("Content-Range: bytes {first}-{}/{length}\r\n", first + count - 1)),
        Ok(None) => ("200 OK", 0, length, String::new()),
    };
    // A page that is paused stops reading for long. It asks again for what it misses.
    stream.set_write_timeout(Some(Duration::from_secs(120)))?;
    stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {count}\r\n{extra}{common}\r\n").as_bytes())?;
    if only_head {
        return Ok(());
    }
    bytes.seek(SeekFrom::Start(first))?;
    std::io::copy(&mut bytes.take(count), stream).map(drop)
}

#[test]
fn parts_of_a_song() {
    for (range, want) in [
        ("", Ok(None)),
        ("bytes=0-", Ok(Some((0, 100)))),
        ("bytes=0-1", Ok(Some((0, 2)))),
        ("bytes=90-500", Ok(Some((90, 10)))),
        ("bytes=-30", Ok(Some((70, 30)))),
        ("bytes=-500", Ok(Some((0, 100)))),
        ("bytes=100-", Err(())),
        ("bytes=5-2", Ok(None)),
        ("bytes=0-1,5-9", Ok(None)),
        ("lines=1-2", Ok(None)),
    ] {
        assert_eq!(part(range, 100), want, "{range}");
    }
    assert_eq!(part("bytes=0-", 0), Err(()));
}
