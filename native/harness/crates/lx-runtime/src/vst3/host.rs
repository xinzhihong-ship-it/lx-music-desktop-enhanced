//! Client for the isolated `lx-vst3-host` helper (`native/vst3-host`).
//! A crashing plugin takes down the helper only; the player falls back to dry audio.
use crate::{process, Result};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_MESSAGE: u64 = 32 * 1024 * 1024;
const CONTROL_TIMEOUT: Duration = Duration::from_secs(60);
pub const SILENT: &str = "VST3 插件没有响应";
/// How much of what the helper and its plugins said is kept, from the end.
const SAID: usize = 8 * 1024;

/// Why a plugin gave up, from what it wrote before the end. Only the message of a panic or an error is of
/// use to the user, other lines are the diary of the plugin.
fn reason(said: &str) -> Option<String> {
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let text = match lines.iter().rposition(|l| l.contains("panicked at ")) {
        Some(i) => {
            let rest = lines[i].split_once("panicked at ")?.1;
            match rest.strip_prefix('\'').and_then(|r| r.rsplit_once("':").or_else(|| r.rsplit_once("',"))) {
                Some((message, _)) => message,
                // The message stands under the place since Rust 1.73.
                None => lines.get(i + 1).copied().unwrap_or(rest),
            }
        }
        None => lines.iter().rev().find(|l| ["error", "exception", "terminating", "assertion", "abort"].iter().any(|w| l.to_lowercase().contains(w)))?,
    };
    let short: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
    Some(short).filter(|s| !s.trim().is_empty())
}

pub fn executable() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("LX_VST3_HOST_PATH").map(PathBuf::from) {
        return if path.is_absolute() && path.is_file() {
            Ok(path)
        } else {
            Err("LX_VST3_HOST_PATH 指向的宿主程序不存在".into())
        };
    }
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or("无法找到播放器目录")?;
    let name = if cfg!(windows) {
        "lx-vst3-host.exe"
    } else {
        "lx-vst3-host"
    };
    [dir.join("bin").join(name), dir.join(name)]
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| format!("缺少 VST3 宿主，请将 {name} 放在播放器的 bin 文件夹下").into())
}

pub struct Host {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    child: Option<Child>,
    said: Arc<Mutex<Vec<u8>>>,
    #[cfg(windows)]
    _job: Option<process::Job>,
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.writer.shutdown(std::net::Shutdown::Both);
        if let Some(child) = &mut self.child {
            // Closing the socket lets the helper unload plugins before it is killed.
            let until = Instant::now() + Duration::from_millis(400);
            while Instant::now() < until {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
impl Host {
    pub fn start(executable: &Path) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let token = process::hex(&process::random_bytes::<32>()?);
        let mut cmd = Command::new(executable);
        cmd.arg("--connect")
            .arg(listener.local_addr()?.to_string())
            .arg(&token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        process::hide_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| format!("无法启动 VST3 宿主: {e}"))?;
        #[cfg(windows)]
        let job = match process::Job::attach(&child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        let said = Arc::new(Mutex::new(Vec::new()));
        if let Some(mut from) = child.stderr.take() {
            let to = said.clone();
            // Ends with the helper. It reads on, or a plugin that talks a lot would stop.
            std::thread::spawn(move || {
                let mut part = [0u8; 1024];
                while let Ok(n @ 1..) = from.read(&mut part) {
                    let mut all = to.lock().unwrap_or_else(|e| e.into_inner());
                    all.extend_from_slice(&part[..n]);
                    let over = all.len().saturating_sub(SAID);
                    all.drain(..over);
                }
            });
        }
        let until = Instant::now() + Duration::from_secs(15);
        let connection = loop {
            match listener.accept() {
                Ok((stream, _)) => match Self::handshake(stream, &token) {
                    Ok(pair) => break Ok(pair),
                    // Another local process may have guessed the port; keep waiting.
                    Err(_) if Instant::now() < until => continue,
                    Err(e) => break Err(e),
                },
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => break Err(e.into()),
            }
            if let Ok(Some(status)) = child.try_wait() {
                break Err(format!("VST3 宿主提前退出 ({status})").into());
            }
            if Instant::now() > until {
                break Err("VST3 宿主启动超时".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        match connection {
            Ok((reader, writer)) => Ok(Self {
                reader,
                writer,
                child: Some(child),
                said,
                #[cfg(windows)]
                _job: Some(job),
            }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }

    fn handshake(stream: TcpStream, token: &str) -> Result<(BufReader<TcpStream>, TcpStream)> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut reader = BufReader::with_capacity(64 * 1024, stream.try_clone()?);
        let mut line = String::new();
        reader.by_ref().take(1024).read_line(&mut line)?;
        let hello: Value = serde_json::from_str(&line)?;
        if hello["token"] != token {
            return Err("VST3 宿主校验失败".into());
        }
        Ok((reader, stream))
    }

    #[cfg(test)]
    pub fn from_stream(stream: TcpStream) -> Result<Self> {
        Ok(Self {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
            child: None,
            said: Default::default(),
            #[cfg(windows)]
            _job: None,
        })
    }

    /// Leaves the processor to what is playing.
    pub fn calm(&self) {
        let Some(child) = &self.child else { return };
        #[cfg(windows)]
        unsafe {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::Threading::{SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS};
            SetPriorityClass(child.as_raw_handle() as _, BELOW_NORMAL_PRIORITY_CLASS);
        }
        #[cfg(unix)]
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, child.id() as _, 10);
        }
    }

    /// The helper is gone, and most likely a plugin took it along.
    fn end(&self) -> String {
        // Its last words may still be on their way.
        std::thread::sleep(Duration::from_millis(80));
        let said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        match reason(&String::from_utf8_lossy(&said)) {
            Some(why) => format!("插件自己中止了：{why}"),
            None => "插件崩溃了".into(),
        }
    }

    fn reply(&mut self) -> Result<Value> {
        let mut line = Vec::new();
        let n = self
            .reader
            .by_ref()
            .take(MAX_MESSAGE)
            .read_until(b'\n', &mut line)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                    SILENT.to_string()
                }
                _ => self.end(),
            })?;
        if n == 0 {
            return Err(self.end().into());
        }
        Ok(serde_json::from_slice(&line)?)
    }

    /// The outer error means the connection is unusable. The inner one was reported by a plugin.
    pub fn request(&mut self, command: &Value) -> Result<std::result::Result<Value, String>> {
        self.reader.get_ref().set_read_timeout(Some(CONTROL_TIMEOUT))?;
        let mut line = serde_json::to_vec(command)?;
        line.push(b'\n');
        self.writer.write_all(&line)?;
        let mut reply = self.reply()?;
        if reply["ok"] == true {
            Ok(Ok(reply["result"].take()))
        } else {
            Ok(Err(reply["error"]
                .as_str()
                .unwrap_or("VST3 宿主返回无效结果")
                .into()))
        }
    }

    /// `pcm` holds planar stereo samples, left channel first. Returns the chain latency.
    pub fn process(&mut self, pcm: &mut [f32], timeout: Duration) -> Result<usize> {
        self.reader.get_ref().set_read_timeout(Some(timeout))?;
        let frames = pcm.len() / 2;
        let mut data = json!({"command": "process_binary", "frames": frames})
            .to_string()
            .into_bytes();
        data.push(b'\n');
        for sample in pcm.iter() {
            let v = if sample.is_finite() { *sample } else { 0. };
            data.extend_from_slice(&v.to_le_bytes());
        }
        self.writer.write_all(&data)?;
        let reply = self.reply()?;
        if reply["ok"] != true {
            return Err(reply["error"].as_str().unwrap_or("VST3 处理失败").into());
        }
        let result = &reply["result"];
        if result["binary_bytes"].as_u64() != Some(pcm.len() as u64 * 4) {
            return Err("VST3 宿主返回的音频长度不符".into());
        }
        let mut raw = vec![0u8; pcm.len() * 4];
        self.reader.read_exact(&mut raw)?;
        for (sample, bytes) in pcm.iter_mut().zip(raw.chunks_exact(4)) {
            *sample = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        Ok(result["latency_samples"].as_u64().unwrap_or(0) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::reason;

    #[test]
    fn a_plugin_that_gives_up_is_quoted() {
        let old = "10:00 [INFO] starting\n10:00 [ERROR] thread 'unnamed' panicked at 'backend registration failed: -3000': crates/a/src/lib.rs:91\n   0: main\n";
        assert_eq!(reason(old).unwrap(), "backend registration failed: -3000");
        assert_eq!(reason("thread 'main' panicked at src/lib.rs:4:5:\nno licence\nnote: run with\n").unwrap(), "no licence");
        assert_eq!(reason("libc++abi: terminating due to uncaught exception of type std::bad_alloc\nbye\n").unwrap(), "libc++abi: terminating due to uncaught exception of type std::bad_alloc");
        assert_eq!(reason("loading presets\nready\n"), None);
        assert_eq!(reason(""), None);
        assert_eq!(reason(&format!("Error: {}", "啊".repeat(900))).unwrap().chars().count(), 200);
    }
}
