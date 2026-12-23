//! Fetches MPV for people who have none: one release of the project itself, whose sizes and
//! checksums are written down here, unpacked into the folder with the player's own data. Nothing
//! else on the computer changes, and nobody can name another place to fetch from.
use crate::{net, process, store, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

const RELEASE: &str = "https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-";
const STOPPED: &str = "已取消安装";
/// Several times what the largest of them takes.
const MOST: u64 = 600 << 20;

#[derive(Clone)]
struct Package {
    url: String,
    bytes: u64,
    sum: String,
}

/// What fits this computer, if there is something.
fn package() -> Option<Package> {
    // For tests: address, length and checksum of another one.
    if let Ok(given) = std::env::var("LX_MPV_PACKAGE") {
        let mut parts = given.split('|');
        return Some(Package { url: parts.next()?.into(), bytes: parts.next()?.parse().ok()?, sum: parts.next()?.into() });
    }
    let (name, bytes, sum) = known(std::env::consts::OS, std::env::consts::ARCH, *SYSTEM.get_or_init(system))?;
    Some(Package { url: format!("{RELEASE}{name}.zip"), bytes, sum: sum.into() })
}
fn known(os: &str, arch: &str, system: u32) -> Option<(&'static str, u64, &'static str)> {
    Some(match (os, arch, system) {
        ("windows", "x86_64", _) => ("x86_64-pc-windows-msvc", 28_696_222, "8dd69cbab079086765fa5d873c09513b2834b85d146c1301718a757e8c0595ef"),
        ("windows", "aarch64", _) => ("aarch64-pc-windows-msvc", 26_137_532, "8e7d12a532dea783d891ee97eeee2c3c052be71e5644abad6dffb615396c035d"),
        ("macos", "aarch64", 27..) => ("macos-27-arm", 47_876_256, "87c7af5d908eb85217899b57d9a24cc9f5316daa93bb6b4a494a34cea25330b7"),
        ("macos", "aarch64", 26) => ("macos-26-arm", 48_315_731, "81bffbda01d69eec566ee3f576a2d0089447ba4b21dece3954f08109d5435ce1"),
        ("macos", "aarch64", 15..) => ("macos-15-arm", 48_835_385, "be1b8d2445e6880860869c080b8710dee189721f1fa4689840db6a2c10d7be69"),
        ("macos", "x86_64", 15..) => ("macos-15-intel", 53_343_668, "2d2f34350ff844b6014c35f21ca142937275e19c0c673150a8564fcd2f3bfa14"),
        _ => return None,
    })
}
static SYSTEM: OnceLock<u32> = OnceLock::new();
/// The first number of the version of macOS.
fn system() -> u32 {
    #[cfg(target_os = "macos")]
    unsafe {
        let (mut text, mut size) = ([0u8; 32], 32usize);
        if libc::sysctlbyname(c"kern.osproductversion".as_ptr(), text.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) == 0 {
            return std::str::from_utf8(&text).ok().and_then(|t| t.split(['.', '\0']).next()?.parse().ok()).unwrap_or(0);
        }
    }
    0
}

/// Megabytes to fetch, or nothing if there is no package for this computer.
pub fn size() -> Option<u32> {
    // A program named from outside is looked at alone, another one would not be used.
    package().filter(|_| std::env::var_os("LX_MPV_PATH").is_none()).map(|p| (p.bytes as f64 / 1e6).ceil() as u32)
}
/// How to get it where there is no package.
pub fn by_hand() -> &'static str {
    if cfg!(target_os = "macos") {
        return "brew install mpv";
    }
    static FOUND: OnceLock<&'static str> = OnceLock::new();
    FOUND.get_or_init(|| {
        let tools = [("apt", "sudo apt install mpv"), ("dnf", "sudo dnf install mpv"), ("pacman", "sudo pacman -S mpv"), ("zypper", "sudo zypper install mpv"), ("apk", "sudo apk add mpv")];
        tools.iter().find(|(name, _)| ["/usr/bin", "/sbin", "/bin"].iter().any(|dir| Path::new(dir).join(name).is_file())).map_or("", |(_, line)| line)
    })
}

fn folder() -> Result<PathBuf> {
    Ok(store::path()?.with_file_name("mpv"))
}
fn inside(folder: &Path) -> PathBuf {
    folder.join(if cfg!(target_os = "macos") { "mpv.app/Contents/MacOS/mpv" } else if cfg!(windows) { "mpv.exe" } else { "mpv" })
}
/// The one fetched before.
pub(super) fn program() -> Option<PathBuf> {
    folder().ok().map(|f| inside(&f)).filter(|p| p.is_file())
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Stage {
    #[default]
    Fetching,
    /// The connection broke.
    Again,
    Unpacking,
    Trying,
}
#[derive(Clone, Default)]
pub struct State {
    pub running: bool,
    pub stage: Stage,
    pub percent: u8,
    /// Bytes, and bytes a second.
    pub done: u64,
    pub total: u64,
    pub speed: u64,
    /// Why the last try failed.
    pub error: String,
}
struct Job {
    state: State,
    /// How it ended, until somebody asked.
    end: Option<std::result::Result<(), String>>,
    /// When it was there, for a last word about it.
    ready: Option<Instant>,
    /// When the speed was measured, and how much there was then.
    told: Option<(Instant, u64)>,
}
static JOB: Mutex<Job> = Mutex::new(Job { state: State { running: false, stage: Stage::Fetching, percent: 0, done: 0, total: 0, speed: 0, error: String::new() }, end: None, ready: None, told: None });
static STOP: AtomicBool = AtomicBool::new(false);
fn job() -> std::sync::MutexGuard<'static, Job> {
    JOB.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn state() -> State {
    job().state.clone()
}
/// How it ended, once.
pub fn ended() -> Option<std::result::Result<(), String>> {
    job().end.take()
}
pub fn stop() {
    STOP.store(true, Ordering::Release);
    let mut now = job();
    if !now.state.running {
        now.state.error.clear();
    }
}
/// It was finished a moment ago.
pub fn just_ready() -> bool {
    job().ready.is_some_and(|t| t.elapsed() < Duration::from_secs(6))
}
fn go_on() -> Result<()> {
    if STOP.load(Ordering::Acquire) { Err(STOPPED.into()) } else { Ok(()) }
}
fn tell(stage: Stage, percent: u8) {
    let state = &mut job().state;
    (state.stage, state.percent) = (stage, percent);
}
fn arrived(done: u64, total: u64) {
    let mut job = job();
    let job = &mut *job;
    let state = &mut job.state;
    (state.stage, state.percent, state.done, state.total) = (Stage::Fetching, (done * 100 / total.max(1)) as u8, done, total);
    match job.told {
        Some((when, before)) if before <= done => {
            let passed = when.elapsed().as_secs_f64();
            if passed < 0.5 {
                return;
            }
            let fresh = ((done - before) as f64 / passed) as u64;
            state.speed = if state.speed == 0 { fresh } else { (state.speed * 2 + fresh) / 3 };
        }
        _ => state.speed = 0,
    }
    job.told = Some((Instant::now(), done));
}
/// Begins, unless it runs already.
pub fn start() -> Result<()> {
    let package = package().ok_or("这个系统没有可以自动安装的 MPV")?;
    let mut now = job();
    if now.state.running {
        return Ok(());
    }
    STOP.store(false, Ordering::Release);
    now.state = State { running: true, ..Default::default() };
    (now.end, now.ready, now.told) = (None, None, None);
    let started = std::thread::Builder::new().name("lx-mpv-install".into()).spawn(move || {
        let result = std::panic::catch_unwind(|| install(&package)).unwrap_or_else(|_| Err("安装 MPV 时出错".into())).map_err(|e| e.to_string());
        super::forget();
        let mut now = job();
        // Stopping on purpose is no failure.
        let error = result.as_ref().err().filter(|e| *e != STOPPED).cloned().unwrap_or_default();
        now.state = State { error, ..Default::default() };
        now.ready = result.is_ok().then(Instant::now);
        now.end = Some(result);
    });
    if let Err(e) = started {
        now.state.running = false;
        return Err(e.into());
    }
    Ok(())
}

fn install(package: &Package) -> Result<()> {
    let home = folder()?;
    let (part, fresh) = (home.with_file_name(format!("mpv-{}.part", &package.sum[..8.min(package.sum.len())])), home.with_file_name("mpv.new"));
    let fetched = fetch(package, &part);
    if fetched.as_ref().is_err_and(|e| e.to_string() == STOPPED) {
        let _ = fs::remove_file(&part);
    }
    fetched?;
    let done = unpack(&part, &fresh).and_then(|_| {
        tell(Stage::Trying, 100);
        try_out(&inside(&fresh))?;
        go_on()?;
        settle(&fresh, &home)
    });
    // The package is right, so a second try could not do better with it.
    let _ = fs::remove_file(&part);
    let _ = fs::remove_dir_all(&fresh);
    done
}

/// Everything up to the checksum. What arrived stays for the next try.
fn fetch(package: &Package, to: &Path) -> Result<()> {
    let mut failures = 0;
    loop {
        let before = fs::metadata(to).map_or(0, |m| m.len());
        let got = more(package, to, before);
        go_on()?;
        match got {
            Ok(()) if sum(to)? == package.sum => return Ok(()),
            // Not what was expected. What was kept from an earlier try may be at fault, once.
            Ok(()) => {
                fs::remove_file(to)?;
                if before == 0 || failures > 2 {
                    return Err("下载的 MPV 和官方的校验值不一致，没有安装".into());
                }
                failures += 1;
            }
            Err(e) => {
                let kept = fs::metadata(to).map_or(0, |m| m.len());
                failures = if kept > before + (1 << 20) { 1 } else { failures + 1 };
                // Nothing at all came: the server is out of reach, which waiting rarely changes.
                if failures > if kept == 0 { 1 } else { 3 } {
                    return Err(match e.downcast_ref::<io::Error>() {
                        Some(e) if e.kind() == io::ErrorKind::StorageFull => "磁盘空间不足，无法安装 MPV".into(),
                        _ => format!("无法从 GitHub 下载 MPV：{e}。可以在「连接与备份」里设置代理后重试，会从中断的地方继续"),
                    }.into());
                }
                tell(Stage::Again, (kept * 100 / package.bytes.max(1)) as u8);
                job().told = None;
                for _ in 0..failures * 8 {
                    std::thread::sleep(Duration::from_millis(100));
                    go_on()?;
                }
            }
        }
    }
}
fn more(package: &Package, to: &Path, mut have: u64) -> Result<()> {
    if have == package.bytes {
        return Ok(());
    }
    if have > package.bytes {
        have = 0;
    }
    // Only a package named for a test may come without encryption.
    let plain = package.url.starts_with("http://127.0.0.1:");
    let head = format!("User-Agent: LX-Music\r\n{}", if have > 0 { format!("Range: bytes={have}-\r\n") } else { String::new() });
    let mut url = package.url.clone();
    let mut answer = None;
    for _ in 0..5 {
        go_on()?;
        let r = net::request_ex(&url, "GET", &head, &[], plain)?;
        match (r.status, r.header("location")) {
            (301 | 302 | 303 | 307 | 308, Some(next)) if next.starts_with("https://") || plain && next.starts_with("http://127.0.0.1:") => url = next,
            _ => {
                answer = Some(r);
                break;
            }
        }
    }
    let mut answer = answer.ok_or("转到其他地址的次数过多")?;
    match answer.status {
        206 if answer.range().is_some_and(|r| r.starts_with(&format!("bytes {have}-"))) => {}
        200 => have = 0,
        status => return Err(format!("服务器返回 HTTP {status}").into()),
    }
    let mut file = fs::OpenOptions::new().create(true).write(true).truncate(false).open(to)?;
    file.set_len(have)?;
    file.seek(SeekFrom::Start(have))?;
    let mut buffer = vec![0; 128 << 10];
    loop {
        go_on()?;
        arrived(have, package.bytes);
        match answer.read(&mut buffer)? {
            0 => break,
            n => {
                have += n as u64;
                if have > package.bytes {
                    drop(file);
                    fs::remove_file(to)?;
                    return Err("文件比预期的大".into());
                }
                file.write_all(&buffer[..n])?;
            }
        }
    }
    file.sync_all()?;
    if have < package.bytes { Err("连接中断".into()) } else { Ok(()) }
}
fn sum(file: &Path) -> Result<String> {
    let (mut file, mut hash, mut buffer) = (File::open(file)?, Sha256::new(), vec![0; 256 << 10]);
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(process::hex(&hash.finalize())),
            n => hash.update(&buffer[..n]),
        }
    }
}

fn unpack(from: &Path, to: &Path) -> Result<()> {
    tell(Stage::Unpacking, 100);
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to)?;
    unzip(File::open(from)?, to).map_err(|e| format!("无法解开 MPV：{e}"))?;
    // The one for macOS has an archive inside, which keeps what may run and the signature.
    let inner = to.join("mpv.tar.gz");
    if inner.is_file() {
        let done = Command::new("/usr/bin/tar").arg("-xzf").arg(&inner).arg("-C").arg(to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        if !done.success() {
            return Err("无法解开 MPV".into());
        }
        fs::remove_file(inner)?;
    }
    go_on()
}
fn unzip(mut from: impl Read + Seek, to: &Path) -> Result<()> {
    const BAD: &str = "压缩包已损坏";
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
        let name = std::str::from_utf8(list.get(at + 46..at + 46 + name).ok_or(BAD)?)?;
        at += 46 + name.len() + extra + note;
        let path = Path::new(name);
        if name.contains(['\\', ':', '\0']) || !path.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(BAD.into());
        }
        let path = to.join(path);
        if name.ends_with('/') {
            fs::create_dir_all(path)?;
            continue;
        }
        all += full;
        if all > MOST {
            return Err("内容过大".into());
        }
        let mut head = [0; 30];
        from.seek(SeekFrom::Start(place))?;
        from.read_exact(&mut head)?;
        if !head.starts_with(b"PK\x03\x04") {
            return Err(BAD.into());
        }
        from.seek(SeekFrom::Current((two(&head, 26) + two(&head, 28)) as i64))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let packed = (&mut from).take(packed);
        let mut content: Box<dyn Read + '_> = match way {
            0 => Box::new(packed),
            8 => Box::new(flate2::read::DeflateDecoder::new(packed)),
            _ => return Err("不支持这种压缩方式".into()),
        };
        // One byte more than announced shows that there is more.
        if io::copy(&mut (&mut content).take(full + 1), &mut File::create(path)?)? != full {
            return Err(BAD.into());
        }
        go_on()?;
    }
    Ok(())
}

/// It starts here and says who it is. A system too old for it, or one that forbids it, shows now.
fn try_out(program: &Path) -> Result<()> {
    let mut cmd = Command::new(program);
    process::hide_window(&mut cmd);
    let mut child = cmd.args(["--no-config", "--version"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("装好的 MPV 无法启动：{e}"))?;
    let began = Instant::now();
    // The first start of a new program is checked by the system, which takes a while.
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if began.elapsed() > Duration::from_secs(60) || STOP.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            go_on()?;
            return Err("装好的 MPV 没有反应".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut text = String::new();
    child.stdout.take().ok_or("装好的 MPV 没有反应")?.take(4096).read_to_string(&mut text)?;
    if !status.success() || !text.starts_with("mpv") {
        return Err(format!("装好的 MPV 无法在这个系统上运行（{status}）").into());
    }
    Ok(())
}
/// Puts it where the player looks. A virus scanner may still hold the new files.
fn settle(fresh: &Path, home: &Path) -> Result<()> {
    if home.exists() {
        fs::remove_dir_all(home)?;
    }
    let mut tries = 0;
    loop {
        match fs::rename(fresh, home) {
            Ok(()) => return Ok(()),
            Err(e) if tries == 20 => return Err(format!("无法保存 MPV：{e}").into()),
            Err(_) => tries += 1,
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// name, method, content as stored, length when unpacked
    fn zip(files: &[(&str, u16, &[u8], usize)]) -> Vec<u8> {
        let (mut all, mut list) = (vec![], vec![]);
        for (name, way, data, full) in files {
            let place = all.len() as u32;
            let mut common = vec![];
            common.extend(20u16.to_le_bytes());
            common.extend(0u16.to_le_bytes());
            common.extend(way.to_le_bytes());
            common.extend([0; 8]);
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((*full as u32).to_le_bytes());
            common.extend((name.len() as u16).to_le_bytes());
            common.extend(0u16.to_le_bytes());
            all.extend(b"PK\x03\x04");
            all.extend(&common);
            all.extend(name.as_bytes());
            all.extend(*data);
            list.extend(b"PK\x01\x02\x14\x00");
            list.extend(&common);
            list.extend([0; 10]);
            list.extend(place.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let start = all.len() as u32;
        all.extend(&list);
        all.extend(b"PK\x05\x06\0\0\0\0");
        all.extend([(files.len() as u16).to_le_bytes(); 2].concat());
        all.extend((list.len() as u32).to_le_bytes());
        all.extend(start.to_le_bytes());
        all.extend(b"\x02\0ok");
        all
    }

    #[test]
    fn archives_stay_in_their_folder() {
        let dir = std::env::temp_dir().join(format!("lx-unzip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut deflate = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
        deflate.write_all(&[7; 5000]).unwrap();
        let packed = deflate.finish().unwrap();
        unzip(Cursor::new(zip(&[("a.txt", 0, b"hello", 5), ("in/", 0, b"", 0), ("in/b.bin", 8, &packed, 5000)])), &dir).unwrap();
        assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(dir.join("in/b.bin")).unwrap(), [7; 5000]);
        for bad in ["../x", "/x", "C:/x", "a\\..\\x", "a/../../x"] {
            assert!(unzip(Cursor::new(zip(&[(bad, 0, b"x", 1)])), &dir).is_err(), "{bad}");
        }
        assert!(unzip(Cursor::new(zip(&[("c", 8, &packed, 4000)])), &dir).is_err(), "longer than announced");
        assert!(unzip(Cursor::new(zip(&[("c", 8, &packed, 6000)])), &dir).is_err(), "shorter than announced");
        assert!(unzip(Cursor::new(b"nothing of the kind".to_vec()), &dir).is_err());
        assert!(unzip(Cursor::new(vec![]), &dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_system_gets_its_own() {
        let name = |os, arch, system| known(os, arch, system).map(|k| k.0);
        assert_eq!(name("macos", "aarch64", 27), Some("macos-27-arm"));
        assert_eq!(name("macos", "aarch64", 28), Some("macos-27-arm"));
        assert_eq!(name("macos", "aarch64", 26), Some("macos-26-arm"));
        assert_eq!(name("macos", "aarch64", 15), Some("macos-15-arm"));
        assert_eq!(name("macos", "aarch64", 14), None);
        assert_eq!(name("macos", "x86_64", 26), Some("macos-15-intel"));
        assert_eq!(name("windows", "x86_64", 0), Some("x86_64-pc-windows-msvc"));
        assert_eq!(name("linux", "x86_64", 0), None);
    }
}
