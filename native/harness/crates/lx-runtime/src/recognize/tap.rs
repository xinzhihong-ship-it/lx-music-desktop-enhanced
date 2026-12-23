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
    let service = text(if input == Input::System { "kTCCServiceAudioCapture" } else { "kTCCServiceMicrophone" });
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
type Take = Box<dyn FnMut(&mut dyn Iterator<Item = f64>)>;
type Proc = unsafe extern "C" fn(Device, Id, *const Buffers, Id, Id, Id, *mut Take) -> i32;

/// Samples of 32 bits, whatever the device has. All channels become one.
unsafe extern "C" fn heard(_: Device, _: Id, input: *const Buffers, _: Id, _: Id, _: Id, take: *mut Take) -> i32 {
    if input.is_null() || take.is_null() {
        return 0;
    }
    let all = std::slice::from_raw_parts(std::ptr::addr_of!((*input).first).cast::<Buffer>(), (*input).count as usize);
    let all: Vec<(&[f32], usize)> = all.iter().filter(|b| !b.data.is_null() && b.channels > 0)
        .map(|b| (std::slice::from_raw_parts(b.data, b.bytes as usize / 4), b.channels as usize)).collect();
    let channels = all.iter().map(|b| b.1).sum::<usize>().max(1) as f64;
    let frames = all.iter().map(|b| b.0.len() / b.1).min().unwrap_or(0);
    (*take)(&mut (0..frames).map(|i| all.iter().map(|(d, n)| d[i * n..(i + 1) * n].iter().map(|v| f64::from(*v)).sum::<f64>()).sum::<f64>() / channels));
    0
}

/// Everything that every program plays, before the volume of the speakers. Ends with the process.
unsafe fn tap(sink: impl FnOnce(f64) -> Take) -> Result<()> {
    const OLD: &str = "识别电脑声音需要 macOS 14.2 或更新的版本，请改用麦克风";
    let class = objc_getClass(c"CATapDescription".as_ptr());
    let create = system!(c"AudioHardwareCreateProcessTap", fn(Id, *mut Device) -> i32);
    let (false, Some(create)) = (class.is_null(), create) else { return Err(OLD.into()) };
    let join = system!(c"AudioHardwareCreateAggregateDevice", fn(Id, *mut Device) -> i32).ok_or(OLD)?;
    let property = system!(c"AudioObjectGetPropertyData", fn(Device, *const Address, u32, *const c_void, *mut u32, *mut Format) -> i32).ok_or(OLD)?;
    let add = system!(c"AudioDeviceCreateIOProcID", fn(Device, Proc, *mut Take, *mut Id) -> i32).ok_or(OLD)?;
    let start = system!(c"AudioDeviceStart", fn(Device, Id) -> i32).ok_or(OLD)?;

    let about = send!(send!(class, c"alloc"), c"initStereoGlobalTapButExcludeProcesses:", Id => list(&[]));
    send!(about, c"setName:", Id => text("LX Music"); ());
    send!(about, c"setPrivate:", bool => true; ());
    let mut source = 0;
    check("tap", create(about, &mut source))?;
    let mut format = Format::default();
    let mut size = std::mem::size_of::<Format>() as u32;
    // 'tfmt' of the whole object
    check("format", property(source, &Address(0x7466_6d74, 0x676c_6f62, 0), 0, null(), &mut size, &mut format))?;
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
    let mut whole = 0;
    check("device", join(device, &mut whole))?;
    let mut proc = null_mut();
    check("listen", add(whole, heard, Box::leak(Box::new(sink(format.rate))), &mut proc))?;
    check("start", start(whole, proc))
}

/// `--listen system|microphone`: writes `ready` and then 16 kHz mono samples of 16 bits to its
/// output, or one line that says why not. Ends when its input is closed.
pub fn serve(args: &[String]) {
    let input = if args.iter().any(|a| a == "microphone") { Input::Microphone } else { Input::System };
    let (tx, rx) = mpsc::channel::<Option<Vec<i16>>>();
    let done = tx.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        // The question of the system may still be open, then nobody reads the channel.
        let _ = done.send(None);
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::process::exit(0);
    });
    let sink = |rate: f64| -> Box<dyn FnMut(&mut dyn Iterator<Item = f64>) + Send> {
        let mut state = Resampler::new(rate);
        Box::new(move |samples| {
            samples.for_each(|v| state.push(v));
            let _ = tx.send(Some(std::mem::take(&mut state.out)));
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
                    Input::System => "没有录制电脑声音的权限，请在“系统设置 › 隐私与安全性 › 录屏与系统录音”里允许 LX Music",
                    Input::Microphone => "没有使用麦克风的权限，请在“系统设置 › 隐私与安全性 › 麦克风”里允许 LX Music",
                }.into());
            }
        }
        if input == Input::System {
            unsafe { tap(|rate| sink(rate)) }?;
            return Ok(None);
        }
        let (device, config) = capture::microphone()?;
        let take = sink(f64::from(config.sample_rate().0));
        Ok(Some(capture::open(&device, &config, take, broken)?))
    };
    let mut out = std::io::stdout().lock();
    let _stream = match open() {
        Ok(stream) => stream,
        Err(e) => {
            let _ = writeln!(out, "{}", e.to_string().replace('\n', " "));
            return;
        }
    };
    let _ = out.write_all(b"ready\n").and_then(|_| out.flush());
    while let Ok(Some(samples)) = rx.recv() {
        let bytes: Vec<u8> = samples.iter().flat_map(|v| v.to_le_bytes()).collect();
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
    let program = CString::new(std::env::current_exe()?.as_os_str().as_bytes())?;
    let what = if input == Input::System { c"system" } else { c"microphone" };
    let arguments: [&CStr; 3] = [&program, c"--listen", what];
    let arguments: Vec<*mut c_char> = arguments.iter().map(|a| a.as_ptr().cast_mut()).chain([null_mut()]).collect();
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
    let helper = Helper { process, _input };
    std::thread::spawn(move || {
        let mut sound = BufReader::new(sound);
        let mut line = String::new();
        let _ = sound.read_line(&mut line);
        match line.trim() {
            "ready" => tell(Said::Ready),
            "" => return tell(Said::Failed("录音已中断".into())),
            why => return tell(Said::Failed(why.into())),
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
