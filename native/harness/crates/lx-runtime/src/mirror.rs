//! One large file whose length and checksum are known beforehand, from any of several addresses that hand
//! out the same. What arrived stays, so another address or a later try goes on where the last one ended.
use crate::{net, process, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

pub const STOPPED: &str = "已取消";
/// What arrived is not what was announced, wherever it came from.
pub const OTHER: &str = "下载的文件和登记的校验值不一致";
/// After so long it is known how fast an address is.
const LOOK: Duration = if cfg!(test) { Duration::from_millis(300) } else { Duration::from_secs(5) };
/// When the rest takes longer than this, the other addresses are measured too.
const LONG: Duration = if cfg!(test) { Duration::from_secs(1) } else { Duration::from_secs(20) };
/// So much is taken from an address to measure it, or for so long. Every connection begins slowly, a far one for
/// a second and more, so its first part does not count.
const PIECE: u64 = 2 << 20;
const WARM: u64 = 512 << 10;
const TRIAL: Duration = Duration::from_secs(3);
/// A fast one may be out of reach just then, so they are measured again: after this, and three times as long each time.
const AGAIN: Duration = if cfg!(test) { Duration::from_millis(500) } else { Duration::from_secs(20) };

pub struct Wanted<'a> {
    pub urls: &'a [String],
    pub bytes: u64,
    pub sum: &'a str,
    pub to: &'a Path,
}
pub enum Step {
    /// Bytes that are here.
    Have(u64),
    /// The connection broke, with so many bytes here.
    Again(u64),
}

/// The other addresses, measured while the file comes from the first one that answered. That one was only the
/// quickest to answer: another can be forty times as fast. Nothing waits for those that cannot be reached.
struct Race {
    news: Option<mpsc::Receiver<(usize, u64)>>,
    stop: Arc<AtomicBool>,
    due: Instant,
    pause: Duration,
}
impl Race {
    fn new() -> Self {
        Self { news: None, stop: Default::default(), due: Instant::now(), pause: AGAIN }
    }
    /// Those that still measure stop.
    fn end(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.news = None;
    }
    fn begin(&mut self, wanted: &Wanted, ways: &[usize], now: usize, have: u64) {
        self.end();
        self.stop = Default::default();
        let others: Arc<Vec<(usize, String)>> = Arc::new(ways.iter().filter(|w| **w != now).map(|w| (*w, wanted.urls[*w].clone())).collect());
        let (tell, news) = mpsc::channel();
        let next = Arc::new(AtomicUsize::new(0));
        for _ in 0..others.len().min(3) {
            let (others, next, tell, stop, bytes) = (others.clone(), next.clone(), tell.clone(), self.stop.clone(), wanted.bytes);
            let _ = std::thread::Builder::new().name("lx-mirror".into()).spawn(move || {
                while let Some((way, url)) = others.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| !stop.load(Ordering::Acquire)) {
                    if let Ok(speed) = speed(url, have, bytes, &|| !stop.load(Ordering::Acquire)) {
                        let _ = tell.send((*way, speed));
                    }
                }
            });
        }
        self.news = Some(news);
        self.due = Instant::now() + self.pause;
        self.pause *= 3;
    }
    /// An address that is clearly faster than the one in use.
    fn better(&self, own: f64) -> Option<usize> {
        let (way, speed) = self.news.as_ref()?.try_recv().ok()?;
        (speed as f64 > own * 1.5).then_some(way)
    }
}
impl Drop for Race {
    fn drop(&mut self) {
        self.end();
    }
}
/// Bytes in a second from an address, of the part that is still wanted.
fn speed(url: &str, have: u64, bytes: u64, go_on: &dyn Fn() -> bool) -> Result<u64> {
    let (mut answer, from) = open(url, have, bytes, go_on)?;
    if from != have {
        return Err("服务器没有从中断的地方继续".into());
    }
    let (begun, mut got, mut buffer) = (Instant::now(), 0, vec![0; 32 << 10]);
    let mut warm = None;
    while go_on() && got < PIECE && begun.elapsed() < TRIAL {
        match answer.read(&mut buffer)? {
            0 => break,
            n => got += n as u64,
        }
        if warm.is_none() && got >= WARM {
            warm = Some((Instant::now(), got));
        }
    }
    let over = |since: Instant, from: u64| ((got - from) as f64 / since.elapsed().as_secs_f64().max(0.001)) as u64;
    let all = over(begun, 0);
    // Too little came after the beginning to say more.
    Ok(warm.filter(|w| got - w.1 >= WARM).map_or(all, |w| all.max(over(w.0, w.1))))
}

/// The number of the address that had it. `go_on` is asked between any two pieces.
pub fn get(wanted: &Wanted, go_on: &dyn Fn() -> bool, tell: &dyn Fn(Step)) -> Result<usize> {
    let mut ways: Vec<usize> = (0..wanted.urls.len()).collect();
    let (mut at, mut round, mut failures, mut spoiled) = (0, 0, 0, 0);
    let mut race = Race::new();
    loop {
        let way = *ways.get(at).ok_or("没有下载地址")?;
        let before = fs::metadata(wanted.to).map_or(0, |m| m.len());
        let got = more(wanted, way, before, &ways, &mut race, go_on, tell);
        if !go_on() {
            return Err(STOPPED.into());
        }
        let error = match got {
            Ok(Some(faster)) => {
                at = ways.iter().position(|w| *w == faster).unwrap_or(at);
                continue;
            }
            Ok(None) if sum(wanted.to)?.eq_ignore_ascii_case(wanted.sum) => return Ok(way),
            Ok(None) => {
                // What was kept from before may be at fault, once. Then it is this address.
                fs::remove_file(wanted.to)?;
                spoiled += 1;
                if before == 0 || spoiled > 2 {
                    ways.remove(at);
                    at = if at < ways.len() { at } else { 0 };
                }
                if ways.is_empty() {
                    return Err(OTHER.into());
                }
                continue;
            }
            Err(e) => e,
        };
        if error.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::StorageFull) {
            return Err(error);
        }
        let kept = fs::metadata(wanted.to).map_or(0, |m| m.len());
        let moved = kept > before + (1 << 20);
        failures = if moved { 1 } else { failures + 1 };
        // Nothing at all came: the server is out of reach, which waiting rarely changes.
        if failures > if ways.len() > 1 { ways.len() * 2 } else if kept == 0 { 1 } else { 3 } {
            return Err(error);
        }
        if ways.len() > 1 {
            at = (at + 1) % ways.len();
            round += usize::from(at == 0);
        }
        tell(Step::Again(kept));
        let pause = if round == 0 && ways.len() > 1 { 2 } else { failures.min(6) * 8 };
        for _ in 0..pause {
            std::thread::sleep(Duration::from_millis(100));
            if !go_on() {
                return Err(STOPPED.into());
            }
        }
    }
}

/// The answer of an address, and where in the file it begins.
fn open(url: &str, mut have: u64, bytes: u64, go_on: &dyn Fn() -> bool) -> Result<(net::Response, u64)> {
    // Only a line in the user's own network may come without encryption.
    let near = |url: &str| url.strip_prefix("http://").is_some_and(|r| net::near(r.split(['/', ':', '?', '#']).next().unwrap_or_default()));
    let plain = near(url);
    let head = format!("User-Agent: LX-Music\r\n{}", if have > 0 { format!("Range: bytes={have}-\r\n") } else { String::new() });
    let mut url = url.to_owned();
    let mut answer = None;
    for _ in 0..6 {
        if !go_on() {
            return Err(STOPPED.into());
        }
        let r = net::request_ex(&url, "GET", &head, &[], plain)?;
        match (r.status, r.header("location")) {
            (301 | 302 | 303 | 307 | 308, Some(next)) if next.starts_with("https://") || plain && near(&next) => url = next,
            _ => {
                answer = Some(r);
                break;
            }
        }
    }
    let answer = answer.ok_or("转到其他地址的次数过多")?;
    let whole = match answer.status {
        206 => {
            let range = answer.range().unwrap_or_default();
            if !range.starts_with(&format!("bytes {have}-")) {
                return Err("服务器没有从中断的地方继续".into());
            }
            range.rsplit_once('/').and_then(|r| r.1.parse().ok())
        }
        200 => {
            have = 0;
            answer.len()
        }
        status => return Err(format!("服务器返回 HTTP {status}").into()),
    };
    // A page that says no, or another file. What is here already is kept.
    if whole.is_some_and(|n| n != bytes) || answer.mime().starts_with("text/html") {
        return Err("服务器给的不是这个文件".into());
    }
    Ok((answer, have))
}

/// Takes the rest from one address. Gives another one when that is clearly faster.
fn more(wanted: &Wanted, way: usize, mut have: u64, ways: &[usize], race: &mut Race, go_on: &dyn Fn() -> bool, tell: &dyn Fn(Step)) -> Result<Option<usize>> {
    if have == wanted.bytes {
        return Ok(None);
    }
    if have > wanted.bytes {
        have = 0;
    }
    let (mut answer, have_now) = open(&wanted.urls[way], have, wanted.bytes, go_on)?;
    have = have_now;
    let mut file = fs::OpenOptions::new().create(true).write(true).truncate(false).open(wanted.to)?;
    file.set_len(have)?;
    file.seek(SeekFrom::Start(have))?;
    let (begun, from) = (Instant::now(), have);
    let mut buffer = vec![0; 128 << 10];
    loop {
        if !go_on() {
            return Err(STOPPED.into());
        }
        tell(Step::Have(have));
        let speed = (have - from) as f64 / begun.elapsed().as_secs_f64().max(0.001);
        if ways.len() > 1 && race.due <= Instant::now() && begun.elapsed() > LOOK && (wanted.bytes - have) as f64 > speed * LONG.as_secs_f64() {
            race.begin(wanted, ways, way, have);
        }
        if let Some(faster) = race.better(speed).filter(|w| ways.contains(w)) {
            race.end();
            file.sync_all()?;
            return Ok(Some(faster));
        }
        match answer.read(&mut buffer)? {
            0 => break,
            n => {
                have += n as u64;
                if have > wanted.bytes {
                    drop(file);
                    fs::remove_file(wanted.to)?;
                    return Err("文件比预期的大".into());
                }
                file.write_all(&buffer[..n])?;
            }
        }
    }
    file.sync_all()?;
    if have < wanted.bytes { Err("连接中断".into()) } else { Ok(None) }
}
pub fn sum(file: &Path) -> Result<String> {
    let (mut file, mut hash, mut buffer) = (File::open(file)?, Sha256::new(), vec![0; 256 << 10]);
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(process::hex(&hash.finalize())),
            n => hash.update(&buffer[..n]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Answers every request with what `say` makes of the first byte that is wanted: the head and the body.
    fn server(say: impl Fn(usize) -> (String, Vec<u8>) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for wire in listener.incoming() {
                let Ok(mut wire) = wire else { return };
                let mut asked = Vec::new();
                let mut part = [0; 1024];
                while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                    match wire.read(&mut part) {
                        Ok(n) if n > 0 => asked.extend(&part[..n]),
                        _ => break,
                    }
                }
                let asked = String::from_utf8_lossy(&asked).to_lowercase();
                let from = asked.split("bytes=").nth(1).and_then(|r| r.split('-').next()?.parse().ok()).unwrap_or(0);
                let (head, body) = say(from);
                let _ = wire.write_all(format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").as_bytes());
                let _ = wire.write_all(&body);
            }
        });
        url
    }

    #[test]
    fn a_slow_address_gives_way_to_a_fast_one() {
        let all: Vec<u8> = (0..2_000_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let size = all.len();
        let head = move |from: usize| if from > 0 { format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{size}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", size - 1, size - from) } else { format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n") };
        // So many bytes every 20 ms, and how many were taken of it.
        let paced = |piece: usize| {
            let (listener, all, sent) = (TcpListener::bind("127.0.0.1:0").unwrap(), all.clone(), Arc::new(AtomicUsize::new(0)));
            let (url, count) = (format!("http://{}/file", listener.local_addr().unwrap()), sent.clone());
            std::thread::spawn(move || {
                for wire in listener.incoming() {
                    let (Ok(mut wire), all, count) = (wire, all.clone(), count.clone()) else { return };
                    std::thread::spawn(move || {
                        let (mut asked, mut part) = (Vec::new(), [0; 1024]);
                        while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                            match wire.read(&mut part) {
                                Ok(n) if n > 0 => asked.extend(&part[..n]),
                                _ => return,
                            }
                        }
                        let from = String::from_utf8_lossy(&asked).to_lowercase().split("bytes=").nth(1).and_then(|r| r.split('-').next()?.parse().ok()).unwrap_or(0);
                        let _ = wire.write_all(head(from).as_bytes());
                        for piece in all[from..].chunks(piece) {
                            if wire.write_all(piece).is_err() {
                                return;
                            }
                            count.fetch_add(piece.len(), Ordering::Relaxed);
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    });
                }
            });
            (url, sent)
        };
        let (slow, taken) = paced(2_000);
        let (slower, _) = paced(1_000);
        let (fast, _) = paced(100_000);
        let gone = "http://127.0.0.1:9/file".to_owned();
        let to = std::env::temp_dir().join(format!("lx-mirror-race-{}", std::process::id()));
        let _ = fs::remove_file(&to);
        let right = process::hex(&Sha256::digest(&all));
        let get = |urls: &[String]| super::get(&Wanted { urls, bytes: size as u64, sum: &right, to: &to }, &|| true, &|_| {}).map_err(|e| e.to_string());
        let begun = Instant::now();
        assert_eq!(get(&[slow.clone(), gone.clone(), slower.clone(), fast.clone()]), Ok(3));
        assert_eq!(fs::read(&to).unwrap(), all);
        assert!(taken.load(Ordering::Relaxed) > 10_000, "it began with the slow one");
        assert!(begun.elapsed() < Duration::from_secs(12), "{:?}", begun.elapsed());
        // The fast one stays when it comes first, whatever the others do.
        fs::remove_file(&to).unwrap();
        assert_eq!(get(&[fast, slow, gone]), Ok(0));
        fs::remove_file(&to).unwrap();
    }

    /// The real lines: LX_FILE_URLS (blank between them), LX_FILE_SIZE, LX_FILE_SHA256.
    #[test]
    #[ignore = "needs the internet"]
    fn a_real_file_from_the_fastest_line() {
        let want = |name: &str| std::env::var(name).unwrap();
        let urls: Vec<String> = want("LX_FILE_URLS").split(' ').map(str::to_owned).collect();
        let to = std::env::temp_dir().join(format!("lx-mirror-live-{}", std::process::id()));
        let (begun, last) = (Instant::now(), std::cell::Cell::new(0));
        let told = |step: Step| if let Step::Have(n) = step {
            if begun.elapsed().as_secs() > last.get() {
                last.set(begun.elapsed().as_secs());
                println!("{} s: {} KB", last.get(), n >> 10);
            }
        };
        let way = super::get(&Wanted { urls: &urls, bytes: want("LX_FILE_SIZE").parse().unwrap(), sum: &want("LX_FILE_SHA256"), to: &to }, &|| true, &told);
        let _ = fs::remove_file(&to);
        println!("from {} in {:?}", urls[way.unwrap()], begun.elapsed());
    }

    #[test]
    fn the_next_address_goes_on_with_what_is_here() {
        let all: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let size = all.len();
        let part = move |all: &[u8], from: usize| (if from > 0 { format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/{size}\r\nContent-Length: {}", size - 1, size - from) } else { format!("200 OK\r\nContent-Length: {size}") }, all[from..].to_vec());
        let page = server(|_| ("200 OK\r\nContent-Type: text/html\r\nContent-Length: 5".into(), b"<html".to_vec()));
        let gone = server(|_| ("503 Service Unavailable\r\nContent-Length: 0".into(), vec![]));
        let (a, b, c) = (all.clone(), all.clone(), all.clone());
        let breaks = server(move |from| { let (head, body) = part(&a, from); (head, body[..100_000.min(body.len())].to_vec()) });
        let fine = server(move |from| { assert!(from > 0, "it goes on"); part(&b, from) });
        let other = server(move |from| { let mut c = c.clone(); c[size - 1] ^= 1; part(&c, from) });
        let to = std::env::temp_dir().join(format!("lx-mirror-{}", std::process::id()));
        let _ = fs::remove_file(&to);
        let right = process::hex(&Sha256::digest(&all));
        let get = |urls: &[&String]| {
            let urls: Vec<String> = urls.iter().map(|u| u.to_string()).collect();
            super::get(&Wanted { urls: &urls, bytes: size as u64, sum: &right, to: &to }, &|| true, &|_| {}).map_err(|e| e.to_string())
        };
        assert_eq!(get(&[&page, &gone, &breaks, &fine]), Ok(3));
        assert_eq!(fs::read(&to).unwrap(), all);
        fs::remove_file(&to).unwrap();
        assert_eq!(get(&[&other]), Err(OTHER.into()));
        assert!(!to.exists(), "nothing of it stays");
        assert!(get(&[&gone, &page]).is_err() && get(&[]).is_err());
        let stopped = super::get(&Wanted { urls: &[fine], bytes: 1, sum: "", to: &to }, &|| false, &|_| {});
        assert_eq!(stopped.unwrap_err().to_string(), STOPPED);
        let _ = fs::remove_file(&to);
    }
}
