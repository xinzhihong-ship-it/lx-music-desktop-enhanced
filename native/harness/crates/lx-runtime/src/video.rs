//! Songs with a picture. MPV draws into a window the desktop shell lends.
use crate::{bili, browser::Bytes, library::{Song, Source}, net, Result};
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicIsize, Ordering}, Mutex},
    time::Instant,
};

/// `player.video` qualities of the original, best first. Empty stands for "auto".
pub const QUALITIES: [&str; 9] = ["8K", "4K", "1080p60", "1080p+", "1080p", "720p60", "720p", "480p", "360p"];

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SHOWN: AtomicBool = AtomicBool::new(false);

/// The window for the picture, 0 when it goes away.
pub fn lend(window: isize) {
    WINDOW.store(window, Ordering::Release);
}
/// A picture nobody sees is not decoded. The sound goes on.
pub fn show(on: bool) {
    SHOWN.store(on, Ordering::Release);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Screen {
    Window(isize),
    /// Decode without showing, for tests on computers without a desktop.
    Nowhere,
}
pub(crate) fn screen() -> Option<Screen> {
    if std::env::var("LX_VIDEO_OUTPUT").is_ok_and(|v| v == "null") {
        return Some(Screen::Nowhere);
    }
    match WINDOW.load(Ordering::Acquire) {
        0 => None,
        window => Some(Screen::Window(window)),
    }
}
/// This process can show pictures.
pub fn ready() -> bool {
    screen().is_some()
}
pub(crate) fn wanted() -> bool {
    SHOWN.load(Ordering::Acquire) || screen() == Some(Screen::Nowhere)
}

/// Video files by their name.
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["mp4", "m4v", "mkv", "webm", "mov", "avi", "flv", "ts"].iter().any(|v| e.eq_ignore_ascii_case(v)))
}

enum Kind {
    Bili,
    File(PathBuf),
    Link(String),
}
fn kind(song: &Song) -> Option<Kind> {
    if song.is_local() {
        return song.local_path().ok().filter(|p| is_video(p)).map(Kind::File);
    }
    if let Source::Online(v) = &song.source {
        if v["source"] == "https" {
            let url = v["meta"]["url"].as_str().or(v["url"].as_str())?;
            let path = url.split(['?', '#']).next()?;
            return is_video(Path::new(path)).then(|| Kind::Link(url.into()));
        }
    }
    (song.info().ok()?["source"] == "bili").then_some(Kind::Bili)
}
pub fn available(song: &Song) -> bool {
    kind(song).is_some()
}
/// Direct MP4 links can supply both tracks without a temporary file. A WebDAV file
/// needs its own credentials and must stay on its authenticated path.
pub(crate) fn mp4_link(song: &Song) -> Option<String> {
    let Source::Online(v) = &song.source else { return None };
    if v["meta"]["webdav"] == true { return None }
    let Kind::Link(url) = kind(song)? else { return None };
    let path = url.split(['?', '#']).next()?;
    (url.starts_with("https://") && path.to_ascii_lowercase().ends_with(".mp4") && net::address(&url).is_ok()).then_some(url)
}

/// Where the picture and the sound come from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Stream {
    pub picture: String,
    pub sound: Option<String>,
    /// Every place where a page may get the picture.
    pub spare: Vec<String>,
    /// Empty when there is nothing to choose.
    pub quality: String,
    pub qualities: Vec<String>,
}
/// Asks the network for a video of a platform.
pub(crate) fn find(song: &Song, quality: &str) -> Result<Stream> {
    find_for(song, quality, false)
}
fn find_for(song: &Song, quality: &str, page: bool) -> Result<Stream> {
    match kind(song).ok_or("这首歌没有视频")? {
        Kind::File(path) => Ok(Stream { picture: plain(&path.canonicalize()?), ..Default::default() }),
        Kind::Link(url) => Ok(Stream { picture: url, ..Default::default() }),
        Kind::Bili => {
            let v = bili::video(song, quality, page)?;
            if page {
                return Ok(Stream { picture: v.video[0].clone(), spare: v.video, quality: v.quality, qualities: v.qualities, ..Default::default() });
            }
            // MPV is told one address of each, so it has to be one that answers.
            let (picture, sound) = std::thread::scope(|s| {
                let sound = s.spawn(|| (!v.audio.is_empty()).then(|| answering(&v.audio)).transpose().map_err(|e| e.to_string()));
                (answering(&v.video), sound.join())
            });
            Ok(Stream { picture: picture?, sound: sound.map_err(|_| "音频地址检查失败")??, quality: v.quality, qualities: v.qualities, ..Default::default() })
        }
    }
}

/// What a page shows: the picture alone, it goes along with the sound of the player.
pub struct Film {
    pub bytes: Box<dyn Bytes>,
    pub length: u64,
    pub mime: &'static str,
}
/// Addresses of a platform are good for hours. A page asks many times for parts of the same one.
struct Found {
    song: String,
    wanted: String,
    at: Instant,
    stream: Stream,
}
static FOUND: Mutex<Option<Found>> = Mutex::new(None);
fn found() -> std::sync::MutexGuard<'static, Option<Found>> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner())
}
/// The quality a page plays for this song and those it could have.
pub fn on_page(song: &str) -> Option<(String, Vec<String>)> {
    found().as_ref().filter(|f| f.song == song).map(|f| (f.stream.quality.clone(), f.stream.qualities.clone()))
}
/// Opens it. Asks the network, so nothing should be locked meanwhile.
pub fn film(song: &Song, wanted: &str) -> Result<Film> {
    if let Some(Kind::File(path)) = kind(song) {
        let file = std::fs::File::open(&path)?;
        return Ok(Film { length: file.metadata()?.len(), bytes: Box::new(file), mime: mime(&path) });
    }
    let key = song.key();
    let known = found().as_ref().filter(|f| f.song == key && f.wanted == wanted && f.at.elapsed().as_secs() < 3000
        && !matches!(kind(song), Some(Kind::Link(url)) if f.stream.picture != url)).map(|f| f.stream.clone());
    let fresh = known.is_none();
    let look = || -> Result<Stream> {
        let stream = find_for(song, wanted, true)?;
        *found() = Some(Found { song: key.clone(), wanted: wanted.into(), at: Instant::now(), stream: stream.clone() });
        Ok(stream)
    };
    let stream = match known {
        Some(stream) => stream,
        None => look()?,
    };
    let open = |s: &Stream| first(if s.spare.is_empty() { std::slice::from_ref(&s.picture) } else { &s.spare }, Remote::open);
    let remote = match open(&stream) {
        // The address may have run out.
        Err(_) if !fresh => open(&look()?)?,
        other => other?,
    };
    let path = stream.picture.split(['?', '#']).next().unwrap_or_default();
    Ok(Film { length: remote.length, bytes: Box::new(remote), mime: mime(Path::new(path)) })
}
/// Browsers look into the file themselves when the name does not say what they know.
fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "webm" | "mkv" => "video/webm",
        "avi" => "video/x-msvideo",
        "flv" => "video/x-flv",
        "ts" => "video/mp2t",
        _ => "video/mp4",
    }
}
/// The first place where it works; otherwise why the best one does not.
fn first<T>(urls: &[String], open: impl Fn(&str) -> Result<T>) -> Result<T> {
    let mut why = None;
    for url in urls {
        match open(url) {
            Ok(v) => return Ok(v),
            Err(e) => why = why.or(Some(e)),
        }
    }
    Err(why.unwrap_or_else(|| "没有可用的地址".into()))
}
/// The first that gives everything from a place on, as MPV asks.
fn answering(urls: &[String]) -> Result<String> {
    first(urls, |url| Remote::ask(url, 0, None).map(|_| url.to_owned()))
}
/// The servers of Bilibili answer only who says which part of a file it wants, and some of them only
/// who says where that part ends.
const PIECE: u64 = 8 << 20;
fn piece(url: &str) -> Option<u64> {
    bili::media_headers(url).map(|_| PIECE)
}
/// Words instead of a file, such as an excuse.
pub(crate) fn is_page(mime: &str) -> bool {
    mime.starts_with("text/") || mime.contains("json") || mime.contains("html")
}
/// A file on a server, read from any place on.
pub(crate) struct Remote {
    url: String,
    pub length: u64,
    at: u64,
    piece: Option<u64>,
    body: Option<net::Response>,
}
impl Remote {
    pub fn open(url: &str) -> Result<Self> {
        Self::open_in(url, piece(url))
    }
    fn open_in(url: &str, piece: Option<u64>) -> Result<Self> {
        let first = Self::ask(url, 0, piece)?;
        let whole = first.range().and_then(|r| r.rsplit_once('/')?.1.parse().ok());
        let length = whole.or_else(|| first.len()).ok_or("视频服务器没有说明文件大小")?;
        Ok(Self { url: url.into(), length, at: 0, piece, body: Some(first) })
    }
    fn ask(url: &str, from: u64, piece: Option<u64>) -> Result<net::Response> {
        let head = bili::media_headers(url).unwrap_or_default();
        let ours = !head.is_empty();
        let end = piece.map(|n| (from + n - 1).to_string()).unwrap_or_default();
        let reply = net::follow(url, &format!("Accept: */*\r\n{head}Range: bytes={from}-{end}\r\n"), true)
            .map_err(|e| match e.to_string().rsplit_once("HTTP ").and_then(|v| v.1.parse().ok()) {
                Some(status) if ours => bili::refusal(status).into(),
                _ => e,
            })?;
        if from > 0 && reply.status != 206 {
            return Err("这个视频服务器不支持跳转".into());
        }
        if ours && is_page(&reply.mime()) {
            return Err("哔哩哔哩没有给出这个文件，请稍后再试".into());
        }
        Ok(reply)
    }
}
impl Read for Remote {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        if self.at >= self.length || to.is_empty() {
            return Ok(0);
        }
        let piece = self.piece;
        let mut n = 0;
        // At the end of a piece the next one is asked for.
        for _ in 0..if piece.is_some() { 2 } else { 1 } {
            if self.body.is_none() {
                self.body = Some(Self::ask(&self.url, self.at, piece).map_err(|e| std::io::Error::other(e.to_string()))?);
            }
            n = self.body.as_mut().map_or(Ok(0), |b| b.read(to))?;
            if n > 0 {
                break;
            }
            self.body = None;
        }
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for Remote {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => n,
            SeekFrom::End(n) => self.length.saturating_add_signed(n),
            SeekFrom::Current(n) => self.at.saturating_add_signed(n),
        };
        if at != self.at {
            (self.at, self.body) = (at, None);
        }
        Ok(at)
    }
}

pub(crate) fn online_sound(url: &str) -> Result<crate::browser::Sound> {
    let remote = Remote::open(url)?;
    Ok(crate::browser::Sound { length: remote.length, bytes: Box::new(remote), mime: "video/mp4" })
}

// Keep a few blocks ahead of the native decoder. Seeking to a distant MP4 index
// or another part of the episode replaces the reader, never spooling to disk.
const BLOCK: usize = 128 * 1024;
type Blocks = std::sync::mpsc::Receiver<std::io::Result<Vec<u8>>>;
pub(crate) struct Online {
    url: String,
    pub length: u64,
    at: u64,
    next: u64,
    blocks: Mutex<Blocks>,
    recent: std::collections::VecDeque<(u64, Vec<u8>)>,
}
impl Online {
    pub fn open(url: &str) -> Result<Self> {
        let remote = Remote::open(url)?;
        Ok(Self {
            url: url.into(), length: remote.length, at: 0, next: 0,
            blocks: Mutex::new(Self::read_ahead(remote)), recent: Default::default(),
        })
    }
    fn read_ahead(mut remote: Remote) -> Blocks {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        std::thread::spawn(move || {
            while remote.at < remote.length {
                let mut bytes = vec![0; (remote.length - remote.at).min(BLOCK as u64) as usize];
                if let Err(err) = remote.read_exact(&mut bytes) {
                    let _ = tx.send(Err(err));
                    break;
                }
                if tx.send(Ok(bytes)).is_err() { break }
            }
        });
        rx
    }
}
impl Read for Online {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() || self.at >= self.length { return Ok(0) }
        loop {
            if let Some((start, bytes)) = self.recent.iter().find(|(start, bytes)| self.at >= *start && self.at - *start < bytes.len() as u64) {
                let n = (&bytes[(self.at - *start) as usize..]).read(buf)?;
                self.at += n as u64;
                return Ok(n);
            }
            if self.at < self.next || self.at - self.next >= 4 * BLOCK as u64 {
                self.next = self.at;
                self.blocks = Mutex::new(Self::read_ahead(Remote { url: self.url.clone(), at: self.at, length: self.length, piece: piece(&self.url), body: None }));
            }
            let bytes = self.blocks.get_mut().unwrap_or_else(|e| e.into_inner()).recv()
                .map_err(|_| std::io::Error::other("视频流已断开"))??;
            if self.recent.len() == 4 { self.recent.pop_front(); }
            let start = self.next;
            self.next += bytes.len() as u64;
            self.recent.push_back((start, bytes));
        }
    }
}
impl Seek for Online {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = match to {
            SeekFrom::Start(n) => n,
            SeekFrom::End(n) => self.length.saturating_add_signed(n),
            SeekFrom::Current(n) => self.at.saturating_add_signed(n),
        };
        Ok(self.at)
    }
}

/// A film as its sound alone. The native decoder stumbles over pictures between the sound, so the
/// entries of all other tracks in an MP4 are read as empty space.
pub(crate) struct SoundOnly<R> {
    from: R,
    at: u64,
    /// Where the names of those entries are.
    hidden: Vec<u64>,
}
impl<R: Read + Seek> SoundOnly<R> {
    pub fn new(mut from: R) -> std::io::Result<Self> {
        let hidden = silent_tracks(&mut from).unwrap_or_default();
        from.seek(SeekFrom::Start(0))?;
        Ok(Self { from, at: 0, hidden })
    }
}
/// Name, start of the content and end of the box at `at`.
fn mp4_box(from: &mut (impl Read + Seek), at: u64) -> std::io::Result<([u8; 4], u64, u64)> {
    let mut head = [0; 16];
    from.seek(SeekFrom::Start(at))?;
    from.read_exact(&mut head[..8])?;
    let name = [head[4], head[5], head[6], head[7]];
    let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as u64;
    match size {
        1 => {
            from.read_exact(&mut head[8..])?;
            Ok((name, at + 16, at.saturating_add(u64::from_be_bytes(head[8..].try_into().unwrap_or_default()))))
        }
        0 => Ok((name, at + 8, u64::MAX)),
        _ => Ok((name, at + 8, at + size)),
    }
}
fn silent_tracks(from: &mut (impl Read + Seek)) -> std::io::Result<Vec<u64>> {
    let mut at = 0;
    let (mut inside, end) = loop {
        let (name, inside, end) = mp4_box(from, at)?;
        match &name {
            b"moov" => break (inside, end),
            _ if at == 0 && &name != b"ftyp" => return Ok(Vec::new()),
            _ if end <= at + 7 => return Ok(Vec::new()),
            _ => at = end,
        }
    };
    let (mut silent, mut ids, mut parts) = (Vec::new(), Vec::new(), None);
    while inside + 8 <= end {
        let (name, content, next) = mp4_box(from, inside)?;
        if &name == b"trak" && !sounds(from, content, next)? {
            silent.push(inside + 4);
            ids.extend(track_id(from, content, next)?);
        } else if &name == b"mvex" {
            parts = Some((content, next));
        }
        if next <= inside + 7 {
            break;
        }
        inside = next;
    }
    // A film in parts describes every track a second time.
    if let Some((mut at, end)) = parts {
        while at + 8 <= end {
            let (name, content, next) = mp4_box(from, at)?;
            if &name == b"trex" && ids.contains(&number(from, content + 4)?) {
                silent.push(at + 4);
            }
            if next <= at + 7 {
                break;
            }
            at = next;
        }
    }
    Ok(silent)
}
fn number(from: &mut (impl Read + Seek), at: u64) -> std::io::Result<u32> {
    let mut four = [0; 4];
    from.seek(SeekFrom::Start(at))?;
    from.read_exact(&mut four)?;
    Ok(u32::from_be_bytes(four))
}
/// The number in the `tkhd` of a track.
fn track_id(from: &mut (impl Read + Seek), mut at: u64, end: u64) -> std::io::Result<Option<u32>> {
    while at + 8 <= end {
        let (name, content, next) = mp4_box(from, at)?;
        if &name == b"tkhd" {
            // The times before it are longer in the second version.
            let long = number(from, content)? >> 24 == 1;
            return number(from, content + if long { 20 } else { 12 }).map(Some);
        }
        if next <= at + 7 {
            break;
        }
        at = next;
    }
    Ok(None)
}
/// Looks for `mdia/hdlr` with the kind of the track.
fn sounds(from: &mut (impl Read + Seek), mut at: u64, mut end: u64) -> std::io::Result<bool> {
    while at + 8 <= end {
        let (name, content, next) = mp4_box(from, at)?;
        match &name {
            b"mdia" => (at, end) = (content, next),
            b"hdlr" => {
                let mut kind = [0; 12];
                from.seek(SeekFrom::Start(content))?;
                from.read_exact(&mut kind)?;
                return Ok(&kind[8..] == b"soun");
            }
            _ if next <= at + 7 => break,
            _ => at = next,
        }
    }
    Ok(false)
}
impl<R: Read> Read for SoundOnly<R> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(to)?;
        for name in &self.hidden {
            for (i, letter) in b"free".iter().enumerate() {
                if let Some(place) = (name + i as u64).checked_sub(self.at).filter(|p| *p < n as u64) {
                    to[place as usize] = *letter;
                }
            }
        }
        self.at += n as u64;
        Ok(n)
    }
}
impl<R: Seek> Seek for SoundOnly<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = self.from.seek(to)?;
        Ok(self.at)
    }
}

/// Without the prefix Windows adds, which MPV takes for a protocol in some places.
fn plain(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.into(),
        _ => text.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hides_the_picture_from_the_decoder() {
        let cell = |name: &[u8], inside: &[u8]| [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat();
        let track = |kind: &[u8], id: u8| cell(b"trak", &[cell(b"tkhd", &[&[0; 15][..], &[id]].concat()), cell(b"mdia", &cell(b"hdlr", &[&[0; 8], kind, &[0; 9]].concat()))].concat());
        let file = [cell(b"ftyp", b"isom"), cell(b"mdat", b"trak"), cell(b"moov", &[cell(b"mvhd", &[1; 9]), track(b"vide", 1), track(b"soun", 2), cell(b"mvex", &[cell(b"trex", &[0, 0, 0, 0, 0, 0, 0, 2]), cell(b"trex", &[0, 0, 0, 0, 0, 0, 0, 1])].concat())].concat())].concat();
        let mut read = SoundOnly::new(std::io::Cursor::new(&file)).unwrap();
        let mut out: Vec<u8> = Vec::new();
        // In small bites, the name may lie across two.
        while { let mut bite = [0; 3]; let n = read.read(&mut bite).unwrap(); out.extend(&bite[..n]); n > 0 } {}
        // Behind ftyp, mdat, the name of moov and mvhd. The word in the sound itself stays.
        let hidden = 12 + 12 + 8 + 17 + 4;
        let mut want = file.clone();
        want[hidden..hidden + 4].copy_from_slice(b"free");
        let last = want.len() - 12;
        assert_eq!(&want[last..last + 4], b"trex");
        want[last..last + 4].copy_from_slice(b"free");
        assert!(out == want && out != file);
        let broken = SoundOnly::new(std::io::Cursor::new(vec![7; 50])).unwrap();
        assert!(broken.hidden.is_empty());
    }
    #[test]
    fn reads_a_film_on_a_server_from_any_place() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/film.mp4", server.local_addr().unwrap());
        let serve = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for _ in 0..2 {
                let mut stream = server.accept().unwrap().0;
                let from: usize = BufReader::new(&stream).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty())
                    .find_map(|l| l.to_lowercase().strip_prefix("range: bytes=")?.trim_end_matches('-').parse().ok()).unwrap();
                asked.push(from);
                let body: Vec<u8> = (from..200).map(|n| n as u8).collect();
                let _ = stream.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-199/200\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = stream.write_all(&body);
            }
            asked
        });
        let mut film = Remote::open(&url).unwrap();
        assert_eq!(film.length, 200);
        let mut four = [0; 4];
        film.read_exact(&mut four).unwrap();
        assert_eq!(four, [0, 1, 2, 3]);
        film.seek(SeekFrom::Start(150)).unwrap();
        film.read_exact(&mut four).unwrap();
        assert_eq!(four, [150, 151, 152, 153]);
        film.seek(SeekFrom::End(0)).unwrap();
        assert_eq!(film.read(&mut four).unwrap(), 0);
        assert_eq!(serve.join().unwrap(), [0, 150]);
    }
    /// As the servers of Bilibili do: whoever does not say which part, or where it ends, gets nothing.
    #[test]
    fn a_server_that_gives_only_pieces_is_read_to_the_end() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = server.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let part = BufReader::new(&stream).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty())
                    .find_map(|l| { let l = l.to_lowercase(); let (a, b) = l.strip_prefix("range: bytes=")?.split_once('-')?; Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?.min(249))) });
                let Some((from, to)) = part else { let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); continue };
                let body: Vec<u8> = (from..=to).map(|n| n as u8).collect();
                let _ = stream.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{to}/250\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        let url = format!("http://{at}/film.m4s");
        assert!(Remote::open(&url).is_err() && answering(&[url.clone()]).is_err());
        let mut film = first(&["http://127.0.0.1:1/gone".into(), url], |u| Remote::open_in(u, Some(100))).unwrap();
        let mut all = Vec::new();
        film.read_to_end(&mut all).unwrap();
        assert_eq!(all, (0..250).map(|n| n as u8).collect::<Vec<_>>());
        film.seek(SeekFrom::Start(180)).unwrap();
        all.clear();
        film.read_to_end(&mut all).unwrap();
        assert_eq!((all.len(), all[0]), (70, 180));
    }
    #[test]
    fn direct_mp4_skips_disk_but_not_webdav_credentials() {
        let link = "https://example.org/123.MP4?test=1";
        let song = |dav| Song::from_info(json!({"id":"https_dj:h:123:1","source":"https","name":"episode","meta":{"url":link,"webdav":dav}})).unwrap();
        assert_eq!(mp4_link(&song(false)).as_deref(), Some(link));
        assert!(mp4_link(&song(true)).is_none());
        assert!(mp4_link(&Song::from_file("movie.mp4".into())).is_none());
    }

    #[test]
    fn online_opens_before_the_end_and_seeks_across_a_gap() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/film.mp4", server.local_addr().unwrap());
        let length = 100 * BLOCK;
        let serve = std::thread::spawn(move || {
            for from in [0, length - 77] {
                let mut stream = server.accept().unwrap().0;
                let request = BufReader::new(&stream).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
                assert!(request.to_ascii_lowercase().contains(&format!("range: bytes={from}-")));
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{length}\r\nConnection: close\r\n\r\n", length-from, length-1).unwrap();
                // Deliberately withhold the entire middle of the movie.
                stream.write_all(&vec![if from == 0 { 1 } else { 9 }; BLOCK.min(length-from)]).unwrap();
            }
        });
        let mut reader = Online::open(&url).unwrap();
        let mut buf = [0; 16];
        reader.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [1; 16]);
        reader.seek(SeekFrom::End(-77)).unwrap();
        reader.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [9; 16]);
        reader.seek(SeekFrom::Start(32)).unwrap();
        reader.read_exact(&mut buf).unwrap();
        assert_eq!(buf, [1; 16]);
        serve.join().unwrap();
    }

    #[test]
    fn knows_songs_with_a_picture() {
        let online = |source: &str, meta| Song::from_info(json!({"id":"1","name":"a","source":source,"meta":meta})).unwrap();
        assert!(available(&online("bili", json!({}))));
        assert!(!available(&online("wy", json!({}))));
        assert!(available(&Song::from_file("a/b.MKV".into())));
        assert!(!available(&Song::from_file("a/b.flac".into())));
        assert_eq!(plain(Path::new(r"\\?\D:\a.mp4")), r"D:\a.mp4");
    }
}
