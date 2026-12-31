use crate::{process, video::{Screen, Stream}, Result};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

pub mod install;

#[cfg(windows)]
pub(crate) type Wire = std::fs::File;
#[cfg(unix)]
pub(crate) type Wire = std::os::unix::net::UnixStream;

/// What the user adds to every start of MPV.
#[derive(Clone, Default, PartialEq)]
pub struct Extras {
    pub path: String,
    pub args: Vec<String>,
    pub pure: bool,
    pub exclusive: bool,
    pub rate: u32,
}
static EXTRAS: std::sync::Mutex<Option<Extras>> = std::sync::Mutex::new(None);
pub fn set_extras(new: Extras) {
    *EXTRAS.lock().unwrap_or_else(|e| e.into_inner()) = Some(new);
    forget();
}
/// Looks for the program again at the next question.
fn forget() {
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
pub(crate) fn extras() -> Extras {
    EXTRAS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}
impl Extras {
    fn line(&self) -> Vec<String> {
        let mut all = vec![];
        if self.pure {
            all.push("--replaygain=no".to_string());
        }
        if self.exclusive {
            all.push("--audio-exclusive=yes".into());
        }
        if self.rate > 0 {
            all.push(format!("--audio-samplerate={}", self.rate));
        }
        all.extend(self.args.iter().cloned());
        all
    }
}
/// Arguments about sound and buffers. Others could run scripts, write files or cut the connection
/// to this program, and they arrive from web pages and AI assistants too.
const ALLOWED: [&str; 50] = [
    "ad", "ad-lavc-ac3drc", "ad-lavc-downmix", "ad-lavc-threads", "ad-queue-enable", "ad-queue-max-bytes", "ad-queue-max-samples", "ad-queue-max-secs",
    "alsa-ignore-chmap", "alsa-mixer-device", "alsa-mixer-name", "alsa-non-interleaved", "alsa-periods", "alsa-resample", "ao",
    "audio-buffer", "audio-channels", "audio-client-name", "audio-delay", "audio-device", "audio-exclusive", "audio-fallback-to-null", "audio-format",
    "audio-normalize-downmix", "audio-pitch-correction", "audio-resample-cutoff", "audio-resample-filter-size", "audio-resample-linear",
    "audio-resample-phase-shift", "audio-samplerate", "audio-spdif", "audio-stream-silence", "audio-swresample-o", "audio-wait-open",
    "cache", "cache-pause", "cache-pause-initial", "cache-pause-wait", "cache-secs", "coreaudio-change-physical-format", "gapless-audio",
    "pulse-allow-suspended", "pulse-buffer", "pulse-latency-hacks", "replaygain", "replaygain-clip", "replaygain-fallback", "replaygain-preamp",
    "volume-max", "wasapi-exclusive-buffer",
];
/// Outputs that lead to a loudspeaker, not into a file.
const OUTPUTS: [&str; 14] = ["wasapi", "openal", "sdl", "alsa", "pulse", "pipewire", "jack", "sndio", "oss", "coreaudio", "coreaudio_exclusive", "avfoundation", "audiounit", "null"];
/// The arguments without blanks and empty ones, or why one is refused.
pub fn check_args(args: &[String]) -> std::result::Result<Vec<String>, String> {
    let mut all = vec![];
    for arg in args.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
        let bare = arg.strip_prefix("--").ok_or_else(|| format!("「{arg}」要以 -- 开头，每行一个"))?;
        let (name, value) = bare.split_once('=').unwrap_or((bare, ""));
        let known = |n: &str| ALLOWED.contains(&n);
        if !known(name) && !name.strip_prefix("no-").is_some_and(known) {
            return Err(format!("不支持「--{name}」，只能使用声音输出和缓冲相关的参数"));
        }
        if name == "ao" && !value.split(',').all(|v| v.is_empty() || OUTPUTS.contains(&v)) {
            return Err(format!("不支持「{value}」这种声音输出"));
        }
        if arg.chars().any(char::is_control) || arg.len() > 300 || all.len() >= 40 {
            return Err("MPV 参数过长".into());
        }
        all.push(arg.to_string());
    }
    Ok(all)
}
/// Whether this names an MPV on this computer. Empty for the usual one.
pub fn check_path(path: &str) -> std::result::Result<(), String> {
    let at = Path::new(path);
    if path.is_empty() || at.is_absolute() && at.is_file() && at.file_stem().is_some_and(|n| n.eq_ignore_ascii_case("mpv")) {
        return Ok(());
    }
    Err("请选择 mpv 程序本身".into())
}

static SEEN: std::sync::Mutex<Option<(Instant, bool)>> = std::sync::Mutex::new(None);
/// There is an MPV to play with. Looks again every few seconds, it may be installed meanwhile.
pub fn installed() -> bool {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    match *seen {
        Some((at, answer)) if at.elapsed() < Duration::from_secs(3) => answer,
        _ => {
            let answer = executable().is_ok();
            *seen = Some((Instant::now(), answer));
            answer
        }
    }
}
/// What to tell who wants to see a video while there is none.
pub fn unseen() -> String {
    match (install::size(), install::by_hand()) {
        (Some(_), _) => "看视频需要 MPV，先只播放声音。可以在设置的「播放」里下载安装，装好后自动显示画面".into(),
        (None, "") => "看视频需要 MPV，先只播放声音。安装 mpv 后自动显示画面".into(),
        (None, line) => format!("看视频需要 MPV，先只播放声音。在终端运行 {line}，装好后自动显示画面"),
    }
}
/// Why the MPV engine cannot play, and what to do about it.
pub fn missing() -> String {
    let chosen = extras().path;
    if !chosen.is_empty() {
        return format!("找不到设置中的 MPV：{chosen}。先用内置引擎播放");
    }
    if install::size().is_some() {
        return "没有找到 MPV，先用内置引擎播放。可以在设置的「播放」里下载安装，装好后会自动换过来".into();
    }
    match install::by_hand() {
        "" => "没有找到 MPV，先用内置引擎播放。安装 mpv 后会自动换过来".into(),
        line => format!("没有找到 MPV，先用内置引擎播放。在终端运行 {line}，装好后会自动换过来"),
    }
}
pub(crate) fn executable() -> Result<PathBuf> {
    let chosen = extras().path;
    if !chosen.is_empty() {
        check_path(&chosen).map_err(|_| format!("找不到设置中的 MPV：{chosen}"))?;
        return Ok(chosen.into());
    }
    if let Some(path) = std::env::var_os("LX_MPV_PATH") {
        let path = PathBuf::from(path);
        if path.is_absolute() && path.is_file() {
            return Ok(path);
        }
        return Err("LX_MPV_PATH 指向的 MPV 程序不存在".into());
    }
    let dir = std::env::current_exe()?
        .parent()
        .ok_or("无法找到播放器目录")?
        .to_owned();
    let name = if cfg!(windows) { "mpv.exe" } else { "mpv" };
    for path in [dir.join("bin").join(name), dir.join(name)] {
        if path.is_file() {
            return Ok(path);
        }
    }
    usual_places().into_iter().map(|dir| dir.join(name)).find(|p| p.is_file()).or_else(install::program).ok_or_else(|| "没有找到 MPV，可以在设置的「播放」里安装".into())
}

/// Where people and package managers put it.
pub(crate) fn usual_places() -> Vec<PathBuf> {
    let below = |name: &str, dirs: &[&str]| -> Vec<PathBuf> { std::env::var_os(name).map(|root| dirs.iter().map(|d| Path::new(&root).join(d)).collect()).unwrap_or_default() };
    let path: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).filter(|d| d.is_absolute()).collect()).unwrap_or_default();
    #[cfg(windows)]
    {
        let mut all = below("USERPROFILE", &["scoop/apps/mpv/current", "scoop/apps/mpv-git/current"]);
        all.extend(below("ProgramData", &["chocolatey/lib/mpvio.install/tools", "chocolatey/lib/mpvio.portable/tools", "scoop/apps/mpv/current"]));
        all.extend(below("LOCALAPPDATA", &["Programs/mpv", "Microsoft/WinGet/Links"]));
        all.extend(below("ProgramFiles", &["mpv", "MPV Player"]));
        // Programs that only start another one, which would outlive them.
        let stands_in = |d: &Path| { let d = d.to_string_lossy().to_lowercase().replace('/', "\\"); d.trim_end_matches('\\').ends_with("scoop\\shims") || d.trim_end_matches('\\').ends_with("chocolatey\\bin") };
        all.extend(path.into_iter().filter(|d| !stands_in(d)));
        all
    }
    #[cfg(unix)]
    {
        // Programs that are started from the desktop do not get the folders of Homebrew in their PATH.
        let mut all = path;
        all.extend(["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin", "/snap/bin", "/Applications/mpv.app/Contents/MacOS"].map(PathBuf::from));
        all.extend(below("HOME", &["Applications/mpv.app/Contents/MacOS"]));
        all
    }
}

pub(crate) fn read_events(reader: Wire, tx: mpsc::Sender<Value>) {
    read_lines(reader, |line| serde_json::from_slice(line).map_or(true, |value| tx.send(value).is_ok()));
}
// A blocking read on a cloned synchronous Windows pipe also blocks the writer.
pub(crate) fn read_lines(mut reader: Wire, mut take: impl FnMut(&[u8]) -> bool) {
    let mut buf = [0u8; 8192];
    let mut pending = Vec::new();
    loop {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::Pipes::PeekNamedPipe;
            let mut ready = 0;
            let null = std::ptr::null_mut();
            if unsafe {
                PeekNamedPipe(
                    reader.as_raw_handle(),
                    null,
                    0,
                    null.cast(),
                    &mut ready,
                    null.cast(),
                )
            } == 0
            {
                break;
            }
            if ready == 0 {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
        }
        let Ok(n) = reader.read(&mut buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' {
                if !take(&pending) {
                    return;
                }
                pending.clear();
            } else if pending.len() < 1024 * 1024 {
                pending.push(b);
            } else {
                return;
            }
        }
    }
}
pub(crate) struct Process {
    #[cfg(windows)]
    job: Option<process::Job>,
    #[cfg(unix)]
    guard: Option<process::Guard>,
    child: Child,
    #[cfg(unix)]
    folder: PathBuf,
}
impl Process {
    pub(crate) fn ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        #[cfg(unix)]
        drop(self.guard.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(self.folder.join("ipc"));
            let _ = std::fs::remove_dir(&self.folder);
        }
    }
}

/// Starts an MPV of our own that waits, with `own` arguments, and connects to it.
pub(crate) fn launch_with(own: Vec<String>, volume: u8, speed: u16) -> Result<(Process, Wire)> {
    // An older MPV, like the 0.35 of Debian 12, ends at once over an option it does not know. It is told the
    // rest then. The one that was old stays so until another one is installed.
    static OLD: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mpv = executable()?;
    let old = || OLD.lock().unwrap_or_else(|e| e.into_inner());
    if old().as_ref() != Some(&mpv) {
        match launch(&mpv, &own, volume, speed, false)? {
            Some(done) => return Ok(done),
            None => *old() = Some(mpv.clone()),
        }
    }
    launch(&mpv, &own, volume, speed, true)?.ok_or_else(|| "MPV 启动失败，请检查播放器版本".into())
}
const NEWER: [&str; 2] = ["--media-controls=no", "--profile=fast"];
/// MPV takes the third power of its volume, the other engines the volume as it is. This makes it as loud as they are.
pub(crate) fn volume(percent: f64) -> f64 {
    (percent.clamp(0., 100.) / 100.).cbrt() * 100.
}
/// Nothing if it ended by itself.
fn launch(mpv: &Path, own: &[String], volume: u8, speed: u16, old: bool) -> Result<Option<(Process, Wire)>> {
    let mut cmd = Command::new(mpv);
    let uid = format!(
        "lx-mpv-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    );
    #[cfg(windows)]
    let address = {
        process::hide_window(&mut cmd);
        PathBuf::from(format!(r"\\.\pipe\{uid}"))
    };
    #[cfg(unix)]
    let folder = {
        use std::os::unix::fs::DirBuilderExt;
        let folder = std::env::temp_dir().join(uid);
        std::fs::DirBuilder::new().mode(0o700).create(&folder)?;
        folder
    };
    #[cfg(unix)]
    let address = folder.join("ipc");
    #[cfg(debug_assertions)]
    if std::env::var_os("LX_TEST_MPV_NULL").is_some() {
        cmd.arg("--ao=null");
    }
    // It would rather have a window of its own there than draw into ours.
    #[cfg(target_os = "linux")]
    if own.iter().any(|a| a.starts_with("--wid=")) {
        cmd.env_remove("WAYLAND_DISPLAY");
    }
    let fits = |a: &&str| !old || !NEWER.contains(a);
    cmd.args([
        "--player-operation-mode=cplayer",
        "--force-window=no",
        "--keep-open=no",
        "--no-config",
        "--idle=yes",
        "--input-media-keys=no",
        "--media-controls=no",
        "--no-terminal",
        "--no-load-scripts",
        "--no-ytdl",
        "--audio-display=no",
        "--load-unsafe-playlists=no",
        "--no-resume-playback",
        "--cache-on-disk=no",
        "--pause",
    ].iter().filter(|a| fits(a)))
    .args(own.iter().map(String::as_str).filter(fits))
    .arg(format!("--input-ipc-server={}", address.display()))
    .arg(format!("--volume={:.3}", self::volume(volume as f64)))
    .arg(format!("--speed={}", speed as f32 / 100.))
    .args(extras().line())
    // Addresses outside this network only.
    .args(crate::net::proxy_for("mpv.example").map(|p| format!("--http-proxy=http://{p}")))
    .env("no_proxy", "127.0.0.1,localhost")
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    let mut process = Process {
        child: cmd.spawn().map_err(|e| format!("无法启动 MPV: {e}"))?,
        #[cfg(unix)]
        folder,
        #[cfg(unix)]
        guard: None,
        #[cfg(windows)]
        job: None,
    };
    #[cfg(unix)]
    {
        process.guard = Some(process::Guard::watch(&process.child, Some(&process.folder)));
    }
    #[cfg(windows)]
    {
        process.job = Some(process::Job::attach(&process.child)?);
    }
    let started = Instant::now();
    let writer = loop {
        #[cfg(windows)]
        let attempt = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&address);
        #[cfg(unix)]
        let attempt = Wire::connect(&address);
        if let Ok(wire) = attempt {
            break wire;
        }
        if process.child.try_wait()?.is_some() {
            return Ok(None);
        }
        // The first start after the computer was switched on takes long on an old disk, or while the program is looked through for viruses.
        if started.elapsed() > Duration::from_secs(15) {
            return Err("MPV 启动失败，请检查播放器版本".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    Ok(Some((process, writer)))
}
/// What to play.
pub(super) enum Input<'a> {
    Sound(&'a Path),
    Online(&'a str),
    Picture(&'a Stream, Screen),
}
pub(super) struct Session {
    process: Process,
    writer: Wire,
    events: Receiver<Value>,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub loaded: bool,
    pub ended: bool,
    /// Width and height of the picture.
    pub size: (u32, u32),
    /// Second to go to once the file is open.
    want: Option<f64>,
    /// The picture is decoded.
    shown: Option<bool>,
    started: Instant,
}
impl Session {
    /// Starts at second `from`.
    pub fn open(input: Input, from: f64, volume: u8, speed: u16, device: &str) -> Result<Self> {
        let filename = match &input {
            Input::Sound(path) => path.canonicalize()?.into_os_string().into_string().map_err(|_| "文件名含有无法识别的字符")?,
            Input::Picture(stream, _) => stream.picture.clone(),
            Input::Online(url) => url.to_string(),
        };
        let own: Vec<String> = match &input {
            Input::Sound(_) => vec!["--no-video".into()],
            Input::Online(_) => vec!["--no-video".into(), "--demuxer-max-bytes=4MiB".into(), "--demuxer-max-back-bytes=1MiB".into()],
            Input::Picture(_, screen) => {
                // The window belongs to the shell, which also gets the mouse and the keys.
                let mut args = ["--vid=no", "--profile=fast", "--hwdec=auto-safe", "--osd-level=0", "--osc=no", "--input-default-bindings=no",
                    "--input-builtin-bindings=no", "--input-vo-keyboard=no", "--input-cursor=no", "--cursor-autohide=no", "--hr-seek=yes",
                    // Enough for a slow minute without filling the memory.
                    "--demuxer-max-bytes=48MiB", "--demuxer-max-back-bytes=12MiB", "--network-timeout=20"]
                    .map(String::from)
                    .to_vec();
                args.push(match screen {
                    Screen::Window(window) => format!("--wid={window}"),
                    Screen::Nowhere => "--vo=null".into(),
                });
                args
            }
        };
        let (process, writer) = launch_with(own, volume, speed)?;
        let started = Instant::now();
        let reader = writer.try_clone()?;
        let (tx, events) = mpsc::channel();
        std::thread::spawn(move || read_events(reader, tx));
        let mut session = Self {
            process,
            writer,
            events,
            position: 0.,
            duration: 0.,
            paused: false,
            loaded: false,
            ended: false,
            size: (0, 0),
            shown: None,
            want: None,
            started,
        };
        for (i, key) in ["time-pos", "duration", "pause", "dwidth", "dheight"].iter().enumerate() {
            session.send(json!(["observe_property", i, key]))?;
        }
        if !device.is_empty() {
            session.device(device)?;
        }
        if let Input::Picture(stream, _) = &input {
            session.shown = Some(false);
            session.show(crate::video::wanted())?;
            // Not on the command line, which other programs can read.
            for (name, value) in crate::bili::media_headers(&stream.picture).iter().flat_map(|h| h.lines()).filter_map(|l| l.split_once(": ")) {
                match name {
                    "User-Agent" => session.send(json!(["set_property", "user-agent", value]))?,
                    "Referer" => session.send(json!(["set_property", "referrer", value]))?,
                    _ => {}
                }
            }
            if let Some(sound) = &stream.sound {
                session.send(json!(["set_property", "audio-files", [sound]]))?;
            }
        }
        if from > 0. {
            session.position = from;
            session.send(json!(["set_property", "start", from.to_string()]))?;
        }
        session.send(json!(["loadfile", filename, "replace"]))?;
        session.pause(false)?;
        Ok(session)
    }
    pub fn send(&mut self, cmd: Value) -> Result<()> {
        self.writer
            .write_all(format!("{}\n", json!({"command":cmd})).as_bytes())?;
        Ok(())
    }
    /// Equalizer and pitch rule of the sound effects.
    pub fn sound(&mut self, config: &crate::sound::Config) -> Result<()> {
        let filters = if extras().pure { String::new() } else { config.mpv() };
        self.send(json!(["set_property", "af", filters]))?;
        self.send(json!(["set_property", "audio-pitch-correction", config.keep]))
    }
    pub fn show(&mut self, on: bool) -> Result<()> {
        if self.shown.is_some_and(|old| old != on) {
            self.shown = Some(on);
            self.send(json!(["set_property", "vid", if on { "auto" } else { "no" }]))?;
        }
        Ok(())
    }
    pub fn seek(&mut self, to: f64) -> Result<()> {
        self.position = to;
        if !self.loaded {
            self.want = Some(to);
            return Ok(());
        }
        self.send(json!(["seek", to, "absolute+exact"]))
    }
    pub fn pause(&mut self, paused: bool) -> Result<()> {
        self.send(json!(["set_property", "pause", paused]))?;
        self.paused = paused;
        Ok(())
    }
    pub fn device(&mut self, name: &str) -> Result<()> {
        if name.is_empty() {
            return self.send(json!(["set_property", "audio-device", "auto"]));
        }
        writeln!(
            self.writer,
            "{}",
            json!({"command":["get_property","audio-device-list"],"request_id":42})
        )?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            let e = self.events.recv_timeout(Duration::from_secs(2))?;
            if e["request_id"] == 42 {
                if let Some(device) = e["data"]
                    .as_array()
                    .and_then(|list| list.iter().find(|item| item["description"] == name))
                {
                    return self.send(json!(["set_property", "audio-device", device["name"]]));
                }
                return Err("MPV 无法使用该输出设备，请选择系统默认输出".into());
            }
            self.apply(&e)?;
        }
        Err("MPV 设备查询超时".into())
    }
    fn apply(&mut self, e: &Value) -> Result<()> {
        match e["event"].as_str() {
            Some("file-loaded") => {
                self.loaded = true;
                if let Some(to) = self.want.take() {
                    self.seek(to)?;
                }
            }
            Some("end-file") => {
                if e["reason"] == "error" {
                    if e["file_error"]
                        .as_str()
                        .is_some_and(|s| s.contains("audio output"))
                    {
                        return Err(
                            "MPV 无法打开音频设备，请在设置中选择其他输出设备或原生引擎".into()
                        );
                    }
                    return Err("MPV 无法解码或输出此音频".into());
                }
                self.ended = true;
            }
            Some("property-change") => match e["name"].as_str() {
                Some("time-pos") if self.loaded && self.want.is_none() => self.position = e["data"].as_f64().unwrap_or(self.position),
                Some("duration") => self.duration = e["data"].as_f64().unwrap_or(self.duration),
                Some("pause") => self.paused = e["data"].as_bool().unwrap_or(self.paused),
                // Unknown while the picture is not decoded.
                Some("dwidth") => self.size.0 = e["data"].as_u64().map_or(self.size.0, |v| v as u32),
                Some("dheight") => self.size.1 = e["data"].as_u64().map_or(self.size.1, |v| v as u32),
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
    pub fn poll(&mut self) -> Result<()> {
        while let Ok(event) = self.events.try_recv() {
            self.apply(&event)?;
        }
        if self.process.child.try_wait()?.is_some() {
            return Err("MPV 进程已退出".into());
        }
        if !self.loaded && self.started.elapsed() > Duration::from_secs(if self.shown.is_some() { 30 } else { 15 }) {
            return Err("MPV 加载超时".into());
        }
        if self.shown.is_some() {
            self.show(crate::video::wanted())?;
        }
        Ok(())
    }
}

#[test]
fn mpv_is_as_loud_as_the_others() {
    for percent in [0., 12., 50., 70., 100.] {
        assert!(((volume(percent) / 100.).powi(3) - percent / 100.).abs() < 1e-9);
    }
    assert_eq!((volume(0.), volume(400.)), (0., 100.));
}
#[test]
fn only_arguments_about_sound() {
    let check = |a: &[&str]| check_args(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(check(&[" --audio-buffer=0.5 ", "", "--no-audio-exclusive", "--ao=wasapi,openal"]).unwrap(), ["--audio-buffer=0.5", "--no-audio-exclusive", "--ao=wasapi,openal"]);
    for bad in ["audio-buffer=1", "--script=a.lua", "--include=x", "--input-ipc-server=x", "--log-file=x", "--ao=pcm", "--ao=wasapi,pcm", "--ao-pcm-file=x", "--af=lavfi=[ametadata=print:file=x]", "--no-config", "--o=x", "-", "--"] {
        assert!(check(&[bad]).is_err(), "{bad}");
    }
    assert!(check_path("").is_ok());
    assert!(check_path("mpv.exe").is_err() && check_path("C:/Windows/System32/cmd.exe").is_err());
    let all = Extras { pure: true, exclusive: true, rate: 96000, args: vec!["--cache=no".into()], ..Default::default() };
    assert_eq!(all.line(), ["--replaygain=no", "--audio-exclusive=yes", "--audio-samplerate=96000", "--cache=no"]);
}
