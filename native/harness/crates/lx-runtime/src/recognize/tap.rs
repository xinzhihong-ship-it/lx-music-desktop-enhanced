//! Recording on macOS. macOS asks the user once per program, and it asks for whoever started that
//! program: a terminal or another tool, which often may not ask at all. So a second process of this
//! program that answers for itself does the recording (`--listen`), and the question names LX Music.
//! What the computer plays comes from a tap of Core Audio (macOS 14.2); its functions are looked up
//! while running, because older systems do not have them.
use super::capture::{self, Input, Resampler};
use crate::Result;
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    os::fd::FromRawFd,
    os::unix::ffi::OsStrExt,
    ptr::{null, null_mut},
    sync::mpsc,
};

type Id = *mut c_void;
type Device = u32;

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
}
macro_rules! send {
    ($to:expr, $name:literal $(, $t:ty => $v:expr)* ; $r:ty) => {{
        let call: unsafe extern "C" fn(Id, *const c_void $(, $t)*) -> $r = std::mem::transmute(objc_msgSend as *const c_void);
        call($to, sel_registerName($name.as_ptr()) $(, $v)*)
    }};
    ($to:expr, $name:literal $(, $t:ty => $v:expr)*) => { send!($to, $name $(, $t => $v)*; Id) };
}
/// A function of the system by its name, if this system has it.
macro_rules! system {
    ($name:literal, fn($($t:ty),*) -> $r:ty) => {{
        let at = libc::dlsym(libc::RTLD_DEFAULT, $name.as_ptr());
        (!at.is_null()).then(|| std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($t),*) -> $r>(at))
    }};
}
unsafe fn text(s: &str) -> Id {
    let s = CString::new(s).unwrap_or_default();
    send!(objc_getClass(c"NSString".as_ptr()), c"stringWithUTF8String:", *const c_char => s.as_ptr())
}
unsafe fn yes(v: bool) -> Id {
    send!(objc_getClass(c"NSNumber".as_ptr()), c"numberWithBool:", bool => v)
}
unsafe fn list(items: &[Id]) -> Id {
    send!(objc_getClass(c"NSArray".as_ptr()), c"arrayWithObjects:count:", *const Id => items.as_ptr(), usize => items.len())
}
unsafe fn table(rows: &[(&str, Id)]) -> Id {
    let (keys, values): (Vec<Id>, Vec<Id>) = rows.iter().map(|(k, v)| (text(k), *v)).unzip();
    send!(objc_getClass(c"NSDictionary".as_ptr()), c"dictionaryWithObjects:forKeys:count:", *const Id => values.as_ptr(), *const Id => keys.as_ptr(), usize => rows.len())
}
fn check(what: &str, status: i32) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(format!("无法录制电脑声音（{what} {status}）").into()) }
}

// ---- The process that records ----

/// A block without anything of its own, the way the compiler of C lays it out.
#[repr(C)]
struct Block {
    isa: *const c_void,
    flags: i32,
    _reserved: i32,
    invoke: unsafe extern "C" fn(*const Block, u8),
    about: *const [usize; 2],
}
static ABOUT: [usize; 2] = [0, std::mem::size_of::<Block>()];
static ANSWER: std::sync::Mutex<Option<mpsc::Sender<bool>>> = std::sync::Mutex::new(None);
unsafe extern "C" fn answered(_: *const Block, granted: u8) {
    if let Some(tx) = ANSWER.lock().ok().and_then(|mut a| a.take()) {
        let _ = tx.send(granted != 0);
    }
}
/// Asks the user when nobody has yet, and waits for the answer. A system that does not say counts as yes.
unsafe fn allowed(input: Input) -> bool {
    libc::dlopen(c"/System/Library/PrivateFrameworks/TCC.framework/TCC".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
    let service = text(if input != Input::Microphone { "kTCCServiceAudioCapture" } else { "kTCCServiceMicrophone" });
    let look = system!(c"TCCAccessPreflight", fn(Id, Id) -> c_int);
    let ask = system!(c"TCCAccessRequest", fn(Id, Id, *const Block) -> ());
    let global = libc::dlsym(libc::RTLD_DEFAULT, c"_NSConcreteGlobalBlock".as_ptr());
    let (Some(look), Some(ask), false) = (look, ask, global.is_null()) else { return true };
    match look(service, null_mut()) {
        0 => true,
        1 => false,
        _ => {
            let (tx, rx) = mpsc::channel();
            *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
            let block = Box::leak(Box::new(Block { isa: global, flags: 1 << 28, _reserved: 0, invoke: answered, about: &ABOUT }));
            ask(service, null_mut(), block);
            rx.recv().unwrap_or(false)
        }
    }
}

#[repr(C)]
struct Address(u32, u32, u32);
#[repr(C)]
#[derive(Default)]
struct Format {
    rate: f64,
    kind: u32,
    flags: u32,
    sizes: [u32; 3],
    channels: u32,
    bits: u32,
    _pad: u32,
}
#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *const f32,
}
#[repr(C)]
struct Buffers {
    count: u32,
    first: [Buffer; 0],
}
/// The samples of all channels in turn, and how many channels.
type Take = Box<dyn FnMut(&[f32], usize)>;
type Proc = unsafe extern "C" fn(Device, Id, *const Buffers, Id, Id, Id, *mut Take) -> i32;

/// Samples of 32 bits, whatever the device has.
unsafe extern "C" fn heard(_: Device, _: Id, input: *const Buffers, _: Id, _: Id, _: Id, take: *mut Take) -> i32 {
    if input.is_null() || take.is_null() {
        return 0;
    }
    let all = std::slice::from_raw_parts(std::ptr::addr_of!((*input).first).cast::<Buffer>(), (*input).count as usize);
    let all: Vec<(&[f32], usize)> = all.iter().filter(|b| !b.data.is_null() && b.channels > 0)
        .map(|b| (std::slice::from_raw_parts(b.data, b.bytes as usize / 4), b.channels as usize)).collect();
    let channels = all.iter().map(|b| b.1).sum::<usize>().max(1);
    let frames = all.iter().map(|b| b.0.len() / b.1).min().unwrap_or(0);
    if let [(samples, _)] = all[..] {
        (*take)(samples, channels);
    } else {
        let samples: Vec<f32> = (0..frames).flat_map(|i| all.iter().flat_map(move |(d, n)| d[i * n..(i + 1) * n].iter().copied())).collect();
        (*take)(&samples, channels);
    }
    0
}

/// The property of a whole object, by its name of four letters.
const fn whole(name: &[u8; 4]) -> Address {
    Address(u32::from_be_bytes(*name), u32::from_be_bytes(*b"glob"), 0)
}
/// The programs that belong to the player, as Core Audio counts them: the player itself, what it started (MPV)
/// and what works for it (the page in its window). This process is one of them, so there is always one.
struct Ours {
    player: libc::pid_t,
    size: unsafe extern "C" fn(Device, *const Address, u32, *const c_void, *mut u32) -> i32,
    get: unsafe extern "C" fn(Device, *const Address, u32, *const c_void, *mut u32, *mut c_void) -> i32,
    behind: Option<unsafe extern "C" fn(libc::pid_t) -> libc::pid_t>,
}
impl Ours {
    unsafe fn new() -> Option<Self> {
        Some(Self {
            player: libc::getppid(),
            size: system!(c"AudioObjectGetPropertyDataSize", fn(Device, *const Address, u32, *const c_void, *mut u32) -> i32)?,
            get: system!(c"AudioObjectGetPropertyData", fn(Device, *const Address, u32, *const c_void, *mut u32, *mut c_void) -> i32)?,
            behind: system!(c"responsibility_get_pid_responsible_for_pid", fn(libc::pid_t) -> libc::pid_t),
        })
    }
    unsafe fn belongs(&self, mut process: libc::pid_t) -> bool {
        if self.behind.is_some_and(|f| f(process) == self.player) {
            return true;
        }
        for _ in 0..8 {
            if process == self.player {
                return true;
            }
            let mut about: libc::proc_bsdinfo = std::mem::zeroed();
            let size = std::mem::size_of_val(&about) as c_int;
            if process <= 1 || libc::proc_pidinfo(process, libc::PROC_PIDTBSDINFO, 0, std::ptr::addr_of_mut!(about).cast(), size) != size {
                return false;
            }
            process = about.pbi_ppid as libc::pid_t;
        }
        false
    }
    unsafe fn now(&self) -> Vec<Device> {
        const SYSTEM: Device = 1;
        let mut size = 0;
        if (self.size)(SYSTEM, &whole(b"prs#"), 0, null(), &mut size) != 0 {
            return vec![];
        }
        let mut all = vec![0 as Device; size as usize / 4];
        if (self.get)(SYSTEM, &whole(b"prs#"), 0, null(), &mut size, all.as_mut_ptr().cast()) != 0 {
            return vec![];
        }
        all.truncate(size as usize / 4);
        all.retain(|object| {
            let (mut process, mut size) = (0 as libc::pid_t, 4);
            (self.get)(*object, &whole(b"ppid"), 0, null(), &mut size, std::ptr::addr_of_mut!(process).cast()) == 0 && self.belongs(process)
        });
        all.sort_unstable();
        all
    }
}
unsafe fn numbers(all: &[Device]) -> Id {
    let all: Vec<Id> = all.iter().map(|n| send!(objc_getClass(c"NSNumber".as_ptr()), c"numberWithUnsignedInt:", u32 => *n)).collect();
    list(&all)
}
/// Programs that come later are heard as well: MPV starts when its first song does.
unsafe fn follow(ours: Ours, source: Device, about: Id, mut had: Vec<Device>) {
    let Some(set) = system!(c"AudioObjectSetPropertyData", fn(Device, *const Address, u32, *const c_void, u32, *const Id) -> i32) else { return };
    let about = about as usize;
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let now = ours.now();
        if now.is_empty() || now == had {
            continue;
        }
        let about = about as Id;
        let pool = send!(send!(objc_getClass(c"NSAutoreleasePool".as_ptr()), c"alloc"), c"init");
        send!(about, c"setProcesses:", Id => numbers(&now); ());
        set(source, &whole(b"tdsc"), 0, null(), std::mem::size_of::<Id>() as u32, &about);
        send!(pool, c"drain"; ());
        had = now;
    });
}

/// Everything that every program plays, or only the player, before the volume of the speakers. Ends with the
/// process.
unsafe fn tap(only: bool, sink: impl FnOnce(f64, usize) -> Take) -> Result<()> {
    const OLD: &str = "识别电脑声音需要 macOS 14.2 或更新的版本，请改用麦克风";
    let class = objc_getClass(c"CATapDescription".as_ptr());
    let create = system!(c"AudioHardwareCreateProcessTap", fn(Id, *mut Device) -> i32);
    let (false, Some(create)) = (class.is_null(), create) else { return Err(OLD.into()) };
    let join = system!(c"AudioHardwareCreateAggregateDevice", fn(Id, *mut Device) -> i32).ok_or(OLD)?;
    let property = system!(c"AudioObjectGetPropertyData", fn(Device, *const Address, u32, *const c_void, *mut u32, *mut Format) -> i32).ok_or(OLD)?;
    let add = system!(c"AudioDeviceCreateIOProcID", fn(Device, Proc, *mut Take, *mut Id) -> i32).ok_or(OLD)?;
    let start = system!(c"AudioDeviceStart", fn(Device, Id) -> i32).ok_or(OLD)?;

    let ours = if only { Some(Ours::new().ok_or(OLD)?) } else { None };
    let had = ours.as_ref().map(|o| o.now()).unwrap_or_default();
    let about = if only {
        send!(send!(class, c"alloc"), c"initStereoMixdownOfProcesses:", Id => numbers(&had))
    } else {
        send!(send!(class, c"alloc"), c"initStereoGlobalTapButExcludeProcesses:", Id => list(&[]))
    };
    send!(about, c"setName:", Id => text("LX Music"); ());
    send!(about, c"setPrivate:", bool => true; ());
    let mut source = 0;
    check("tap", create(about, &mut source))?;
    let mut format = Format::default();
    let mut size = std::mem::size_of::<Format>() as u32;
    check("format", property(source, &whole(b"tfmt"), 0, null(), &mut size, &mut format))?;
    if !(8000. ..=768_000.).contains(&format.rate) {
        return Err(format!("不支持的录音格式 {}", format.rate).into());
    }
    let uid = send!(send!(about, c"UUID"), c"UUIDString");
    let device = table(&[
        ("name", text("LX Music")),
        ("uid", text(&format!("lx.music.listen.{}", std::process::id()))),
        ("private", yes(true)),
        ("tapautostart", yes(false)),
        ("taps", list(&[table(&[("uid", uid), ("drift", yes(true))])])),
    ]);
    let mut joined = 0;
    check("device", join(device, &mut joined))?;
    let mut proc = null_mut();
    check("listen", add(joined, heard, Box::leak(Box::new(sink(format.rate, format.channels.max(1) as usize))), &mut proc))?;
    check("start", start(joined, proc))?;
    if let Some(ours) = ours {
        follow(ours, source, about, had);
    }
    Ok(())
}

/// The clock of the system, which is the same in both processes.
fn clock() -> u64 {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut t) };
    t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
}
/// What goes to the player: 16 kHz mono, or everything as it came.
enum Piece {
    Small(Vec<i16>),
    /// When the first sample was heard, and all of them.
    Whole(u64, Vec<f32>),
}

/// `--listen system|player|microphone [raw]`: writes `ready` and then 16 kHz mono samples of 16 bits to its
/// output, or one line that says why not. Ends when its input is closed. With `raw` the
/// line names the rate and the channels too, and each piece is its time (8 bytes), its number of samples
/// (4 bytes) and the samples as 32 bit floats.
pub fn serve(args: &[String]) {
    let named = |name: &str| args.iter().any(|a| a == name);
    let input = if named("microphone") { Input::Microphone } else if named("player") { Input::Player } else { Input::System };
    let raw = args.iter().any(|a| a == "raw");
    if let Some(name) = args.iter().find_map(|a| a.strip_prefix("name=")) {
        capture::choose_microphone(name);
    }
    let (tx, rx) = mpsc::channel::<Option<Piece>>();
    let done = tx.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        // The question of the system may still be open, then nobody reads the channel.
        let _ = done.send(None);
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::process::exit(0);
    });
    let form = std::cell::Cell::new((0u32, 0usize));
    let sink = |rate: f64, channels: usize| -> Box<dyn FnMut(&[f32], usize, u64) + Send> {
        form.set((rate as u32, channels));
        if raw {
            return Box::new(move |samples, _, at| {
                let _ = tx.send(Some(Piece::Whole(at, samples.to_vec())));
            });
        }
        let mut state = Resampler::new(rate);
        Box::new(move |samples, channels, _| {
            samples.chunks_exact(channels).for_each(|f| state.push(f.iter().map(|v| f64::from(*v)).sum::<f64>() / channels as f64));
            let _ = tx.send(Some(Piece::Small(std::mem::take(&mut state.out))));
        })
    };
    let (broken, failed) = mpsc::channel();
    let open = || -> Result<Option<rodio::cpal::Stream>> {
        unsafe {
            for name in [c"/System/Library/Frameworks/Foundation.framework/Foundation", c"/System/Library/Frameworks/CoreAudio.framework/CoreAudio"] {
                libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            }
            send!(send!(objc_getClass(c"NSAutoreleasePool".as_ptr()), c"alloc"), c"init");
            if !allowed(input) {
                return Err(match input {
                    Input::System | Input::Player => "没有录制电脑声音的权限，请在“系统设置 › 隐私与安全性 › 录屏与系统录音”里允许 LX Music",
                    Input::Microphone => "没有使用麦克风的权限，请在“系统设置 › 隐私与安全性 › 麦克风”里允许 LX Music",
                }.into());
            }
        }
        if input != Input::Microphone {
            unsafe {
                tap(input == Input::Player, |rate, channels| {
                    let mut take = sink(rate, channels);
                    // A piece comes once its last sample was played.
                    Box::new(move |samples, channels| take(samples, channels, clock().saturating_sub((samples.len() / channels) as u64 * 1_000_000 / rate as u64)))
                })
            }?;
            return Ok(None);
        }
        let (device, config) = capture::microphone()?;
        let channels = config.channels().max(1) as usize;
        let mut take = sink(f64::from(config.sample_rate().0), channels);
        let take = move |at: std::time::Instant, samples: &[f32]| take(samples, channels, clock().saturating_sub(at.elapsed().as_micros() as u64));
        Ok(Some(capture::open_raw(&device, &config, take, broken)?))
    };
    let mut out = std::io::stdout().lock();
    let _stream = match open() {
        Ok(stream) => stream,
        Err(e) => {
            let _ = writeln!(out, "{}", e.to_string().replace('\n', " "));
            return;
        }
    };
    let (rate, channels) = form.get();
    let ready = if raw { format!("ready {rate} {channels}\n") } else { "ready\n".into() };
    let _ = out.write_all(ready.as_bytes()).and_then(|_| out.flush());
    while let Ok(Some(piece)) = rx.recv() {
        let bytes: Vec<u8> = match piece {
            Piece::Small(samples) => samples.iter().flat_map(|v| v.to_le_bytes()).collect(),
            Piece::Whole(at, samples) => {
                let head = at.to_le_bytes().into_iter().chain((samples.len() as u32).to_le_bytes());
                head.chain(samples.iter().flat_map(|v| v.to_le_bytes())).collect()
            }
        };
        if failed.try_recv().is_ok() || out.write_all(&bytes).and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

// ---- The player that asks for it ----

pub enum Said {
    Ready,
    Sound(Vec<i16>),
    Failed(String),
}
/// Dropping it ends the recording.
pub struct Helper {
    process: libc::pid_t,
    _input: File,
}
impl Drop for Helper {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.process, libc::SIGKILL);
            libc::waitpid(self.process, null_mut(), 0);
        }
    }
}

fn pipe() -> Result<[c_int; 2]> {
    let mut ends = [0; 2];
    unsafe {
        if libc::pipe(ends.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        for end in ends {
            libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
    Ok(ends)
}

pub fn start(input: Input, tell: impl Fn(Said) + Send + 'static) -> Result<Helper> {
    let (helper, sound) = launch(input, false)?;
    std::thread::spawn(move || {
        let mut sound = BufReader::new(sound);
        match answer(&mut sound) {
            Ok(_) => tell(Said::Ready),
            Err(why) => return tell(Said::Failed(why)),
        }
        let (mut some, mut rest) = ([0u8; 8192], Vec::new());
        while let Ok(n @ 1..) = sound.read(&mut some) {
            rest.extend_from_slice(&some[..n]);
            let whole = rest.len() / 2 * 2;
            tell(Said::Sound(rest.drain(..whole).as_slice().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()));
        }
        tell(Said::Failed("录音已中断".into()));
    });
    Ok(helper)
}
/// Whether the user lets us, said in the first line, and what stands behind it.
fn answer(sound: &mut impl BufRead) -> std::result::Result<Vec<u32>, String> {
    let mut line = String::new();
    let _ = sound.read_line(&mut line);
    match (line.trim(), line.trim().strip_prefix("ready")) {
        (_, Some(more)) => Ok(more.split_whitespace().filter_map(|n| n.parse().ok()).collect()),
        ("", _) => Err("录音已中断".into()),
        (why, _) => Err(why.into()),
    }
}

pub enum Raw {
    /// Samples a second and channels.
    Ready(u32, usize),
    Sound(std::time::Instant, Vec<f32>),
    Failed(String),
}
/// Every channel as the device has it.
pub fn start_raw(input: Input, tell: impl Fn(Raw) + Send + 'static) -> Result<Helper> {
    let (helper, sound) = launch(input, true)?;
    std::thread::spawn(move || {
        let mut sound = BufReader::new(sound);
        match answer(&mut sound).as_deref() {
            Ok([rate, channels]) => tell(Raw::Ready(*rate, *channels as usize)),
            Ok(_) => return tell(Raw::Failed("录音已中断".into())),
            Err(why) => return tell(Raw::Failed(why.clone())),
        }
        let mut head = [0u8; 12];
        while sound.read_exact(&mut head).is_ok() {
            let at = u64::from_le_bytes(std::array::from_fn(|i| head[i]));
            let count = u32::from_le_bytes(std::array::from_fn(|i| head[8 + i])) as usize;
            if count > 1 << 22 {
                break;
            }
            let mut bytes = vec![0; count * 4];
            if sound.read_exact(&mut bytes).is_err() {
                break;
            }
            let ago = std::time::Duration::from_micros(clock().saturating_sub(at));
            let samples = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            tell(Raw::Sound(std::time::Instant::now().checked_sub(ago).unwrap_or_else(std::time::Instant::now), samples));
        }
        tell(Raw::Failed("录音已中断".into()));
    });
    Ok(helper)
}

fn launch(input: Input, raw: bool) -> Result<(Helper, File)> {
    let program = CString::new(std::env::current_exe()?.as_os_str().as_bytes())?;
    let what = match input {
        Input::System => c"system",
        Input::Player => c"player",
        Input::Microphone => c"microphone",
    };
    let name = CString::new(format!("name={}", capture::chosen()))?;
    let arguments = [Some(program.as_c_str()), Some(c"--listen"), Some(what), raw.then_some(c"raw"), (input == Input::Microphone).then_some(name.as_c_str())];
    let arguments: Vec<*mut c_char> = arguments.iter().flatten().map(|a| a.as_ptr().cast_mut()).chain([null_mut()]).collect();
    let ([theirs_in, ours_in], [ours_out, theirs_out]) = (pipe()?, pipe()?);
    let (_input, sound) = unsafe { (File::from_raw_fd(ours_in), File::from_raw_fd(ours_out)) };
    let mut process = 0;
    let status = unsafe {
        let (mut how, mut files) = (std::mem::zeroed(), std::mem::zeroed());
        libc::posix_spawnattr_init(&mut how);
        // Only the files named here go along, and signals that the player holds back work again.
        let flags = libc::POSIX_SPAWN_CLOEXEC_DEFAULT | libc::POSIX_SPAWN_SETSIGMASK;
        libc::posix_spawnattr_setflags(&mut how, flags as _);
        let mut none = std::mem::zeroed();
        libc::sigemptyset(&mut none);
        libc::posix_spawnattr_setsigmask(&mut how, &none);
        if let Some(own) = system!(c"responsibility_spawnattrs_setdisclaim", fn(*mut libc::posix_spawnattr_t, c_int) -> c_int) {
            own(&mut how, 1);
        }
        libc::posix_spawn_file_actions_init(&mut files);
        libc::posix_spawn_file_actions_adddup2(&mut files, theirs_in, 0);
        libc::posix_spawn_file_actions_adddup2(&mut files, theirs_out, 1);
        libc::posix_spawn_file_actions_addopen(&mut files, 2, c"/dev/null".as_ptr(), libc::O_WRONLY, 0);
        let status = libc::posix_spawn(&mut process, program.as_ptr(), &files, &how, arguments.as_ptr(), *libc::_NSGetEnviron());
        libc::posix_spawn_file_actions_destroy(&mut files);
        libc::posix_spawnattr_destroy(&mut how);
        libc::close(theirs_in);
        libc::close(theirs_out);
        status
    };
    if status != 0 {
        return Err(format!("无法开始录音（{}）", std::io::Error::from_raw_os_error(status)).into());
    }
    Ok((Helper { process, _input }, sound))
}
