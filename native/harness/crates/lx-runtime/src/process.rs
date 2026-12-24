//! Child process helpers shared by the MPV and VST3 adapters.
use crate::Result;
use std::process::{Child, Command};

/// Kills the helper when the player exits, including abnormal exits.
#[cfg(windows)]
pub(crate) struct Job(usize);
#[cfg(windows)]
impl Job {
    pub fn attach(child: &Child) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let job = Self(handle as usize);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(job)
        }
    }
}
#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0 as _);
        }
    }
}

/// The same elsewhere: a shell waits for a pipe that closes when the player is gone, however that
/// happened. Without it a crash would leave a song playing that nothing can stop.
#[cfg(unix)]
pub(crate) struct Guard(Option<Child>);
#[cfg(unix)]
impl Guard {
    /// `folder` holds the address of the helper and goes away with it.
    pub fn watch(child: &Child, folder: Option<&std::path::Path>) -> Self {
        use std::process::Stdio;
        // By then the number may belong to another program, which began at another time.
        const WAIT: &str = r#"trap '' HUP INT TERM
began=$(ps -o lstart= -p "$1" 2>/dev/null)
read -r _
[ "$began" = "$(ps -o lstart= -p "$1" 2>/dev/null)" ] && kill -9 "$1" 2>/dev/null
[ -n "$2" ] && rm -f "$2/ipc" && rmdir "$2""#;
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", WAIT, "lx-guard"]).arg(child.id().to_string()).arg(folder.unwrap_or(std::path::Path::new("")));
        // Where there is no shell, playing matters more.
        Self(shell.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok())
    }
}
#[cfg(unix)]
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut shell) = self.0.take() {
            // Before its pipe closes.
            let _ = shell.kill();
            let _ = shell.wait();
        }
    }
}

#[cfg(unix)]
#[test]
fn helpers_end_with_the_player() {
    use std::time::{Duration, Instant};
    let folder = std::env::temp_dir().join(format!("lx-guard-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("ipc"), "").unwrap();
    let mut helper = Command::new("sleep").arg("60").spawn().unwrap();
    drop(Guard::watch(&helper, Some(&folder)));
    std::thread::sleep(Duration::from_millis(300));
    assert!(helper.try_wait().unwrap().is_none() && folder.exists(), "an ordinary end leaves it to the player");
    let mut guard = Guard::watch(&helper, Some(&folder));
    std::thread::sleep(Duration::from_millis(300));
    assert!(helper.try_wait().unwrap().is_none());
    // What the system does when the player crashes.
    drop(guard.0.as_mut().unwrap().stdin.take());
    let end = Instant::now() + Duration::from_secs(10);
    while helper.try_wait().unwrap().is_none() || folder.exists() {
        assert!(Instant::now() < end, "left behind");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Start console helpers without flashing a terminal window.
pub(crate) fn hide_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0u8; N];
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{
            BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        };
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                out.as_mut_ptr(),
                N as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status != 0 {
            return Err("系统随机数不可用".into());
        }
    }
    #[cfg(not(windows))]
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut out)?;
    Ok(out)
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Random RFC 4122 v4 identifier.
pub fn uuid() -> Result<String> {
    let mut raw = random_bytes::<16>()?;
    raw[6] = (raw[6] & 0x0f) | 0x40;
    raw[8] = (raw[8] & 0x3f) | 0x80;
    let s = hex(&raw);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    ))
}
