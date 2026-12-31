//! LX Harness Entrypoint (`lx-harness`).
//!
//! Modes:
//! - Default on Windows: Apple-style Native Win32 Shell + Local Web & MCP HTTP Server (`http://127.0.0.1:19520` & `/mcp`)
//! - `--headless --web`: Cross-platform Web / Docker / MCP HTTP Server
//! - `--mcp`: Standard Model Context Protocol (MCP) Stdio Server for any AI client

// Started from the desktop, no black window comes with it. In a terminal it writes there as before.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod journal;
#[cfg(target_os = "linux")]
mod linux_window;
#[cfg(target_os = "macos")]
mod mac;

use lx_contract::KernelCommand;
use lx_kernel::Kernel;
use lx_plugins_official::{OfficialPresetBundle, OfficialRuntime};
use lx_shell_web::{run_web_shell_blocking, spawn_open_api, spawn_web_shell};
use lx_shell_win32::{hand_over, run_win32_shell, Win32LaunchOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

fn default_plugins_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("LX_HARNESS_PLUGINS_DIR") {
        return PathBuf::from(custom);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join("plugins");
            // Programs of Linux and macOS lie where only the system may write.
            if cfg!(windows) || beside.exists() {
                return beside;
            }
        }
    }
    if let Some(data) = lx_runtime::store::path().ok().and_then(|p| Some(p.parent()?.join("plugins"))) {
        return data;
    }
    PathBuf::from("plugins")
}

static CLOSING: AtomicBool = AtomicBool::new(false);

/// Playback, sync and Folia go on while no window or browser looks at the player.
fn keep_running(kernel: Arc<Mutex<Kernel>>) {
    let whole = kernel.clone();
    std::thread::spawn(move || {
        let mut seen = 0;
        loop {
            lx_runtime::pulse::wait(&mut seen, Duration::from_secs(1));
            let mut kernel = kernel.lock().unwrap_or_else(|e| e.into_inner());
            if CLOSING.load(Ordering::Acquire) {
                return;
            }
            kernel.poll_runtime();
            drop(kernel);
            if lx_runtime::update::wanted() {
                return leave(&whole);
            }
        }
    });
}

/// Ends the window, which ends the program, in its own thread.
static WINDOW_ENDS: OnceLock<fn()> = OnceLock::new();
/// A new version waits to take the place of this one.
fn leave(kernel: &Mutex<Kernel>) {
    journal::note("退出，换上新版本");
    if let Some(end) = WINDOW_ENDS.get() {
        end();
        // A window that shows a question does not end by itself.
        std::thread::sleep(Duration::from_secs(8));
    }
    shut_down(kernel);
    std::process::exit(0);
}

fn shut_down(kernel: &Mutex<Kernel>) {
    CLOSING.store(true, Ordering::Release);
    let start_in = {
        let mut kernel = kernel.lock().unwrap_or_else(|e| e.into_inner());
        let start_in = if lx_runtime::update::wanted() { kernel.snapshot("").options.start_in.clone() } else { String::new() };
        kernel.shutdown();
        start_in
    };
    if let Err(e) = lx_runtime::update::finish(&next_start(&start_in)) {
        journal::note(&format!("更新没有装上: {e}"));
    }
}
/// How this start was asked for, without what it was to open. A window does not ask again how to begin.
fn next_start(start_in: &str) -> Vec<String> {
    let mut args = std::env::args().skip(1);
    let mut next = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--web" | "--headless" | "--window" | "--browser" | "--hidden" | "-hidden" | "--app" => next.push(a),
            "--bind" | "--plugins-dir" => next.extend([Some(a), args.next()].into_iter().flatten()),
            _ => {}
        }
    }
    if start_in.is_empty() && !next.iter().any(|a| ["--headless", "--window", "--browser"].contains(&a.as_str())) {
        next.push("--window".into());
    }
    next
}

/// Keeps the place in the song and everything else when `docker stop` or Ctrl+C ends the server.
#[cfg(unix)]
mod signals {
    const ENDING: [i32; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

    /// Those that somebody ignores for us stay ignored: `nohup` keeps the player when its terminal closes.
    fn ignored(signal: i32) -> bool {
        unsafe {
            let mut now: libc::sigaction = std::mem::zeroed();
            libc::sigaction(signal, std::ptr::null(), &mut now) == 0 && now.sa_sigaction == libc::SIG_IGN
        }
    }
    fn ending() -> libc::sigset_t {
        unsafe {
            let mut set = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            for signal in ENDING.into_iter().filter(|s| !ignored(*s)) {
                libc::sigaddset(&mut set, signal);
            }
            set
        }
    }
    /// Before other threads start: they inherit which signals are held back.
    pub fn hold() {
        unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &ending(), std::ptr::null_mut()) };
    }
    pub fn on_end(end: impl FnOnce() + Send + 'static) {
        std::thread::spawn(move || {
            let (set, mut got) = (ending(), 0);
            while unsafe { libc::sigwait(&set, &mut got) } != 0 {}
            let name = match got {
                libc::SIGHUP => "SIGHUP，终端已关闭",
                libc::SIGINT => "SIGINT，Ctrl+C",
                _ => "SIGTERM，被要求退出",
            };
            crate::journal::note(&format!("退出（{name}）"));
            end();
            std::process::exit(0);
        });
    }
}

#[cfg(windows)]
mod console {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(which: u32) -> isize;
        fn SetStdHandle(which: u32, handle: isize) -> i32;
    }
    /// Writes into the terminal this was started from, unless its output goes elsewhere.
    pub fn join() {
        use std::os::windows::io::IntoRawHandle;
        const OUT: [u32; 2] = [-11i32 as u32, -12i32 as u32];
        unsafe {
            if OUT.iter().any(|w| !matches!(GetStdHandle(*w), 0 | -1)) || AttachConsole(u32::MAX) == 0 {
                return;
            }
            for which in OUT {
                if let Ok(screen) = std::fs::OpenOptions::new().read(true).write(true).open("CONOUT$") {
                    SetStdHandle(which, screen.into_raw_handle() as isize);
                }
            }
        }
    }
}

/// What macOS reads about a program outside of an app: its name and why it wants to listen.
#[cfg(target_os = "macos")]
#[link_section = "__TEXT,__info_plist"]
static ABOUT: [u8; include_bytes!("../Info.plist").len()] = *include_bytes!("../Info.plist");

fn main() {
    // The part that records for the player, see `lx-runtime/src/recognize/tap.rs`.
    #[cfg(target_os = "macos")]
    if std::env::args().nth(1).is_some_and(|a| a == "--listen") && !std::hint::black_box(&ABOUT).is_empty() {
        return lx_runtime::recognize::listen(&std::env::args().skip(2).collect::<Vec<_>>());
    }
    #[cfg(unix)]
    signals::hold();
    #[cfg(windows)]
    console::join();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The version before this one started it and is on its way out.
    if let Some(before) = args.iter().position(|a| a == "--after").and_then(|i| args.get(i + 1)?.parse().ok()) {
        lx_runtime::update::after(before);
    }
    // The window of the app on these is a web view that knows no output devices.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    lx_shell_web::hears(|from, rate, samples| lx_runtime::player::page::play(from, rate, samples).map_err(|e| e.to_string()));
    // A window of its own when it lies in `LX Music.app`.
    #[cfg(target_os = "macos")]
    if mac::is_app(&args) {
        return mac::run(&args);
    }
    let mut headless = !cfg!(windows);
    let mut enable_web = !cfg!(windows);
    let mut mcp_stdio = false;
    let mut bind_addr = String::from("127.0.0.1:19520");
    let mut plugins_dir = default_plugins_dir();
    let mut initial_view = String::from("home");
    let mut initial_preset: Option<String> = None;
    let mut screenshot_path: Option<PathBuf> = None;
    let mut screenshot_wait = 0;
    let mut commands = Vec::new();
    let (mut open, mut hidden) = (Vec::new(), false);
    // `window` or `browser`, when this start says so.
    let mut start_in = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--web" => enable_web = true,
            "--headless" => {
                headless = true;
                enable_web = true;
            }
            "--mcp" => {
                mcp_stdio = true;
                headless = true;
                enable_web = false;
            }
            "--bind" if i + 1 < args.len() => {
                bind_addr = args[i + 1].clone();
                i += 1;
            }
            "--plugins-dir" if i + 1 < args.len() => {
                plugins_dir = PathBuf::from(&args[i + 1]);
                i += 1;
            }
            "--after" => i += 1,
            "--window" => start_in = Some("window"),
            "--browser" => start_in = Some("browser"),
            "--view" if i + 1 < args.len() => {
                start_in = start_in.or(Some("window"));
                initial_view = args[i + 1].clone();
                i += 1;
            }
            "--preset" if i + 1 < args.len() => {
                initial_preset = Some(args[i + 1].clone());
                i += 1;
            }
            "--screenshot" if i + 1 < args.len() => {
                screenshot_path = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--screenshot-wait" if i + 1 < args.len() => {
                screenshot_wait = args[i + 1].parse().unwrap_or_default();
                i += 1;
            }
            "--run" if i + 1 < args.len() => {
                commands.push(args[i + 1].clone());
                i += 1;
            }
            "--help" | "-h" => {
                println!("LX Music · 无特权微内核全插件播放器");
                println!("用法:");
                println!("  lx-harness                       启动 Apple 风格原生客户端（同步开启本机 Web & MCP HTTP）");
                println!("  lx-harness --mcp                 启动标准 MCP Stdio 服务（供任意 AI 直接调用）");
                println!("  lx-harness --headless --web      启动跨平台 Web / Docker / MCP HTTP 服务");
                println!("  lx-harness --bind 0.0.0.0:19520  指定监听地址");
                println!("  lx-harness --plugins-dir <DIR>   指定插件目录");
                println!("  lx-harness --run <JSON>          启动后执行一条命令，可重复，例如 {{\"cmd\":\"toggle-play\"}}");
                println!("  lx-harness <文件或文件夹>…        播放歌曲，导入文件夹或自定义源 (.js)");
                println!("  lx-harness lxmusic://…           打开链接，已在运行时交给原来的窗口");
                println!("  lx-harness -search=<关键词>       启动后搜索");
                println!("  lx-harness -play=\"type=songList&source=myList&name=<歌单>&index=1\"");
                println!("  lx-harness --window / --browser  用应用窗口 / 浏览器打开，不询问");
                println!("  lx-harness -hidden               启动后收在托盘");
                println!("  lx-harness -proxy-server=<主机:端口>  没有在设置里填写代理时使用");
                println!("  lx-harness --screenshot <FILE> [--screenshot-wait <毫秒>]  保存界面截图后退出");
                return;
            }
            "--hidden" | "-hidden" => hidden = true,
            other => {
                let proxy = other.strip_prefix("--proxy-server=").or_else(|| other.strip_prefix("-proxy-server="));
                if let Some(proxy) = proxy {
                    std::env::set_var("LX_PROXY", proxy);
                } else if ["lxmusic://", "-search=", "-play="].iter().any(|p| other.starts_with(p)) {
                    open.push(other.to_owned());
                } else if let (false, Ok(path)) = (other.starts_with('-'), std::path::absolute(other)) {
                    if path.exists() {
                        open.push(path.to_string_lossy().into_owned());
                    }
                }
            }
        }
        i += 1;
    }

    if !headless && screenshot_path.is_none() {
        enable_web = true;
    }

    if !headless && screenshot_path.is_none() {
        let lines: Vec<String> = commands.iter().map(|c| c.replace('\n', " ")).chain(open.iter().cloned()).collect();
        if hand_over(&lines) {
            return;
        }
    }

    journal::catch_panics();
    if mcp_stdio {
        lx_runtime::update::aside();
    }
    let mut kernel = Kernel::new(plugins_dir);
    kernel.mount_bundle(&OfficialPresetBundle);
    kernel.mount_runtime(Box::new(OfficialRuntime::new()));
    kernel.bootstrap();

    // Somebody opened the program itself, not a song or a link.
    let mut browser = start_in == Some("browser");
    if !headless && !hidden && start_in.is_none() && screenshot_path.is_none() && commands.is_empty() && open.is_empty() {
        let snap = kernel.snapshot("");
        browser = match snap.options.start_in.as_str() {
            "window" => false,
            "browser" => true,
            _ => {
                let Some((browser, keep)) = lx_shell_win32::ask_start(kernel.active_theme(), &snap.language) else {
                    kernel.shutdown();
                    return;
                };
                if keep {
                    let settings = serde_json::json!({ "start_in": if browser { "browser" } else { "window" } });
                    let _ = kernel.execute(KernelCommand::Options { action: lx_contract::OptionsAction::Set { settings } });
                }
                browser
            }
        };
    }

    if let Some(ref pid) = initial_preset {
        kernel.apply_preset(pid);
    }

    // A server without a sound card plays in the browser from the start.
    if headless && !mcp_stdio && kernel.is_fresh() && (std::env::var_os("LX_DOCKER").is_some() || !kernel.snapshot("").playback.host_sound) {
        let _ = kernel.execute(KernelCommand::ActivatePlugin { plugin_id: "audio.web-stream".into() });
    }

    for command in commands {
        let result = serde_json::from_str(&command).map_err(|e| e.to_string()).and_then(|c| kernel.execute(c));
        if let Err(e) = result {
            eprintln!("[lx-harness] 命令未执行: {e}");
        }
    }

    if headless {
        for link in open.drain(..) {
            let is_link = !std::path::Path::new(&link).is_absolute();
            let command = if is_link { KernelCommand::OpenLink { link } } else { KernelCommand::ImportLocalPaths { paths: vec![link], play: false } };
            if let Err(e) = kernel.execute(command) {
                eprintln!("[lx-harness] 未打开: {e}");
            }
        }
    }

    let kernel = Arc::new(Mutex::new(kernel));
    keep_running(kernel.clone());
    #[cfg(unix)]
    signals::on_end({
        let kernel = kernel.clone();
        move || shut_down(&kernel)
    });

    if mcp_stdio {
        let result = lx_mcp::run_mcp_stdio(kernel.clone());
        shut_down(&kernel);
        if let Err(e) = result {
            eprintln!("[lx-mcp] error: {}", e);
            std::process::exit(1);
        }
        return;
    }

    journal::note(&format!("启动 {}", env!("CARGO_PKG_VERSION")));
    spawn_open_api(kernel.clone(), "Open API".into());
    #[cfg(windows)]
    if !headless {
        lx_shell_web::window_does(|what| what.is_empty() && lx_shell_win32::bring());
        let _ = WINDOW_ENDS.set(lx_shell_win32::quit);
    }
    // The app connects to this server.
    #[cfg(target_os = "macos")]
    if mac::installed().is_some() {
        lx_shell_web::window_does(|what| what.is_empty() && mac::installed().is_some_and(|app| mac::bring(&app)));
    }
    #[cfg(target_os = "linux")]
    if start_in == Some("window") && !args.iter().any(|a| a == "--headless") && std::env::var_os("LX_DOCKER").is_none() {
        let result = spawn_web_shell(Arc::clone(&kernel), &bind_addr, "Linux · LX Music".into())
            .and_then(|server| match linux_window::run(&server.url) {
                // Nothing is lost: the same page works in the browser until the component is there.
                Err(e) if e == linux_window::MISSING => {
                    let how = [("apt", "sudo apt install libwebkit2gtk-4.1-0"), ("dnf", "sudo dnf install webkit2gtk4.1"), ("pacman", "sudo pacman -S webkit2gtk-4.1"), ("zypper", "sudo zypper install libwebkit2gtk-4_1-0")]
                        .into_iter()
                        .find(|(tool, _)| ["/usr/bin", "/bin"].iter().any(|dir| std::path::Path::new(dir).join(tool).is_file()))
                        .map_or(String::new(), |(_, line)| format!("在终端运行 {line}，再打开就有窗口了。"));
                    let note = format!("{e}，先在浏览器里打开。{how}");
                    eprintln!("[lx-harness] {note}\n[lx-harness] {}", server.url);
                    let _ = std::process::Command::new("notify-send").args(["LX Music", &note]).status();
                    linux_window::outside(&server.url);
                    loop {
                        std::thread::park();
                    }
                }
                other => other,
            });
        shut_down(&kernel);
        if let Err(e) = result {
            eprintln!("[lx-harness] 无法打开内置窗口，{e}");
            std::process::exit(1);
        }
        return;
    }
    if headless {
        let plat = if std::env::var("LX_DOCKER").is_ok() {
            "Docker · Web + MCP"
        } else {
            "Web + MCP Cross-Platform"
        };
        if let Err(e) = run_web_shell_blocking(kernel, &bind_addr, plat.into()) {
            eprintln!("[lx-harness] 启动失败: {}", e);
            journal::note(&format!("启动失败: {e}"));
            std::process::exit(1);
        }
        return;
    }

    let web_url = if enable_web {
        match spawn_web_shell(
            Arc::clone(&kernel),
            &bind_addr,
            "Windows Native + Web + MCP".into(),
        ) {
            Ok(handle) => Some(handle.url),
            Err(e) => {
                eprintln!("[lx-harness] Web/MCP HTTP 未启动: {}", e);
                None
            }
        }
    } else {
        None
    };

    let opts = Win32LaunchOptions {
        initial_view,
        web_url,
        screenshot_path,
        initial_preset,
        screenshot_wait: Duration::from_millis(screenshot_wait),
        open,
        hidden: hidden || browser,
        browser,
    };
    let result = run_win32_shell(kernel.clone(), opts);
    shut_down(&kernel);
    journal::note("窗口已退出");
    if let Err(e) = result {
        eprintln!("[lx-harness] Win32 壳启动失败: {}", e);
        std::process::exit(1);
    }
}
