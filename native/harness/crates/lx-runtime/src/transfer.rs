//! Where the sound of a song comes from, and getting it: into a buffer that plays while it grows,
//! or into a file for `download`.
use crate::{
    catalog::number,
    library::Song,
    net,
    Result,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    time::Instant,
};

fn max_audio() -> u64 {
    crate::limits::FILE_MB.get() << 20
}
/// The address of a file that can be played, not of a page.
pub fn is_media(url: &str) -> bool {
    let url = url.trim();
    let name = Path::new(url.split(['?', '#']).next().unwrap_or_default());
    let sound = || name.extension().and_then(|e| e.to_str()).is_some_and(|e| ["mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "ape", "wma"].iter().any(|k| e.eq_ignore_ascii_case(k)));
    !url.contains(char::is_whitespace) && url.starts_with("https://") && net::address(url).is_ok() && (crate::video::is_video(name) || sound())
}
pub fn direct(url: &str) -> Result<Song> {
    let (host, _, path, _) = net::address(url)?;
    let name = path
        .split('?')
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("在线音频");
    Song::from_info(
        serde_json::json!({"id":format!("https_{url}"),"source":"https","name":name,"singer":host,"meta":{"url":url,"albumName":"音频直链"}}),
    )
}
/// Where the sound of a song comes from.
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub url: String,
    /// The same file elsewhere, for when `url` does not answer.
    pub spare: Vec<String>,
    /// Known when a custom source answered.
    pub quality: String,
    /// The song of another platform that takes the place of this one.
    pub other: Option<Song>,
}
impl Place {
    pub fn urls(&self) -> impl Iterator<Item = &String> + Clone {
        std::iter::once(&self.url).chain(&self.spare)
    }
}
impl From<String> for Place {
    fn from(url: String) -> Self {
        Self { url, ..Default::default() }
    }
}
static PLATFORMS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// The music platforms that are switched on; the same song is looked for there.
pub fn set_platforms(all: Vec<String>) {
    *PLATFORMS.lock().unwrap_or_else(|e| e.into_inner()) = all;
}
pub(crate) fn platforms() -> Vec<String> {
    PLATFORMS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
/// NetEase gives out songs without a fee itself. Others lead to an error page.
pub(crate) fn netease_public(info: &serde_json::Value) -> Result<String> {
    let id = number(&info["meta"]["songId"]).ok_or("缺少歌曲编号")?;
    let reply = net::exchange(&format!("https://music.163.com/song/media/outer/url?id={id}.mp3"), "GET", "", &[], 1024 * 1024)?;
    let found = net::secure(&reply.location);
    if !(300..400).contains(&reply.status) || found.contains("music.163.com/404") || net::address(&found).is_err() {
        return Err("网易云没有公开这首歌的音频，请启用自定义音源（.js）".into());
    }
    Ok(found)
}
fn address(song: &Song) -> Result<Place> {
    if let Some(url) = song.cached_url() {
        return Ok(url.into());
    }
    address_for(song, &crate::lx_source::preferred_quality(), true, true)
}
/// `other`: whether another platform may help out. `playing`: not for a download.
pub(crate) fn address_for(song: &Song, wanted: &str, other: bool, playing: bool) -> Result<Place> {
    let v = song.info()?;
    let src = v["source"].as_str().unwrap_or("");
    match src {
        "https" => {
            let s = v["meta"]["url"].as_str().ok_or("缺少音频地址")?;
            net::address(s)?;
            return Ok(s.to_owned().into());
        }
        "bili" => {
            let mut spare = crate::bili::audio_urls(&v)?;
            return Ok(Place { url: spare.remove(0), spare, ..Default::default() });
        }
        _ => {}
    }
    crate::attempts::find(song, wanted, other, playing)
}
fn ext(path: &Path) -> Result<&'static str> {
    let ext = kind(path).ok_or("该地址未提供可播放的音频")?;
    let mut decoder = rodio::Decoder::try_from(File::open(path)?)?;
    if decoder.next().is_none() {
        return Err("音频内容为空".into());
    }
    Ok(ext)
}
fn range_total(range: &str, start: u64, length: Option<u64>) -> Option<u64> {
    let (bounds, size) = range.strip_prefix("bytes ")?.split_once('/')?;
    let (from, to) = bounds.split_once('-')?;
    let total = size.parse::<u64>().ok()?;
    (start == from.parse::<u64>().ok()?
        && start < total
        && to.parse::<u64>().ok()? == total - 1
        && length.is_none_or(|n| n == total - start))
    .then_some(total)
}
pub(crate) fn receive_with_auth(
    url:&str,path:&Path,tag:Option<&str>,auth:Option<&str>,
    progress:impl FnMut(u64, Option<u64>, Option<&str>)->Result<()>,
) -> Result<&'static str> {
    receive(url, path, tag, auth, 220, progress)
}
/// `pace`: milliseconds between two calls of `progress`, 0 for one with every piece.
fn receive(
    url:&str,path:&Path,tag:Option<&str>,auth:Option<&str>,pace:u128,
    progress:impl FnMut(u64, Option<u64>, Option<&str>)->Result<()>,
) -> Result<&'static str> {
    let old = fs::metadata(path).map(|m| m.len()).unwrap_or_default();
    let resume = tag.filter(|_| old > 0 && auth.is_none()).map(|t| (old, t));
    if auth.is_none() && crate::bili::media_headers(url).is_some() {
        let from = crate::video::Remote::open(url)?;
        let total = Some(from.length);
        return store(from, path, 0, total, None, pace, progress);
    }
    let response = if let Some(header)=auth {
        let r=net::request(url,"GET",header,&[])?;
        if r.status!=200{
            return Err(format!("音频服务器返回 HTTP {}",r.status).into());
        }
        r
    }else{match net::get_media(url, resume, true) {
        Err(e) if resume.is_some() && e.to_string().ends_with("HTTP 416") => {
            net::get_media(url, None, true)?
        }
        result => result?,
    }};
    if crate::video::is_page(&response.mime()) {
        return Err("平台未开放该音频，请使用已授权的音源".into());
    }
    let new_tag = response.validator();
    let (done, total) = if response.status == 206 {
        if resume.is_none() || new_tag.as_deref().is_some_and(|v| Some(v) != tag) {
            return Err("续传版本发生变化".into());
        }
        let n = range_total(&response.range().unwrap_or_default(), old, response.len())
            .ok_or("无效的续传范围")?;
        (old, Some(n))
    } else {
        (0, response.len())
    };
    let validator = new_tag.or_else(|| (done > 0).then_some(tag).flatten().map(str::to_owned));
    store(response, path, done, total, validator.as_deref(), pace, progress)
}
/// Writes the rest of a file, of which `done` bytes are there already.
fn store(
    mut from: impl Read, path: &Path, mut done: u64, total: Option<u64>, validator: Option<&str>, pace: u128,
    mut progress: impl FnMut(u64, Option<u64>, Option<&str>) -> Result<()>,
) -> Result<&'static str> {
    if total.is_some_and(|n| n > max_audio() || n == 0) {
        return Err(if total == Some(0) { "收到的文件是空的".into() } else { format!("文件超过 {} MB 的上限，可以在插件中心编辑「下载中心」调整", crate::limits::FILE_MB.get()) }.into());
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(done == 0)
        .append(done != 0)
        .open(path)?;
    progress(done, total, validator)?;
    let mut buf = vec![0; 65536];
    let mut last = Instant::now();
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > total.unwrap_or_else(max_audio) {
            return Err("超过音频大小限制".into());
        }
        file.write_all(&buf[..n])?;
        if last.elapsed().as_millis() >= pace {
            progress(done, total, validator)?;
            last = Instant::now()
        }
    }
    drop(file);
    if total.is_some_and(|n| n != done) {
        return Err("传输中断，可继续下载".into());
    }
    // A complete file cannot be resumed. A retry after decode failure or a
    // cancelled final rename must start clean even if the server supplied an ETag.
    progress(done, Some(done), None)?;
    crate::defrag::plain(path)?;
    ext(path)
}
/// How much of a song has arrived.
pub(crate) struct Flow {
    state: std::sync::Mutex<Arrived>,
    moved: std::sync::Condvar,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Arrived {
    pub have: u64,
    pub total: Option<u64>,
    /// Set when nothing more will come.
    pub end: Option<std::result::Result<(), String>>,
}
impl Flow {
    fn new() -> Self {
        Self { state: Default::default(), moved: Default::default() }
    }
    pub fn look(&self) -> Arrived {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn change(&self, edit: impl FnOnce(&mut Arrived)) {
        edit(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()));
        self.moved.notify_all();
    }
}
/// Reads a file that is still being written. Waits for bytes that are on their way.
pub(crate) struct Growing {
    file: File,
    flow: Arc<Flow>,
    at: u64,
}
impl Read for Growing {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut state = self.flow.state.lock().unwrap_or_else(|e| e.into_inner());
        while state.have <= self.at {
            match &state.end {
                Some(Ok(())) => return Ok(0),
                Some(Err(e)) => return Err(std::io::Error::other(e.clone())),
                None => state = self.flow.moved.wait(state).unwrap_or_else(|e| e.into_inner()),
            }
        }
        let ready = (state.have - self.at).min(buf.len() as u64) as usize;
        drop(state);
        let n = self.file.read(&mut buf[..ready])?;
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for Growing {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
            SeekFrom::End(n) => {
                let state = self.flow.look();
                state.total.unwrap_or(state.have).checked_add_signed(n)
            }
        };
        self.at = self.file.seek(SeekFrom::Start(at.ok_or(std::io::ErrorKind::InvalidInput)?))?;
        Ok(self.at)
    }
}

// Playback buffers live only for the lifetime of the playing song. Dropping a
// pending request or the buffer stops the transfer even while WinHTTP is connecting.
pub(crate) struct Buffer {
    pub path: PathBuf,
    _file: File,
    pub flow: Arc<Flow>,
    pub place: Place,
    cancel: Arc<AtomicBool>,
}
impl Drop for Buffer {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        #[cfg(not(windows))]
        let _ = fs::remove_file(&self.path);
    }
}
/// A song that was kept. What plays has a name of its own, so it goes on whatever happens to the kept one meanwhile.
fn here(song: &Song, wanted: &str) -> Option<Pending> {
    let (kept, size, place) = crate::kept::find(song, wanted)?;
    let path = own_place().ok()?;
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, result) = mpsc::channel();
    let request = Pending { result, percent: Arc::new(AtomicU64::new(100)), cancel: cancel.clone(), taken: Default::default() };
    // Another name for the same file, or a copy where that is not possible.
    let linked = fs::hard_link(&kept, &path).is_ok();
    let fetch = move || -> Result<Buffer> {
        let guard = if linked {
            own_file(&path, false).inspect_err(|_| _ = fs::remove_file(&path))?
        } else {
            let guard = own_file(&path, true)?;
            // It may be gone by now, or be written again.
            let copied = File::open(&kept).and_then(|mut from| std::io::copy(&mut from, &mut &guard));
            if copied.as_ref().ok() != Some(&size) {
                drop(guard);
                let _ = fs::remove_file(&path);
                return Err(copied.err().map_or_else(|| "缓存的歌曲不完整".into(), Into::into));
            }
            guard
        };
        let flow = Arc::new(Flow::new());
        flow.change(|s| (s.have, s.total, s.end) = (size, Some(size), Some(Ok(()))));
        Ok(Buffer { path, _file: guard, flow, place, cancel })
    };
    if linked {
        let _ = tx.send(Ok(fetch().ok()?));
        crate::pulse::wake();
    } else {
        std::thread::spawn(move || {
            let _ = tx.send(fetch().map_err(|e| e.to_string()));
            crate::pulse::wake();
        });
    }
    Some(request)
}
/// Where the file of a song that plays is, until it is over.
fn own_place() -> Result<PathBuf> {
    #[cfg(not(windows))]
    remove_leftovers();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    Ok(std::env::temp_dir().join(format!("lx-native-{}-{now}.audio", std::process::id())))
}
fn own_file(path: &Path, new: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(new).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE};
        // Let Windows reclaim the file even if the process exits while a network
        // worker or decoder still owns a second handle.
        options.custom_flags(FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE);
    }
    Ok(options.open(path)?)
}
/// Songs of an earlier run that was cut off. In a container every run has the same number.
#[cfg(not(windows))]
fn remove_leftovers() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        for file in fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let owner = name.strip_prefix("lx-native-").filter(|n| n.ends_with(".audio")).and_then(|n| n.split('-').next()?.parse::<u32>().ok());
            if owner.is_some_and(|pid| pid == std::process::id() || cfg!(target_os = "linux") && !Path::new(&format!("/proc/{pid}")).exists()) {
                let _ = fs::remove_file(file.path());
            }
        }
    });
}
impl Buffer {
    /// A reader for a song that has not arrived completely, with its final size.
    pub fn growing(&self) -> Result<Option<(Growing, u64)>> {
        let state = self.flow.look();
        match (state.end, state.total) {
            (None, Some(total)) => Ok(Some((Growing { file: File::open(&self.path)?, flow: self.flow.clone(), at: 0 }, total))),
            _ => Ok(None),
        }
    }
    /// All of it is here.
    pub fn arrived(&self) -> bool {
        let state = self.flow.look();
        state.end.is_some() || state.total.is_none()
    }
    /// Whether every position can be reached by reading on from the start.
    pub fn plain_seek(&self) -> bool {
        !matches!(kind(&self.path), Some("flac"))
    }
}
pub(crate) struct Pending {
    result: Receiver<std::result::Result<Buffer, String>>,
    pub percent: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    taken: std::cell::Cell<bool>,
}
impl Pending {
    pub fn take(&self) -> std::result::Result<std::result::Result<Buffer, String>, mpsc::TryRecvError> {
        let result = self.result.try_recv();
        self.taken.set(result.is_ok());
        result
    }
}
#[cfg(test)]
impl Pending {
    pub fn wait(&self, limit: std::time::Duration) -> Result<Buffer> {
        let result = self.result.recv_timeout(limit)?;
        self.taken.set(true);
        Ok(result?)
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if !self.taken.get() {
            self.cancel.store(true, Ordering::Release)
        }
    }
}
/// The format, from the first bytes.
pub(crate) fn kind(path: &Path) -> Option<&'static str> {
    let mut b = [0; 12];
    File::open(path).ok()?.read_exact(&mut b).ok()?;
    if b.starts_with(b"RIFF") && &b[8..] == b"WAVE" {
        Some("wav")
    } else if b.starts_with(b"fLaC") {
        Some("flac")
    } else if b.starts_with(b"OggS") {
        Some("ogg")
    } else if &b[4..8] == b"ftyp" {
        Some("m4a")
    } else if b.starts_with(b"ID3") || b[0] == 255 && b[1] & 224 == 224 {
        Some("mp3")
    } else {
        None
    }
}
/// Bytes to have before playback starts: about three seconds, more when the length is unknown.
fn enough(total: u64, seconds: u64) -> u64 {
    (if seconds > 0 { total * 3 / seconds } else { 1024 * 1024 }).max(256 * 1024).min(total)
}
/// Fetches a song to play. With `early` the buffer comes as soon as playback can start.
pub(crate) fn buffer(song: &Song, access: Option<Arc<crate::dav::Access>>, early: bool) -> Result<Pending> {
    let song = song.clone();
    let wanted = crate::lx_source::preferred_quality();
    if let Some(ready) = here(&song, &wanted) {
        return Ok(ready);
    }
    let path = own_place()?;
    let guard = own_file(&path, true)?;
    let (tx, result) = mpsc::channel();
    let percent = Arc::new(AtomicU64::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let flow = Arc::new(Flow::new());
    let mut file = Some(Buffer { path: path.clone(), _file: guard, flow: flow.clone(), place: Place::default(), cancel: cancel.clone() });
    let request = Pending { result, percent: percent.clone(), cancel: cancel.clone(), taken: Default::default() };
    std::thread::spawn(move || {
        let seconds = song.length.split(':').fold(0, |sum, part| sum * 60 + part.trim().parse::<u64>().unwrap_or(0));
        let mut from = Place::default();
        let result = address(&song).and_then(|place| {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            let auth=if matches!(&song.source,crate::library::Source::Online(v) if v["meta"]["webdav"]==true) {
                Some(access.as_ref().and_then(|a|a.header(&place.url)).ok_or("请重新连接 WebDAV 音乐文件夹")?)
            }else{None};
            if let Some(file) = &mut file {
                file.place = place.clone();
            }
            from = place.clone();
            // Whoever plays waits for every byte.
            let begun = std::cell::Cell::new(false);
            let mut take = |url: &str| receive(url, &path, None, auth, 0, |n, total, _| {
                begun.set(true);
                if cancel.load(Ordering::Acquire) {
                    return Err("已取消".into());
                }
                flow.change(|s| (s.have, s.total) = (n, total));
                if let Some(t) = total.filter(|t| *t > 0) {
                    percent.store(n * 100 / t, Ordering::Relaxed);
                    // Other formats may keep their index at the end.
                    if early && file.is_some() && n < t && n >= enough(t, seconds) && matches!(kind(&path), Some("mp3" | "flac" | "wav")) {
                        let _ = tx.send(Ok(file.take().unwrap()));
                        crate::pulse::wake();
                    }
                }
                Ok(())
            });
            let mut got = take(&place.url);
            for url in &place.spare {
                if got.is_ok() || begun.get() || cancel.load(Ordering::Acquire) {
                    break;
                }
                got = take(url);
            }
            got
        });
        let result = result.map_err(|e| e.to_string());
        flow.change(|s| {
            // Whatever is odd about the file, all of it is here.
            let whole = s.have > 0 && s.total == Some(s.have);
            s.end = Some(result.clone().map(|_| ()).or_else(|e| if whole { Ok(()) } else { Err(e) }));
        });
        let whole = result.is_ok();
        if let Some(file) = file {
            let _ = tx.send(result.map(|_| file));
        }
        // The file is there as long as the song plays, and this takes a moment.
        if whole {
            let _ = crate::kept::keep(&song, &wanted, &path, &from);
        }
    });
    Ok(request)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{io::BufRead, net::TcpListener};
    pub(crate) fn wave() -> Vec<u8> {
        let mut raw = std::io::Cursor::new(Vec::new());
        let mut wav = hound::WavWriter::new(
            &mut raw,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for n in 0..8000 {
            wav.write_sample((n % 64) as i16).unwrap()
        }
        wav.finalize().unwrap();
        raw.into_inner()
    }
    pub(crate) fn server(body: Vec<u8>, range: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/track.wav", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let headers = std::io::BufReader::new(&stream)
                .lines()
                .map_while(|line| line.ok())
                .take_while(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            let (code, extra, offset) = if range {
                assert!(
                    headers.contains("range: bytes=128-") && headers.contains("if-range: \"a\"")
                );
                (
                    "206 Partial Content",
                    format!(
                        "Content-Range: bytes 128-{}/{}\r\n",
                        body.len() - 1,
                        body.len()
                    ),
                    128,
                )
            } else {
                ("200 OK", String::new(), 0)
            };
            write!(stream,"HTTP/1.1 {code}\r\n{extra}ETag: \"a\"\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()-offset).unwrap();
            stream.write_all(&body[offset..]).unwrap();
        });
        url
    }
    #[test]
    fn range_resume_and_mime_spoof() -> Result<()> {
        let raw = wave();
        let path = std::env::temp_dir().join(format!("lx-range-{}.part", std::process::id()));
        for ranged in [true, false] {
            fs::write(&path, &raw[..128])?;
            let ty = receive_with_auth(
                &server(raw.clone(), ranged),
                &path,
                Some("\"a\""),
                None,
                |_, _, _| Ok(()),
            )?;
            assert_eq!(ty, "wav");
            assert_eq!(fs::read(&path)?, raw);
        }
        assert!(receive_with_auth(
            &server(b"<!DOCTYPE html>test".to_vec(), false),
            &path,
            None,
            None,
            |_, _, _| Ok(())
        )
        .is_err());
        assert_eq!(range_total("bytes 44-56/57", 12, None), None);
        fs::remove_file(path)?;
        Ok(())
    }
    #[test]
    fn playable_buffer_is_removed_on_drop() -> Result<()> {
        let song = direct(&server(wave(), false))?;
        let request = buffer(&song, None, true)?;
        let file = request.wait(std::time::Duration::from_secs(5))?;
        let path = file.path.clone();
        assert_eq!(ext(&path)?, "wav");
        drop(file);
        assert!(!path.exists());
        Ok(())
    }
    #[test]
    #[ignore = "contacts public media endpoint"]
    fn check_public_response() -> Result<()> {
        let mut r = net::get("https://music.163.com/song/media/outer/url?id=139774.mp3")?;
        let mut bytes = [0; 12];
        r.read_exact(&mut bytes)?;
        eprintln!("{}", r.mime());
        assert!(r.mime().starts_with("audio/"));
        Ok(())
    }
}
