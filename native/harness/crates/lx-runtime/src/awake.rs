//! Keeps the computer from going to sleep while music plays. The screen may still turn off.
use std::time::{Duration, Instant};

/// A short pause between songs does not let it go to sleep.
const LINGER: Duration = Duration::from_secs(90);

#[derive(Default)]
pub struct Awake {
    #[cfg(any(windows, target_os = "macos"))]
    request: Option<Request>,
    last: Option<Instant>,
}
impl Awake {
    /// Call this now and then.
    pub fn keep(&mut self, wanted: bool, playing: bool) {
        if playing {
            self.last = Some(Instant::now());
        }
        let on = wanted && self.last.is_some_and(|t| t.elapsed() < LINGER);
        #[cfg(any(windows, target_os = "macos"))]
        if on != self.request.is_some() {
            self.request = if on { Request::new() } else { None };
        }
        let _ = on;
    }
    #[cfg(windows)]
    pub fn on(&self) -> bool {
        self.request.is_some()
    }
}
/// The tool of macOS for this. It ends with this program, whatever happens to it.
#[cfg(target_os = "macos")]
struct Request(std::process::Child);
#[cfg(target_os = "macos")]
impl Request {
    fn new() -> Option<Self> {
        use std::process::{Command, Stdio};
        let own = std::process::id().to_string();
        Command::new("/usr/bin/caffeinate").args(["-i", "-w", &own]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok().map(Self)
    }
}
#[cfg(target_os = "macos")]
impl Drop for Request {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[cfg(windows)]
struct Request(isize);
#[cfg(windows)]
impl Request {
    fn new() -> Option<Self> {
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            System::{
                Power::{PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest},
                Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
            },
        };
        let mut why: Vec<u16> = "LX Music 正在播放音乐\0".encode_utf16().collect();
        let context = REASON_CONTEXT { Version: 0, Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING, Reason: REASON_CONTEXT_0 { SimpleReasonString: why.as_mut_ptr() } };
        unsafe {
            let handle = PowerCreateRequest(&context);
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return None;
            }
            PowerSetRequest(handle, PowerRequestSystemRequired);
            Some(Self(handle as isize))
        }
    }
}
#[cfg(windows)]
impl Drop for Request {
    fn drop(&mut self) {
        // Closing the handle ends the request.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0 as _) };
    }
}

#[cfg(windows)]
#[test]
fn only_while_playing() {
    let mut awake = Awake::default();
    awake.keep(true, false);
    assert!(!awake.on());
    awake.keep(true, true);
    assert!(awake.on());
    awake.keep(true, false);
    assert!(awake.on());
    awake.keep(false, true);
    assert!(!awake.on());
}
