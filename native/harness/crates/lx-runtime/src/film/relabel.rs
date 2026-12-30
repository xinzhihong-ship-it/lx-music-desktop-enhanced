//! Apple decodes H.265 only where the file calls it `hvc1`, and many call it `hev1`. The pictures are the same as
//! long as what the decoder has to know stands at the front, so the name is changed while the file passes through.
//! Nothing is stored or converted.
use crate::{net, Result};
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

/// Addresses plugins may show. Nobody can have this program fetch any other.
static SHOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn shown(url: &str) {
    let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if all.last().is_some_and(|u| u == url) {
        return;
    }
    if let Some(i) = all.iter().position(|u| u == url) {
        all.remove(i);
    } else if all.len() >= 4000 {
        all.remove(0);
    }
    all.push(url.into());
}

struct Names {
    length: u64,
    /// Bytes for a second of the film.
    need: u64,
    /// Where which name goes.
    new: Vec<(u64, [u8; 4])>,
    /// Apple asks for a file in many parts, often for the same again. A line to the server takes a second or
    /// more to open, so one that is still there goes on for the next question, and what just came is kept.
    lines: Mutex<Vec<Line>>,
    /// Where the table is, which is asked for again and again. It is not given up for pictures.
    table: (u64, u64),
    kept: Mutex<Vec<(u64, Vec<u8>)>>,
}
/// What a server sends is taken by a thread of its own, so that nobody has to wait for a line that hangs.
struct Line {
    parts: mpsc::Receiver<Vec<u8>>,
    at: u64,
    since: Instant,
}
impl Line {
    fn new(mut body: impl Read + Send + 'static, at: u64) -> Self {
        let (tx, parts) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let mut piece = vec![0; PIECE];
            while let Ok(n @ 1..) = body.read(&mut piece) {
                if tx.send(piece[..n].to_vec()).is_err() { return }
            }
        });
        Self { parts, at, since: Instant::now() }
    }
}
/// Some servers let one line crawl while the next one flies, and often several in a row. A line that brings less
/// than the film needs, while somebody waits for it, gets two more beside it, and the best of them goes on.
struct Race {
    /// How long somebody waited for the line of now, and what came in that time.
    waited: Duration,
    came: u64,
    asked: Vec<mpsc::Receiver<Line>>,
    others: Vec<Rival>,
    /// How many were no better. Where all lines are slow, more of them only take the room from each other.
    lost: u32,
}
struct Rival {
    line: Line,
    since: Instant,
    /// Where it and the line of now were when it came.
    began: u64,
    met: u64,
}
impl Rival {
    fn is_better(&self, now: &Line) -> bool {
        let (mine, other) = (self.line.at - self.began, now.at - self.met);
        self.since.elapsed() > Duration::from_millis(300) && mine > other + other / 2 + (16 << 10)
    }
}
impl Race {
    fn new(lost: u32) -> Self {
        Self { waited: Duration::ZERO, came: 0, asked: vec![], others: vec![], lost }
    }
    fn is_slow(&self, need: u64) -> bool {
        self.waited >= SLOW * (1 << (self.lost / 4).min(4)) && u128::from(self.came) * 1000 < u128::from(need) * self.waited.as_millis()
    }
    /// The one that is furthest.
    fn first(&mut self) -> Option<Line> {
        let i = (0..self.others.len()).max_by_key(|&i| self.others[i].line.at)?;
        Some(self.others.swap_remove(i).line)
    }
}
const SLOW: Duration = Duration::from_millis(800);
const RIVALS: usize = 2;
/// A server that says nothing for so long is asked again.
const HANGS: Duration = Duration::from_millis(1500);
/// Asks again beside the first question when that takes long, up to three times. The first answer counts.
fn hurry<T: Send + 'static>(run: impl Fn() -> Result<T> + Send + Sync + 'static) -> Result<T> {
    let (tx, answers) = mpsc::channel();
    let run = Arc::new(run);
    let ask = || {
        let (run, tx) = (run.clone(), tx.clone());
        std::thread::spawn(move || _ = tx.send(run().map_err(|e| e.to_string())));
    };
    ask();
    let (mut asked, mut open) = (1, 1);
    loop {
        match answers.recv_timeout(HANGS) {
            Ok(Ok(all)) => return Ok(all),
            Ok(Err(e)) => {
                open -= 1;
                if open == 0 { return Err(e.into()) }
            }
            Err(_) if asked < 3 => {
                (asked, open) = (asked + 1, open + 1);
                ask();
            }
            Err(_) => {}
        }
    }
}
const LINES: usize = 3;
/// Nearer than this a line is read on, which is faster than another one.
const AHEAD: u64 = 512 << 10;
const PIECE: usize = 64 << 10;
/// 12 MB for a film.
const KEPT: usize = 192;
impl Names {
    fn keep(&self, at: u64, data: Vec<u8>) {
        let mut all = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        // Servers send little at a time.
        if let Some((_, d)) = all.iter_mut().rev().take(4).find(|(n, d)| n + d.len() as u64 == at && d.len() + data.len() <= PIECE) {
            return d.extend(data);
        }
        if all.len() >= KEPT {
            let other = all.iter().position(|(n, _)| *n < self.table.0 || *n >= self.table.1).unwrap_or(0);
            all.remove(other);
        }
        all.push((at, data));
    }
    fn kept(&self, at: u64, buf: &mut [u8]) -> usize {
        let all = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let Some((n, data)) = all.iter().rev().find(|(n, d)| at >= *n && at - n < d.len() as u64) else { return 0 };
        let rest = &data[(at - n) as usize..];
        let count = rest.len().min(buf.len());
        buf[..count].copy_from_slice(&rest[..count]);
        count
    }
    fn line(&self, at: u64) -> Option<Line> {
        let mut all = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|l| l.since.elapsed() < Duration::from_secs(20));
        let i = (0..all.len()).filter(|&i| at >= all[i].at && at - all[i].at <= AHEAD).max_by_key(|&i| all[i].at)?;
        Some(all.remove(i))
    }
    fn park(&self, mut line: Line) {
        line.since = Instant::now();
        let mut all = self.lines.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() >= LINES {
            all.remove(0);
        }
        all.push(line);
    }
}
static KNOWN: Mutex<Vec<(String, Arc<Names>)>> = Mutex::new(Vec::new());

/// Room for the table of a film of many hours.
const TABLE: u64 = 48 << 20;
type Bits<'a> = (&'a [u8], usize);
/// The boxes in `(bytes, where they are)`, as name, content and the place of the name.
fn boxes((data, at): Bits<'_>) -> Vec<([u8; 4], Bits<'_>, usize)> {
    let (mut out, mut i) = (vec![], 0);
    while let Some(head) = data.get(i..i + 8) {
        let name = [head[4], head[5], head[6], head[7]];
        let (skip, size) = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
            0 => (8, data.len() - i),
            1 => match data.get(i + 8..i + 16) {
                Some(b) => (16, usize::try_from(u64::from_be_bytes(b.try_into().unwrap_or_default())).unwrap_or(0)),
                None => break,
            },
            n => (8, n as usize),
        };
        let Some(body) = i.checked_add(size).filter(|_| size >= skip).and_then(|end| data.get(i + skip..end)) else { break };
        out.push((name, (body, at + i + skip), at + i + 4));
        i += size;
    }
    out
}
/// What the table of a file has to say differently, from where the table begins.
fn names(moov: &[u8]) -> Vec<(u64, [u8; 4])> {
    let mut found = vec![];
    let mut open = vec![(moov, 0)];
    while let Some(here) = open.pop() {
        for (name, body, _) in boxes(here) {
            match &name {
                b"trak" | b"mdia" | b"minf" | b"stbl" => open.push(body),
                b"stsd" if body.0.len() > 8 => {
                    for (kind, entry, place) in boxes((&body.0[8..], body.1 + 8)) {
                        // A picture entry has 78 bytes of its own before its boxes.
                        let Some(inner) = entry.0.get(78..) else { continue };
                        let has = |what: &[u8; 4], test: fn(&[u8]) -> bool| boxes((inner, 0)).iter().any(|(n, b, _)| n == what && test(b.0));
                        // Three kinds of parameters stand before the pictures, or none and they come in between.
                        let new = match &kind {
                            b"hev1" if has(b"hvcC", |b| b.get(22).is_some_and(|n| *n >= 3)) => *b"hvc1",
                            b"avc3" if has(b"avcC", |b| b.get(5).is_some_and(|n| n & 31 > 0)) => *b"avc1",
                            _ => continue,
                        };
                        found.push((place as u64, new));
                    }
                }
                _ => {}
            }
        }
    }
    found
}
/// How many seconds the film lasts.
fn seconds(moov: &[u8]) -> Option<f64> {
    let all = boxes((moov, 0));
    let head = all.iter().find(|(name, ..)| name == b"mvhd")?.1 .0;
    let four = |at: usize| head.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    let (scale, length) = if head.first() == Some(&1) { (four(20)?, u64::from(four(24)?) << 32 | u64::from(four(28)?)) } else { (four(12)?, four(16)?.into()) };
    Some(length as f64 / f64::from(scale)).filter(|s| s.is_finite() && *s >= 1.)
}
fn from(url: &str, first: u64, last: Option<u64>) -> Result<(net::Response, u64)> {
    let mut r = net::follow(url, &format!("Accept: */*\r\nRange: bytes={first}-{}\r\n", last.map(|n| n.to_string()).unwrap_or_default()), false)?;
    let range = r.range().unwrap_or_default();
    let total = range.strip_prefix("bytes ").and_then(|r| r.split_once('/')).filter(|(part, _)| part.split('-').next() == Some(&first.to_string())).and_then(|(_, all)| all.parse().ok());
    match total {
        Some(total) if r.status == 206 => return Ok((r, total)),
        // Some give all of it, whatever they are asked for. What lies before is thrown away, if that is not too much.
        None if r.status == 200 && first <= SKIPPED => if let Some(total) = r.len() {
            if first < total && io::copy(&mut r.by_ref().take(first), &mut io::sink())? == first { return Ok((r, total)) }
        },
        _ => {}
    }
    Err("服务器不能从中间开始传".into())
}
const SKIPPED: u64 = 64 << 20;
fn look(url: &str) -> Result<Names> {
    let (mut r, length) = from(url, 0, None)?;
    let mut head = vec![];
    r.by_ref().take(PIECE as u64).read_to_end(&mut head)?;
    let done = |new, table: Option<(u64, Vec<u8>)>, place, seconds: Option<f64>| {
        let need = seconds.map_or(250_000, |s| (length as f64 / s) as u64).max(20_000);
        let names = Names { length, need, new, table: place, lines: Mutex::default(), kept: Mutex::default() };
        if !names.new.is_empty() {
            names.keep(0, head.clone());
            table.into_iter().for_each(|(at, t)| t.chunks(PIECE).enumerate().for_each(|(i, c)| names.keep(at + (i * PIECE) as u64, c.to_vec())));
            names.park(Line::new(r, head.len() as u64));
        }
        Ok(names)
    };
    let mut at = 0u64;
    for _ in 0..32 {
        // Whatever lies between is not read, however long it is.
        let near = match usize::try_from(at).ok().and_then(|i| head.get(i..i + 16)) {
            Some(b) => b.to_vec(),
            None if at + 16 <= length => {
                let mut b = vec![];
                from(url, at, Some(at + 15))?.0.take(16).read_to_end(&mut b)?;
                b
            }
            None => break,
        };
        if near.len() < 16 {
            break;
        }
        let size = match u32::from_be_bytes([near[0], near[1], near[2], near[3]]) {
            0 => length - at,
            1 => u64::from_be_bytes(near[8..].try_into().unwrap_or_default()),
            n => n.into(),
        };
        if size < 8 || !near[4..8].iter().all(|c| (32..127).contains(c)) {
            break;
        }
        if &near[4..8] == b"moov" {
            if size > TABLE {
                break;
            }
            let end = at + size;
            let table = match (usize::try_from(at), usize::try_from(end)) {
                (Ok(a), Ok(b)) if b <= head.len() => head[a..b].to_vec(),
                _ => {
                    let mut b = vec![];
                    from(url, at, Some(end - 1))?.0.take(size).read_to_end(&mut b)?;
                    b
                }
            };
            let new = boxes((&table, 0)).first().map(|(_, body, _)| names(body.0).into_iter().map(|(n, to)| (at + body.1 as u64 + n, to)).collect()).unwrap_or_default();
            // One as long as all that is kept has to go like the rest.
            let place = if size < 6 << 20 { (at, end) } else { (0, 0) };
            let seconds = boxes((&table, 0)).first().and_then(|(_, body, _)| seconds(body.0));
            return done(new, Some((at, table)).filter(|_| end > head.len() as u64 && place.1 > 0), place, seconds);
        }
        at += size;
    }
    done(vec![], None, (0, 0), None)
}

/// The file under the name Apple knows. Nothing if it has it already, or is no such file, unless `always`: a page
/// hears only what comes from its own address.
pub fn open(url: &str, always: bool) -> Result<Option<Film>> {
    if url.chars().any(char::is_control) || !SHOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|u| u == url) {
        return Err("没有插件在放这个视频".into());
    }
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(u, _)| u == url).map(|(_, n)| n.clone());
    let names = match known {
        Some(n) => n,
        None => {
            // A slow server may need another chance, and the player has not much patience with an error.
            let since = Instant::now();
            let n = loop {
                let mine = url.to_owned();
                match hurry(move || look(&mine)) {
                    Ok(n) => break Arc::new(n),
                    Err(e) if since.elapsed() > PATIENCE => return Err(e),
                    Err(e) if e.to_string().contains("HTTP 4") => return Err(e),
                    Err(_) => std::thread::sleep(Duration::from_millis(500)),
                }
            };
            let mut all = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
            all.push((url.into(), n.clone()));
            // Two: what plays and what comes next.
            if all.len() > 2 {
                all.remove(0);
            }
            n
        }
    };
    if names.new.is_empty() && !(always && names.length > 0) {
        return Ok(None);
    }
    Ok(Some(Film { url: url.into(), names, at: 0, line: None, race: Race::new(0) }))
}
pub struct Film {
    url: String,
    names: Arc<Names>,
    at: u64,
    line: Option<Line>,
    race: Race,
}
impl Drop for Film {
    fn drop(&mut self) {
        if let Some(line) = self.line.take() {
            self.names.park(line);
        }
    }
}
/// A line that breaks is opened again for so long.
const PATIENCE: Duration = Duration::from_secs(20);
impl Film {
    pub fn length(&self) -> u64 {
        self.names.length
    }
}
impl Read for Film {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.names.length || buf.is_empty() {
            return Ok(0);
        }
        let n = self.names.kept(self.at, buf);
        if n > 0 {
            rename(&mut buf[..n], self.at, &self.names.new);
            self.at += n as u64;
            return Ok(n);
        }
        let mut since = Instant::now();
        loop {
            // The reader may already be beyond the line of now, with what another one brought.
            if self.line.as_ref().is_none_or(|l| l.at < self.at) && self.race.others.iter().any(|o| o.line.at > o.began && o.line.at >= self.at) {
                self.line = self.race.first();
                self.race = Race::new(self.race.lost);
            }
            if self.line.as_ref().is_some_and(|l| self.at < l.at || self.at - l.at > AHEAD) {
                self.line.take().into_iter().for_each(|l| self.names.park(l));
            }
            if self.line.is_none() {
                self.line = self.names.line(self.at);
                self.race = Race::new(self.race.lost);
            }
            if self.line.is_none() {
                let (url, at) = (self.url.clone(), self.at);
                match hurry(move || from(&url, at, None)) {
                    Ok((body, _)) => self.line = Some(Line::new(body, self.at)),
                    Err(e) if since.elapsed() > PATIENCE => return Err(io::Error::other(e.to_string())),
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(700));
                        continue;
                    }
                }
            }
            if self.wait() {
                since = Instant::now();
            } else if since.elapsed() > PATIENCE {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            let n = self.names.kept(self.at, buf);
            if n > 0 {
                rename(&mut buf[..n], self.at, &self.names.new);
                self.at += n as u64;
                return Ok(n);
            }
        }
    }
}
impl Film {
    /// Waits a moment for the line, and for the one beside it. What comes is kept. Whether something came.
    fn wait(&mut self) -> bool {
        let Some(line) = self.line.as_mut() else { return false };
        let race = &mut self.race;
        let since = Instant::now();
        let part = line.parts.recv_timeout(Duration::from_millis(if race.others.is_empty() { 200 } else { 30 }));
        race.waited += since.elapsed();
        let ended = part == Err(mpsc::RecvTimeoutError::Disconnected);
        let mut came = false;
        if let Ok(piece) = part {
            came = true;
            race.came += piece.len() as u64;
            let at = line.at;
            line.at += piece.len() as u64;
            self.names.keep(at, piece);
        }
        let (at, met) = (self.at, line.at);
        race.asked.retain(|a| match a.try_recv() {
            Ok(new) => {
                race.others.push(Rival { began: new.at, line: new, since: Instant::now(), met });
                false
            }
            Err(e) => e == mpsc::TryRecvError::Empty,
        });
        for other in &mut race.others {
            while let Ok(piece) = other.line.parts.try_recv() {
                came = true;
                let at = other.line.at;
                other.line.at += piece.len() as u64;
                self.names.keep(at, piece);
            }
        }
        if ended || race.others.iter().any(|o| o.is_better(line)) {
            self.line = race.first();
            *race = Race::new(race.lost);
            if self.line.is_none() { std::thread::sleep(Duration::from_millis(200)) }
            return came;
        }
        let before = race.others.len();
        race.others.retain(|o| o.since.elapsed() < SLOW * 2);
        if race.others.len() < before {
            race.lost += (before - race.others.len()) as u32;
            (race.waited, race.came) = (Duration::ZERO, 0);
        } else if race.is_slow(self.names.need) {
            while race.asked.len() + race.others.len() < RIVALS {
                let (tx, asked) = mpsc::channel();
                let (url, at) = (self.url.clone(), at.max(met));
                race.asked.push(asked);
                std::thread::spawn(move || {
                    if let Ok((body, _)) = from(&url, at, None) { _ = tx.send(Line::new(body, at)) }
                });
            }
        } else if race.waited > SLOW * 8 {
            // It counts how fast it is now.
            *race = Race::new(0);
        }
        came
    }
}
impl Seek for Film {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.names.length.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        if at != self.at {
            // The line stays: this may be near enough, or was a look at the end.
            self.at = at;
        }
        Ok(at)
    }
}
/// A name may lie across the end of what was read.
fn rename(buf: &mut [u8], at: u64, new: &[(u64, [u8; 4])]) {
    for (place, name) in new {
        for (i, c) in name.iter().enumerate() {
            if let Some(b) = (place + i as u64).checked_sub(at).and_then(|n| usize::try_from(n).ok()).and_then(|n| buf.get_mut(n)) {
                *b = *c;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn piece(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], name, body].concat()
    }
    fn table(kind: &[u8; 4], arrays: u8) -> Vec<u8> {
        let mut config = vec![0; 23];
        config[22] = arrays;
        let entry = piece(kind, &[vec![0; 78], piece(b"hvcC", &config)].concat());
        let stsd = piece(b"stsd", &[vec![0, 0, 0, 0, 0, 0, 0, 1], entry].concat());
        // The same letters elsewhere are no name.
        let inner = piece(b"minf", &piece(b"stbl", &[piece(b"free", b"hev1"), stsd].concat()));
        piece(b"trak", &piece(b"mdia", &inner))
    }
    #[test]
    fn only_the_name_of_the_pictures_changes() {
        let t = table(b"hev1", 4);
        let new = names(&t);
        assert_eq!(new.len(), 1);
        assert_eq!(&t[new[0].0 as usize..][..4], b"hev1");
        assert!(new[0].0 as usize > t.windows(4).position(|w| w == b"stsd").unwrap());
        assert!(names(&table(b"hvc1", 4)).is_empty() && names(&table(b"hev1", 0)).is_empty() && names(b"").is_empty());
        for cut in 0..t.len() {
            names(&t[..cut]);
        }
        // In pieces of any size it comes out the same.
        let mut whole = t.clone();
        rename(&mut whole, 0, &new);
        for size in 1..9 {
            let mut parts = t.clone();
            parts.chunks_mut(size).enumerate().for_each(|(i, c)| rename(c, (i * size) as u64, &new));
            assert_eq!(parts, whole);
        }
        assert_eq!(names(&whole), []);
        assert_eq!(whole.iter().zip(&t).filter(|(a, b)| a != b).count(), 2);
    }
    #[test]
    fn a_line_that_hangs_is_not_waited_for() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let asked = Arc::new(AtomicU32::new(0));
        let n = asked.clone();
        let since = Instant::now();
        let answer = hurry(move || {
            if n.fetch_add(1, Ordering::Relaxed) == 0 { std::thread::sleep(Duration::from_secs(12)) }
            Ok(7)
        });
        assert!(answer.unwrap() == 7 && since.elapsed() < Duration::from_secs(6) && asked.load(Ordering::Relaxed) == 2);
        assert!(hurry::<()>(|| Err("no".into())).is_err());
    }
    /// Sends so much, then rests for so long.
    struct Trickle(usize, u64, usize);
    impl Read for Trickle {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(self.1));
            let n = self.0.min(buf.len()).min(self.2);
            self.2 -= n;
            buf[..n].fill(1);
            Ok(n)
        }
    }
    fn film(length: u64, need: u64, line: Line) -> Film {
        let names = Names { length, need, new: vec![], table: (0, 0), lines: Mutex::default(), kept: Mutex::default() };
        Film { url: "http://127.0.0.1:1/".into(), names: Arc::new(names), at: 0, line: Some(line), race: Race::new(0) }
    }
    #[test]
    fn a_line_that_crawls_is_overtaken() {
        // 30 KB a second for a film of 500: it is not dead, but nobody can watch that.
        let mut f = film(1 << 20, 500_000, Line::new(Trickle(3000, 100, 1 << 20), 0));
        let (tx, asked) = mpsc::channel();
        f.race.asked.push(asked);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            _ = tx.send(Line::new(Trickle(PIECE, 20, (1 << 20) - 9000), 9000));
        });
        let (since, mut all) = (Instant::now(), vec![]);
        f.read_to_end(&mut all).unwrap();
        assert!(all.len() == 1 << 20 && all.iter().all(|b| *b == 1));
        assert!(since.elapsed() < Duration::from_secs(4), "{:?}", since.elapsed());
        // One that is slow for a slow film stays.
        let mut f = film(60_000, 20_000, Line::new(Trickle(3000, 100, 60_000), 0));
        all.clear();
        f.read_to_end(&mut all).unwrap();
        assert!(all.len() == 60_000 && f.race.asked.is_empty() && f.race.others.is_empty() && f.race.lost == 0);
    }
    #[test]
    fn a_film_tells_how_long_it_lasts() {
        let mut head = vec![0; 100];
        (head[14], head[15], head[18], head[19]) = (3, 232, 39, 16);
        assert_eq!(seconds(&piece(b"mvhd", &head)), Some(10.));
        head[0] = 1;
        (head[22], head[23], head[30], head[31]) = (3, 232, 78, 32);
        assert_eq!(seconds(&piece(b"mvhd", &head)), Some(20.));
        assert!(seconds(b"").is_none() && seconds(&piece(b"mvhd", &[0; 100])).is_none() && seconds(&piece(b"mvhd", &[0; 9])).is_none());
    }
    #[test]
    fn fetches_only_what_a_plugin_shows() {
        assert!(open("https://127.0.0.1/secret.mp4", false).is_err());
        assert!(open("https://127.0.0.1/secret.mp4", true).is_err());
    }
    #[test]
    fn a_server_that_knows_no_parts_is_played_too() {
        use io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/film.mp4", server.local_addr().unwrap());
        // The table is at the end, as many encoders leave it.
        let data: Vec<u8> = (0..700_000).map(|n| (n % 251) as u8).collect();
        let whole = [piece(b"ftyp", b"isom"), piece(b"mdat", &data), piece(b"moov", &table(b"hvc1", 4))].concat();
        let body = whole.clone();
        std::thread::spawn(move || for stream in server.incoming() {
            let (mut stream, body) = (stream.unwrap(), body.clone());
            std::thread::spawn(move || {
                BufReader::new(&stream).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty()).count();
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(&body);
            });
        });
        shown(&url);
        let mut film = open(&url, true).unwrap().unwrap();
        let mut all = vec![];
        film.read_to_end(&mut all).unwrap();
        assert!(all == whole && film.length() == whole.len() as u64);
        film.seek(SeekFrom::Start(600_000)).unwrap();
        all.clear();
        film.read_to_end(&mut all).unwrap();
        assert!(all == whole[600_000..]);
    }
    /// Real files from the internet.
    #[test]
    #[ignore]
    fn relabels_a_real_film() {
        let url = "https://test-videos.co.uk/vids/bigbuckbunny/mp4/h265/1080/Big_Buck_Bunny_1080_10s_5MB.mp4";
        shown(url);
        let mut f = open(url, false).unwrap().unwrap();
        let mut all = vec![];
        f.read_to_end(&mut all).unwrap();
        assert_eq!(all.len() as u64, f.length());
        assert!(all.windows(4).any(|w| w == b"hvc1") && !all[..20000].windows(4).any(|w| w == b"hev1"));
        f.seek(SeekFrom::Start(456)).unwrap();
        let mut four = [0; 6];
        f.read_exact(&mut four).unwrap();
        assert_eq!(&four, &all[456..462]);
        // The front is still there and the end needs a line, but going back to the front does not.
        f.seek(SeekFrom::End(-9)).unwrap();
        let mut end = vec![];
        f.read_to_end(&mut end).unwrap();
        assert_eq!(end, all[all.len() - 9..]);
        let since = Instant::now();
        let mut again = open(url, false).unwrap().unwrap();
        again.read_exact(&mut end).unwrap();
        assert!(end == all[..9] && since.elapsed() < Duration::from_millis(50));
        let plain = url.replace("h265", "h264");
        shown(&plain);
        assert!(open(&plain, false).unwrap().is_none());
        assert!(open(&plain, true).unwrap().is_some());
    }
}
