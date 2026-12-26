//! One large file whose length and checksum are known beforehand, from any of several addresses that hand
//! out the same. What arrived stays, so another address or a later try goes on where the last one ended.
use crate::{net, process, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    time::{Duration, Instant},
};

pub const STOPPED: &str = "已取消";
/// What arrived is not what was announced, wherever it came from.
pub const OTHER: &str = "下载的文件和登记的校验值不一致";
/// Slower than this another address is worth a try.
const SLOW: u64 = 60 << 10;
const PATIENCE: Duration = Duration::from_secs(12);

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

/// The number of the address that had it. `go_on` is asked between any two pieces.
pub fn get(wanted: &Wanted, go_on: &dyn Fn() -> bool, tell: &dyn Fn(Step)) -> Result<usize> {
    let mut ways: Vec<usize> = (0..wanted.urls.len()).collect();
    let (mut at, mut round, mut failures, mut spoiled) = (0, 0, 0, 0);
    loop {
        let way = *ways.get(at).ok_or("没有下载地址")?;
        let before = fs::metadata(wanted.to).map_or(0, |m| m.len());
        let got = more(wanted, &wanted.urls[way], before, round == 0 && ways.len() > 1, go_on, tell);
        if !go_on() {
            return Err(STOPPED.into());
        }
        let error = match got {
            Ok(()) if sum(wanted.to)?.eq_ignore_ascii_case(wanted.sum) => return Ok(way),
            Ok(()) => {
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

fn more(wanted: &Wanted, url: &str, mut have: u64, hurry: bool, go_on: &dyn Fn() -> bool, tell: &dyn Fn(Step)) -> Result<()> {
    if have == wanted.bytes {
        return Ok(());
    }
    if have > wanted.bytes {
        have = 0;
    }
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
    let mut answer = answer.ok_or("转到其他地址的次数过多")?;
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
    if whole.is_some_and(|n| n != wanted.bytes) || answer.mime().starts_with("text/html") {
        return Err("服务器给的不是这个文件".into());
    }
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
        if hurry && begun.elapsed() > PATIENCE && (have - from) / begun.elapsed().as_secs().max(1) < SLOW {
            return Err("这条线路太慢".into());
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
    if have < wanted.bytes { Err("连接中断".into()) } else { Ok(()) }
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
