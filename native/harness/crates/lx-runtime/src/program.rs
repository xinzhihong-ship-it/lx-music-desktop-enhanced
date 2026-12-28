//! Programs on this computer that a plugin works with, once the user allowed it: lines go to them and come back.
use crate::{process, Result};
use serde_json::{json, Value};
use std::{
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

type Tell = Arc<dyn Fn(Value) + Send + Sync>;
/// Longer lines end the reading.
const LINE: u64 = 4 * 1024 * 1024;
/// Where a pipe is put into the arguments.
const PIPE: &str = "$pipe";

/// What the user agrees to when a plugin wants to run programs: these programs, for this script and no other.
/// A program that came with the plugin is part of it, so another one in its place is asked about again.
pub fn seal(programs: &[String], code: &[u8], home: &std::path::Path) -> String {
    use sha2::{Digest, Sha256};
    let mut all = Sha256::new();
    all.update(serde_json::to_vec(programs).unwrap_or_default());
    all.update([0]);
    all.update(code);
    for path in programs.iter().filter_map(|name| brought(name, home)) {
        let mut one = Sha256::new();
        if std::fs::File::open(path).and_then(|mut f| std::io::copy(&mut f, &mut one)).is_ok() {
            all.update([1]);
            all.update(one.finalize());
        }
    }
    all.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
/// `folder/name` is a program in the folder of the plugins.
pub fn brought(name: &str, home: &std::path::Path) -> Option<std::path::PathBuf> {
    let clean = name.replace('\\', "/");
    if std::path::Path::new(name).is_absolute() || !clean.contains('/') || clean.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return None;
    }
    let path = home.join(&clean);
    Some(if cfg!(windows) && path.extension().is_none() { path.with_extension("exe") } else { path })
}

/// `mpv` is looked for in the usual places, `folder/name` in the folder of the plugins, anything else is a whole path.
fn find(name: &str, home: &Path) -> Result<PathBuf> {
    let given = Path::new(name);
    let file = |p: PathBuf| if cfg!(windows) && p.extension().is_none() { p.with_extension("exe") } else { p };
    if given.is_absolute() {
        let path = file(given.to_owned());
        return if path.is_file() { Ok(path) } else { Err(format!("找不到程序：{name}").into()) };
    }
    let clean = name.replace('\\', "/");
    if clean.contains('/') {
        let path = brought(name, home).ok_or("程序的路径写得不对")?;
        return if path.is_file() { Ok(path) } else { Err(format!("找不到程序：{}", path.display()).into()) };
    }
    if clean == "mpv" {
        return crate::mpv::executable();
    }
    let path = crate::mpv::usual_places().into_iter().map(|dir| file(dir.join(&clean))).find(|p| p.is_file());
    path.ok_or_else(|| format!("没有找到程序「{name}」，请先安装，或在清单里写完整路径").into())
}

struct Address {
    path: PathBuf,
    #[cfg(unix)]
    folder: PathBuf,
}
impl Address {
    fn new() -> Result<Self> {
        let name = format!("lx-plugin-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos());
        #[cfg(windows)]
        return Ok(Self { path: PathBuf::from(format!(r"\\.\pipe\{name}")) });
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let folder = std::env::temp_dir().join(name);
            std::fs::DirBuilder::new().mode(0o700).create(&folder)?;
            Ok(Self { path: folder.join("ipc"), folder })
        }
    }
    fn connect(&self) -> std::io::Result<crate::mpv::Wire> {
        #[cfg(windows)]
        return std::fs::OpenOptions::new().read(true).write(true).open(&self.path);
        #[cfg(unix)]
        crate::mpv::Wire::connect(&self.path)
    }
}
#[cfg(unix)]
impl Drop for Address {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_dir(&self.folder);
    }
}

pub struct Program {
    child: Arc<Mutex<Child>>,
    send: mpsc::Sender<Vec<u8>>,
    #[cfg(windows)]
    _job: process::Job,
    #[cfg(unix)]
    guard: Option<process::Guard>,
}
impl Drop for Program {
    fn drop(&mut self) {
        #[cfg(unix)]
        drop(self.guard.take());
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
        let _ = child.wait();
    }
}
/// Hands on what comes line by line.
fn read(from: impl Read + Send + 'static, name: &'static str, tell: Tell) {
    std::thread::spawn(move || {
        let mut from = std::io::BufReader::new(from);
        loop {
            let mut line = Vec::new();
            match (&mut from).take(LINE).read_until(b'\n', &mut line) {
                Ok(n) if n > 0 && (n as u64) < LINE => tell(json!({ "from": name, "line": String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']) })),
                _ => break,
            }
        }
    });
}
impl Program {
    /// `tell` hears `{ from, line }`, at the end `{ exit }` with the number the program gave.
    pub fn start(name: &str, args: &[String], home: &Path, tell: Tell) -> Result<Self> {
        let path = find(name, home)?;
        // Scripts of the command line read their arguments in ways nobody can foresee.
        if path.extension().is_some_and(|e| ["bat", "cmd"].iter().any(|b| e.eq_ignore_ascii_case(b))) {
            return Err("不能运行批处理文件，请写真正的程序".into());
        }
        let address = if args.iter().any(|a| a.contains(PIPE)) { Some(Address::new()?) } else { None };
        let mut cmd = Command::new(&path);
        process::hide_window(&mut cmd);
        cmd.args(args.iter().map(|a| match &address {
            Some(at) => a.replace(PIPE, &at.path.to_string_lossy()),
            None => a.clone(),
        }));
        // One that is to draw into our window would rather have its own on Wayland.
        #[cfg(target_os = "linux")]
        if crate::film::is_lent(args) {
            cmd.env_remove("WAYLAND_DISPLAY");
        }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("无法启动「{name}」：{e}"))?;
        #[cfg(windows)]
        let job = match process::Job::attach(&child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        #[cfg(unix)]
        let guard = Some(process::Guard::watch(&child, address.as_ref().map(|a| a.folder.as_path())));
        let (input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        if let Some(from) = output {
            read(from, "output", tell.clone());
        }
        if let Some(from) = errors {
            read(from, "error", tell.clone());
        }
        let child = Arc::new(Mutex::new(child));
        let (send, texts) = mpsc::channel::<Vec<u8>>();
        let (watched, told) = (child.clone(), tell.clone());
        std::thread::spawn(move || {
            let mut to: Box<dyn Write> = match address {
                None => match input {
                    Some(input) => Box::new(input),
                    None => return,
                },
                Some(address) => {
                    // Right after the computer was switched on a program may need long. One that has ended is not waited for.
                    let end = Instant::now() + Duration::from_secs(60);
                    let wire = loop {
                        if let Ok(wire) = address.connect() {
                            break wire;
                        }
                        if Instant::now() > end || !matches!(watched.lock().unwrap_or_else(|e| e.into_inner()).try_wait(), Ok(None)) {
                            return told(json!({ "from": "error", "line": "程序没有打开管道" }));
                        }
                        std::thread::sleep(Duration::from_millis(30));
                    };
                    if let Ok(reader) = wire.try_clone() {
                        std::thread::spawn(move || {
                            // The address goes away with the last who uses it.
                            let _address = address;
                            crate::mpv::read_lines(reader, |line| {
                                told(json!({ "from": "line", "line": String::from_utf8_lossy(line).trim_end_matches('\r') }));
                                true
                            });
                        });
                    }
                    Box::new(wire)
                }
            };
            for text in texts {
                if to.write_all(&text).and_then(|()| to.flush()).is_err() {
                    break;
                }
            }
        });
        let watched = Arc::downgrade(&child);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(100));
            // Nobody waits for one that was stopped.
            let Some(child) = watched.upgrade() else { return };
            let ended = child.lock().unwrap_or_else(|e| e.into_inner()).try_wait();
            match ended {
                Ok(None) => {}
                Ok(Some(status)) => return tell(json!({ "exit": status.code() })),
                Err(_) => return tell(json!({ "exit": null })),
            }
        });
        Ok(Self {
            child,
            send,
            #[cfg(windows)]
            _job: job,
            #[cfg(unix)]
            guard,
        })
    }
    pub fn write(&self, text: &str) {
        let _ = self.send.send(text.as_bytes().to_vec());
    }
}

#[test]
fn talks_with_a_program() {
    let (send, heard) = mpsc::channel();
    let (name, args) = if cfg!(windows) { ("sort", vec![]) } else { ("cat", vec![]) };
    let place = if cfg!(windows) { format!("{}\\System32\\sort.exe", std::env::var("SystemRoot").unwrap()) } else { name.to_owned() };
    let program = Program::start(&place, &args, Path::new("."), Arc::new(move |v| _ = send.send(v))).unwrap();
    program.write("two\none\n");
    if cfg!(unix) {
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)).unwrap()["line"], "two");
    }
    drop(program);
    for bad in ["no-such-program-here", "../mpv", "a//b"] {
        assert!(Program::start(bad, &[], Path::new("."), Arc::new(|_| ())).is_err(), "{bad}");
    }
    let home = std::env::temp_dir().join(format!("lx-seal-{}", std::process::id()));
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let of = |name: &str, code: &[u8]| seal(&[name.into()], code, &home);
    assert_ne!(of("a", b"x"), of("b", b"x"));
    assert_ne!(of("a", b"x"), of("a", b"y"));
    // One that came with the plugin was changed.
    let name = if cfg!(windows) { "bin/own.exe" } else { "bin/own" };
    std::fs::write(home.join(name), "one").unwrap();
    let before = of("bin/own", b"x");
    std::fs::write(home.join(name), "two").unwrap();
    assert_ne!(before, of("bin/own", b"x"));
    std::fs::remove_dir_all(&home).unwrap();
}
