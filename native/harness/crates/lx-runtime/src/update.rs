//! A new version of the player in place of this one. What there is stands in a list with a signature: it may come
//! from anybody's mirror, only the key of the releases makes it count. The list names length and checksum of
//! every package. The old files are kept until the new version has run for a while.
use crate::{process, store, zip, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

const KEY: &str = "MIIBojANBgkqhkiG9w0BAQEFAAOCAY8AMIIBigKCAYEA86Gg5Cboo5mPf2DkC+FK7X8itkVcxFYSL8NAqcyAkp8/yj1qUdummPfzbtmbPGKQkMCXJeHz+CVqB+QtUPkMQLF52XDxK1muHL4YPrfzhTOAxSfu+2ULZrVU9WEUZeRKBXsc+owvmcDDv0yZJhL3Am2JXKKF3IVMVUDbIcwRW29oDNoJ+4dlnAPig+Auii5p3fcRwKcuOuS4QS+kxNCvRolg+hHcKkHUiuoHfuNURGN3+eGasVZiFYHzvkvyaQaKhOn2NklqRd/YDS6A8Cs/kgPL2m1UH9SSdSEBW3Iyh/2Rs2oQ5UiD9w/Yujv5jnGr33cMNUlVZRMrU7h6Heu6rE7QOEty3KvoP+EEmywSxoFCvzoyJGOBCf+5zSa8nxjCO6eeTCbqVqTpI0xu5bp260iEA8JwX+vz8mY2THszWwl/s/FFbMlWVfFDi4RSy/YGA8QHYNu1/DI3lU/sEKn0IrUscpLm1j2WtRbe6dPQ29Y9u1pqoWO8LmjAwfcXPYVxAgMBAAE=";
/// Before the hash in every signature: PKCS#1 v1.5 with SHA-256.
const SHA256: [u8; 19] = [0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20];
/// Unpacked it is about thirty.
const MOST: u64 = 400 << 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Package {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct News {
    pub release: u32,
    pub title: String,
    pub date: String,
    pub notes: String,
    pub page: String,
    pub files: BTreeMap<String, Package>,
}
/// The list as it travels: the text is signed as it stands.
#[derive(Deserialize)]
struct Letter {
    data: String,
    signature: String,
}

/// What a letter says, if it is from us.
pub fn read(raw: &[u8]) -> Result<News> {
    let key = std::env::var("LX_UPDATE_KEY").unwrap_or_else(|_| KEY.into());
    open(raw, &key)
}
fn open(raw: &[u8], key: &str) -> Result<News> {
    use rsa::{pkcs8::DecodePublicKey, Pkcs1v15Sign, RsaPublicKey};
    use sha2::{Digest, Sha256};
    let letter: Letter = serde_json::from_slice(raw).map_err(|_| "更新信息的格式不对")?;
    let key = RsaPublicKey::from_public_key_der(&STANDARD.decode(key)?).map_err(|_| "校验更新用的公钥无效")?;
    let how = Pkcs1v15Sign { hash_len: Some(32), prefix: SHA256.as_slice().into() };
    let signature = STANDARD.decode(letter.signature)?;
    key.verify(how, &Sha256::digest(letter.data.as_bytes()), &signature).map_err(|_| "更新信息的签名不对，没有采用")?;
    Ok(serde_json::from_str(&letter.data)?)
}

/// What the package for this device is called. None where somebody else puts the player in place.
pub fn kind() -> Option<&'static str> {
    if ASIDE.load(Ordering::Acquire) || std::env::var_os("LX_DOCKER").is_some() {
        return None;
    }
    if cfg!(target_os = "android") {
        return Some("android");
    }
    if cfg!(all(windows, target_arch = "x86_64")) {
        return Some("windows-x64");
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return bundle().map(|_| "macos-arm64");
    }
    None
}
/// How the user puts a new version in place, where the player cannot.
pub fn by_hand() -> &'static str {
    if std::env::var_os("LX_DOCKER").is_some() {
        "下载新的镜像，放到 docker-compose.yml 旁边，在那里依次运行：\ndocker load -i 镜像文件名\ndocker compose up -d\n歌单和设置会保留"
    } else if cfg!(target_os = "ios") {
        "下载新的 .ipa，用原来的签名工具和苹果账号签名，直接覆盖安装，不要先删掉旧的。歌单和设置会保留"
    } else if cfg!(target_os = "linux") {
        "取最新的代码重新编译，再替换原来的程序。歌单和设置会保留"
    } else {
        "下载新的安装包，退出播放器后替换原来的程序。歌单和设置会保留"
    }
}
static ASIDE: AtomicBool = AtomicBool::new(false);
/// This process only serves another program, while the player itself may run too. It leaves updates to that one.
pub fn aside() {
    ASIDE.store(true, Ordering::Release);
}
/// The app this program lies in.
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}
pub fn folder() -> Result<PathBuf> {
    let folder = store::path()?.with_file_name("update");
    fs::create_dir_all(&folder)?;
    Ok(folder)
}
/// The file of Android stays under a name the app knows.
pub fn part() -> Result<PathBuf> {
    Ok(folder()?.join(if cfg!(target_os = "android") { "LX-Music.apk" } else { "package.part" }))
}
/// Beside the program, so that moving it there is only another name.
fn stage() -> Result<PathBuf> {
    let beside = match bundle() {
        Some(app) => app,
        None => std::env::current_exe()?,
    };
    Ok(beside.parent().ok_or("找不到程序的文件夹")?.join(".lx-update"))
}

/// Which version waits, and what of an old one is still here.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    ready: Option<News>,
    old: Vec<PathBuf>,
    /// Why the last one could not be put in place.
    error: String,
}
fn notes() -> Notes {
    folder().ok().and_then(|f| serde_json::from_slice(&fs::read(f.join("state.json")).ok()?).ok()).unwrap_or_default()
}
fn keep(notes: &Notes) -> Result<()> {
    let file = folder()?.join("state.json");
    let new = file.with_extension("new");
    fs::write(&new, serde_json::to_vec(notes)?)?;
    fs::rename(new, file)?;
    Ok(())
}
/// The version that was made ready before, and what went wrong with the last one.
pub fn waiting(now: u32) -> (Option<News>, String) {
    let mut notes = notes();
    let error = std::mem::take(&mut notes.error);
    let there = if cfg!(target_os = "android") { part().is_ok_and(|p| p.is_file()) } else { stage().is_ok_and(|s| s.is_dir()) };
    let ready = notes.ready.take().filter(|n| n.release > now && there);
    if ready.is_none() {
        forget();
    } else if !error.is_empty() {
        let _ = keep(&Notes { ready: ready.clone(), old: notes.old, error: String::new() });
    }
    (ready, error)
}
/// Nothing waits any more.
pub fn forget() {
    let mut notes = notes();
    (notes.ready, notes.error) = (None, String::new());
    let _ = keep(&notes);
    if let Ok(stage) = stage().map_err(drop).and_then(|s| if cfg!(target_os = "android") { Err(()) } else { Ok(s) }) {
        let _ = fs::remove_dir_all(stage);
    }
    if let Ok(part) = part() {
        let _ = fs::remove_file(part);
    }
}
/// Once this version has run for a while the one before it goes.
pub fn tidy() {
    let mut notes = notes();
    notes.old.retain(|old| {
        let gone = if old.is_dir() { fs::remove_dir_all(old) } else { fs::remove_file(old) };
        gone.is_err() && old.exists()
    });
    let _ = keep(&notes);
}

/// Unpacks the package beside the program and lets the new one start once, without doing anything.
pub fn prepare(news: &News) -> Result<()> {
    let part = part()?;
    if !cfg!(target_os = "android") {
        let stage = stage()?;
        let _ = fs::remove_dir_all(&stage);
        fs::create_dir_all(&stage).map_err(|e| format!("程序的文件夹不能写入：{e}。可以把播放器移到自己的文件夹里，或者手动更新"))?;
        let done = unpack(&part, &stage).and_then(|_| try_out(&inside(&stage)?));
        if let Err(e) = done {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
        let _ = fs::remove_file(&part);
    }
    let mut notes = notes();
    notes.ready = Some(news.clone());
    keep(&notes)
}
fn unpack(from: &Path, to: &Path) -> Result<()> {
    if cfg!(target_os = "macos") {
        // An archive that keeps what may run, links and the signature.
        let done = Command::new("/usr/bin/tar").arg("-xzf").arg(from).arg("-C").arg(to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        return if done.success() { Ok(()) } else { Err("无法解开更新".into()) };
    }
    zip::each(File::open(from)?, MOST, &mut |name, folder, content, _| {
        let path = to.join(name);
        if folder {
            fs::create_dir_all(path)?;
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        io::copy(content, &mut File::create(path)?)?;
        Ok(())
    })
    .map_err(|e| format!("无法解开更新：{e}").into())
}
const EXE: &str = "lx-harness.exe";
/// The new program below the folder: for macOS the app, else the one file with the usual name.
fn inside(stage: &Path) -> Result<PathBuf> {
    let list = |dir: &Path| -> Vec<PathBuf> { fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()).collect() };
    let found = if cfg!(target_os = "macos") {
        list(stage).into_iter().find(|p| p.extension().is_some_and(|e| e == "app"))
    } else {
        [stage.to_path_buf()].into_iter().chain(list(stage)).map(|d| d.join(EXE)).find(|p| p.is_file())
    };
    found.ok_or_else(|| "更新包里没有播放器".into())
}
/// The program of an app has the name of the one that runs.
fn program(app: &Path) -> Result<PathBuf> {
    if app.extension().is_some_and(|e| e == "app") {
        let exe = std::env::current_exe()?;
        return Ok(app.join("Contents/MacOS").join(exe.file_name().ok_or("找不到程序")?));
    }
    Ok(app.to_path_buf())
}
/// A system too old for it, or one that forbids it, shows now.
fn try_out(new: &Path) -> Result<()> {
    let mut cmd = Command::new(program(new)?);
    process::hide_window(&mut cmd);
    let mut child = cmd.arg("--help").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("新版本无法启动：{e}"))?;
    let began = Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => return Err(format!("新版本无法在这个系统上运行（{status}）").into()),
            // The first start of a new program is checked by the system, which takes a while.
            None if began.elapsed() > Duration::from_secs(60) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("新版本没有反应".into());
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Files that take the place of others: all of them or none. What was there is called `.old` then.
fn exchange(pairs: &[(PathBuf, PathBuf)]) -> Result<Vec<PathBuf>> {
    let mut done: Vec<(&Path, &Path, Option<PathBuf>)> = Vec::new();
    let mut run = || -> io::Result<()> {
        for (new, place) in pairs {
            if let Some(dir) = place.parent() {
                fs::create_dir_all(dir)?;
            }
            let mut old = None;
            if place.exists() {
                let name = place.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // One from before may still run, and what somebody else called so is not ours.
                let free = (0..20).map(|i| place.with_file_name(if i == 0 { format!("{name}.old") } else { format!("{name}.old{i}") })).find(|p| !p.exists());
                let free = free.ok_or(io::ErrorKind::AlreadyExists)?;
                fs::rename(place, &free)?;
                old = Some(free);
            }
            done.push((new, place, old));
            fs::rename(new, place)?;
        }
        Ok(())
    };
    let result = run();
    if let Err(e) = result {
        for (new, place, old) in done.into_iter().rev() {
            if !new.exists() {
                let _ = fs::rename(place, new);
            }
            if let Some(old) = old {
                let _ = fs::rename(old, place);
            }
        }
        return Err(format!("无法替换原来的文件：{e}").into());
    }
    Ok(done.into_iter().filter_map(|d| d.2).collect())
}
fn files(dir: &Path, all: &mut Vec<PathBuf>) -> io::Result<()> {
    for f in fs::read_dir(dir)? {
        let path = f?.path();
        if path.is_dir() { files(&path, all)? } else { all.push(path) }
    }
    Ok(())
}
/// Puts the version that waits in the place of this one, which may go on until it ends.
fn exchange_all() -> Result<PathBuf> {
    let stage = stage()?;
    let new = inside(&stage)?;
    let (mut pairs, place) = match bundle() {
        Some(app) => (vec![(new, app.clone())], app),
        None => {
            let exe = std::env::current_exe()?;
            let (from, to) = (new.parent().ok_or("更新包里没有播放器")?, exe.parent().ok_or("找不到程序的文件夹")?);
            let mut all = Vec::new();
            files(from, &mut all)?;
            let pairs = all.into_iter().filter(|f| *f != new).filter_map(|f| Some((f.clone(), to.join(f.strip_prefix(from).ok()?)))).collect::<Vec<_>>();
            // The program itself comes last, under the name it has here.
            (pairs.into_iter().chain([(new.clone(), exe.clone())]).collect(), exe)
        }
    };
    // Our own settings are never part of a package.
    pairs.retain(|p| !p.1.components().any(|c| c.as_os_str() == "plugins"));
    let old = exchange(&pairs)?;
    let mut notes = notes();
    notes.old.extend(old);
    (notes.ready, notes.error) = (None, String::new());
    keep(&notes)?;
    let _ = fs::remove_dir_all(stage);
    Ok(place)
}

/// Whether what waits is put in place when the player ends, and whether it starts again then.
static AT_END: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);
static DONE: Mutex<bool> = Mutex::new(false);
pub fn at_end(on: bool) {
    AT_END.store(on, Ordering::Release);
}
/// The user wants it now. Whoever runs the player ends it.
pub fn now() {
    AGAIN.store(true, Ordering::Release);
    crate::pulse::wake();
}
pub fn wanted() -> bool {
    AGAIN.load(Ordering::Acquire)
}
/// The player has ended, everything is written. `args` for the next start.
pub fn finish(args: &[String]) -> std::result::Result<(), String> {
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if *done || !wanted() && !AT_END.load(Ordering::Acquire) || cfg!(target_os = "android") || notes().ready.is_none() {
        return Ok(());
    }
    *done = true;
    let result = exchange_all().map_err(|e| e.to_string());
    if let Err(e) = &result {
        let _ = keep(&Notes { error: e.clone(), ..notes() });
    }
    if wanted() {
        // The old one comes back if the new one could not take its place.
        let place = result.as_ref().ok().cloned().or_else(|| bundle().or_else(|| std::env::current_exe().ok())).ok_or("找不到程序")?;
        start(&place, args).map_err(|e| e.to_string())?;
    }
    result.map(drop)
}
fn start(place: &Path, args: &[String]) -> Result<()> {
    let args = [vec!["--after".to_owned(), std::process::id().to_string()], args.to_vec()].concat();
    let headless = args.iter().any(|a| a == "--headless");
    let mut cmd = if place.extension().is_some_and(|e| e == "app") && !headless {
        let mut cmd = Command::new("/usr/bin/open");
        cmd.arg("-n").arg(place).arg("--args");
        cmd
    } else {
        Command::new(program(place)?)
    };
    if headless {
        process::hide_window(&mut cmd);
    }
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}
/// The one before this has to be gone: it has the port, the window and the files.
pub fn after(process: u32) {
    let began = Instant::now();
    while runs(process) && began.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
}
#[cfg(windows)]
fn runs(process: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    unsafe {
        let there = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
        if there.is_null() {
            return false;
        }
        let still = WaitForSingleObject(there, 0) == WAIT_TIMEOUT;
        CloseHandle(there);
        still
    }
}
#[cfg(not(windows))]
fn runs(process: u32) -> bool {
    Command::new("kill").args(["-0", &process.to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_letters_count() {
        use rsa::{pkcs8::EncodePublicKey, Pkcs1v15Sign, RsaPrivateKey};
        use sha2::{Digest, Sha256};
        assert!(rsa::pkcs8::DecodePublicKey::from_public_key_der(&STANDARD.decode(KEY).unwrap()).is_ok_and(|k: rsa::RsaPublicKey| rsa::traits::PublicKeyParts::size(&k) == 384));
        let private = RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 1024).unwrap();
        let public = STANDARD.encode(private.to_public_key().to_public_key_der().unwrap().as_bytes());
        let data = r#"{"release":7,"title":"预览版 7","files":{"windows-x64":{"url":"https://a.example/x.zip","size":3,"sha256":"ab"}}}"#;
        let how = || Pkcs1v15Sign { hash_len: Some(32), prefix: SHA256.as_slice().into() };
        let signature = STANDARD.encode(private.sign(how(), &Sha256::digest(data.as_bytes())).unwrap());
        let letter = |data: &str| serde_json::to_vec(&serde_json::json!({ "format": 1, "data": data, "signature": signature })).unwrap();
        let news = open(&letter(data), &public).unwrap();
        assert_eq!((news.release, news.files["windows-x64"].size), (7, 3));
        assert!(open(&letter(&data.replace("a.example", "b.example")), &public).unwrap_err().to_string().contains("签名"));
        assert!(open(&letter(data), KEY).is_err(), "the key of somebody else");
        assert!(open(b"<html>", &public).is_err() && open(b"{}", &public).is_err());
    }

    #[test]
    fn all_files_change_or_none() {
        let dir = std::env::temp_dir().join(format!("lx-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("new")).unwrap();
        let at = |name: &str| dir.join(name);
        for (name, text) in [("a", "old a"), ("b", "old b"), ("new/a", "new a"), ("new/b", "new b"), ("new/c", "new c")] {
            fs::write(at(name), text).unwrap();
        }
        let pair = |name: &str| (at(&format!("new/{name}")), at(name));
        assert!(exchange(&[pair("a"), pair("c"), pair("none")]).is_err());
        assert_eq!((fs::read(at("a")).unwrap(), fs::read(at("new/a")).unwrap(), at("c").exists()), (b"old a".to_vec(), b"new a".to_vec(), false));
        let old = exchange(&[pair("a"), pair("b"), (at("new/c"), at("in/c"))]).unwrap();
        assert_eq!(old, [at("a.old"), at("b.old")]);
        assert_eq!((fs::read(at("b")).unwrap(), fs::read(at("b.old")).unwrap(), fs::read(at("in/c")).unwrap()), (b"new b".to_vec(), b"old b".to_vec(), b"new c".to_vec()));
        fs::remove_dir_all(dir).unwrap();
    }
}
