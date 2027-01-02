//! Cross-platform pure-std Web & Docker UI Shell Plugin (`lx-shell-web`).
//!
//! Zero heavy web framework dependencies: runs on Windows, macOS, Linux, and Docker
//! with ~2–4 MiB overhead, serving the exact same `lx-kernel` plugin tree over HTTP/JSON.

#[cfg(any(target_os="android", windows, target_os="linux"))]
mod clip_mpv;
mod folders;
mod guard;
mod lean;
mod live;
mod api_port;
mod open_api;
mod sound;
pub use api_port::spawn_open_api;
pub use folders::offer as offer_folders;
use lx_contract::KernelCommand;
use lx_kernel::Kernel;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

const PAGES: &str = concat!(include_str!("lang.js"), include_str!("stage.js"), include_str!("sing.js"), include_str!("sound-out.js"), include_str!("film.js"), include_str!("desk.js"), include_str!("pages.js"), include_str!("lyrics.js"), "const EFFECT_KINDS = `", include_str!("../../lx-contract/assets/effect-kinds.tsv"), "`\n", include_str!("fuzzy.js"), "const MENU_TABLE = `", include_str!("../../lx-contract/assets/menu-icons.tsv"), "`\nconst ADVANCED_TABLE = `", include_str!("../../lx-contract/assets/settings-advanced.tsv"), "`\nconst SAME_WORDS = `", include_str!("../../lx-contract/assets/settings-words.tsv"), "`\nconst STARTERS = `", include_str!("../../lx-contract/assets/starters.tsv"), "`\n", include_str!("menu.js"), include_str!("market.js"), include_str!("join.js"), include_str!("../../../assets/hevc/bridge.js"), "\n", include_str!("../../../assets/hevc/ios-frame.js"), "\n", include_str!("inline-video.js"), "\n", include_str!("own.js"), include_str!("phone.js"));
const ICON: &[u8] = include_bytes!("../../../assets/icons/app.png");
const TOUCH: &[u8] = include_bytes!("../../../assets/icons/full.png");
/// Browsers keep the icon of an address for weeks, whatever the answer says. A new icon has a new address.
fn with_icons(page: &str) -> String {
    page.replace("/icon.png", &format!("/icon.png?v={:08x}", mark(ICON))).replace("/touch.png", &format!("/touch.png?v={:08x}", mark(TOUCH)))
}
fn mark(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193))
}
const UI_HTML: &str = include_str!("ui.html");
/// The same page in the script and styles of 2017, packed. `old/make.mjs` writes it. Boxes in cars have a web
/// view of that time, which nobody can update.
const OLD_PAGE: &[u8] = include_bytes!("old.html.gz");
/// The same for iPhones and iPads that stay on iOS 15, whose Safari cannot be updated by itself either.
const MID_PAGE: &[u8] = include_bytes!("mid.html.gz");
fn is_old(browser: &str) -> bool {
    let version = browser.split("Chrome/").nth(1).and_then(|v| v.split('.').next()?.parse::<u32>().ok());
    version.is_some_and(|v| v < 105)
}
/// Safari before 16.4, and every browser on an iPhone of that time. A page in an app says `Version/` only
/// because our apps put it there: an iPad calls itself a Mac.
fn is_mid(browser: &str) -> bool {
    if browser.contains("Chrome/") || !browser.contains("AppleWebKit/") {
        return false;
    }
    let after = |mark: &str| browser.split(mark).nth(1).and_then(|v| {
        let mut parts = v.split(|c: char| !c.is_ascii_digit());
        Some((parts.next()?.parse::<u32>().ok()?, parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0)))
    });
    after("iPhone OS ").or_else(|| after("CPU OS ")).or_else(|| after("Version/")).is_some_and(|v| v < (16, 4))
}
#[test]
fn old_browsers_have_a_page_of_their_own() {
    assert!(is_old("Mozilla/5.0 (Linux; Android 8.1.0; car Build/OPM1; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/61.0.3163.98 Safari/537.36"));
    assert!(!is_old("Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36") && !is_old("Version/18.0 Safari/605.1.15") && !is_old(""));
    let app = |system: &str| format!("Mozilla/5.0 (iPhone; CPU iPhone OS {system} like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 LXMusicApp/0.1.0");
    let pad = |version: &str| format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{version} LXMusicApp/0.1.0");
    assert!(is_mid(&app("15_0")) && is_mid(&app("15_8_3")) && is_mid(&app("16_3")) && is_mid(&app("15")) && is_mid(&pad("15.6")) && is_mid(&pad("16.3.1")));
    assert!(!is_mid(&app("16_4")) && !is_mid(&app("27_3_1")) && !is_mid(&pad("16.4")) && !is_mid(&pad("27.3")) && !is_mid("Mozilla/5.0 (Linux; Android 8.1.0; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/61.0.3163.98 Safari/537.36") && !is_mid("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) LXMusicApp") && !is_mid(""));
    let now: Vec<u8> = UI_HTML.bytes().chain(PAGES.bytes()).filter(|b| *b != b'\r').collect();
    assert_eq!(format!("{:08x}", mark(&now)), include_str!("old.mark").trim(), "the page changed: run node crates/lx-shell-web/old/make.mjs");
}

pub struct WebShellHandle {
    pub bind_addr: String,
    pub url: String,
}

/// What came of something the page asked of the window.
#[derive(Clone, Copy, PartialEq)]
pub enum Done {
    Yes,
    /// There was nothing to do, or nobody to do it.
    No,
    /// The system refused.
    Failed,
}
impl From<bool> for Done {
    fn from(done: bool) -> Self {
        if done { Done::Yes } else { Done::No }
    }
}
type Window = Box<dyn Fn(&str) -> Done + Send + Sync>;
static WINDOW: std::sync::OnceLock<Window> = std::sync::OnceLock::new();
/// Lets a page on this computer bring the window of the player to the front, or do to it what a shortcut
/// says (`min`, `toggle-hide`…). `act` says whether it could.
pub fn window_does<T: Into<Done>>(act: impl Fn(&str) -> T + Send + Sync + 'static) {
    let _ = WINDOW.set(Box::new(move |what| act(what).into()));
}

type Film = Box<dyn Fn(&serde_json::Value) -> Result<serde_json::Value, String> + Send + Sync>;
/// Sound of the page in the window of the app: who sends it, samples a second, and the samples.
pub type Loud = Box<dyn Fn(u64, u32, &[u8]) -> Result<(), String> + Send + Sync>;
static LOUD: std::sync::OnceLock<Loud> = std::sync::OnceLock::new();
pub fn hears(play: impl Fn(u64, u32, &[u8]) -> Result<(), String> + Send + Sync + 'static) {
    let _ = LOUD.set(Box::new(play));
}
static FILM: std::sync::OnceLock<Film> = std::sync::OnceLock::new();
/// The window around the page can show videos by itself. `act` does what the page asks and says how it goes.
pub fn film_does(act: impl Fn(&serde_json::Value) -> Result<serde_json::Value, String> + Send + Sync + 'static) {
    let _ = FILM.set(Box::new(act));
}

/// Spawn the Web/Docker Shell plugin on a background thread.
pub fn spawn_web_shell(
    kernel: Arc<Mutex<Kernel>>,
    bind_addr: &str,
    platform_label: String,
) -> Result<WebShellHandle, String> {
    let listener = TcpListener::bind(bind_addr)
        .map_err(|e| format!("无法监听 {}: {}", bind_addr, e))?;
    let local_addr = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| bind_addr.to_string());
    let url = format!("http://{}", local_addr.replace("0.0.0.0", "127.0.0.1"));

    thread::spawn(move || serve(listener, kernel, platform_label));

    Ok(WebShellHandle {
        bind_addr: local_addr,
        url,
    })
}

/// Run the Web/Docker Shell plugin in the foreground (for `--headless --web` / Docker).
pub fn run_web_shell_blocking(
    kernel: Arc<Mutex<Kernel>>,
    bind_addr: &str,
    platform_label: String,
) -> Result<(), String> {
    let listener = TcpListener::bind(bind_addr)
        .map_err(|e| format!("无法监听 {}: {}", bind_addr, e))?;
    let local_addr = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| bind_addr.to_string());
    println!(
        "[lx-shell-web] Web/Docker Shell 已启动: http://{}",
        local_addr.replace("0.0.0.0", "127.0.0.1")
    );
    serve(listener, kernel, platform_label);
    Ok(())
}

/// Answers for as long as the program runs. An iPhone takes the socket away from an app that sleeps, so
/// a broken one is opened again at the same place.
fn serve(mut listener: TcpListener, kernel: Arc<Mutex<Kernel>>, platform_label: String) {
    let place = listener.local_addr();
    let mut failed = 0u32;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                failed = 0;
                let (k, plat) = (Arc::clone(&kernel), platform_label.clone());
                thread::spawn(move || {
                    let _ = handle_client(stream, k, &plat);
                });
            }
            Err(_) => {
                failed += 1;
                thread::sleep(std::time::Duration::from_millis(50 * u64::from(failed.min(20))));
                if let (true, Ok(place)) = (failed > 2, &place) {
                    if let Ok(new) = TcpListener::bind(place) {
                        listener = new;
                    }
                }
            }
        }
    }
}

fn handle_client(
    mut stream: TcpStream,
    kernel: Arc<Mutex<Kernel>>,
    platform_label: &str,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }
    let method = parts[0];
    let target = parts[1];

    let mut video_header = false;
    let mut caller = guard::Caller::default();
    let mut content_length: usize = 0;
    let mut range = String::new();
    let mut browser = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            caller.header(k, v.trim());
            if k.eq_ignore_ascii_case("x-lx-video") && v.trim()=="1" { video_header = true; }
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("range") {
                range = v.trim().to_owned();
            } else if k.eq_ignore_ascii_case("user-agent") {
                browser = v.trim().to_owned();
            }
        }
    }

    #[cfg(any(target_os="android", windows, target_os="linux"))]
    if let Some(spec) = target.strip_prefix("/api/video/frames?") {
        let enabled = cfg!(target_os="android") || std::env::var("LX_NATIVE_MPV").as_deref()==Ok("1");
        if !enabled || method!="POST" || !video_header || !caller.at_home(stream.peer_addr().ok().map(|a|a.ip()))
            || !matches!(caller.check(method, "/api/video/frames", spec), guard::Verdict::Allow)
            || !(32..=8*1024*1024).contains(&content_length) {
            return write_response(&mut stream, "403 Forbidden", "text/plain", b"Local video only");
        }
        return clip_mpv::serve(&mut stream,&mut reader,spec,content_length);
    }
    let _ = video_header;
    let mut body = vec![0u8; content_length.min(1024 * 1024)];
    if content_length > 0 && content_length <= 1024 * 1024 {
        reader.read_exact(&mut body)?;
    } else {
        body.clear();
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    match caller.check(method, path, query) {
        guard::Verdict::Allow => {}
        guard::Verdict::SignIn(cookie) => {
            return stream.write_all(
                format!("HTTP/1.1 303 See Other\r\nLocation: /\r\nSet-Cookie: {cookie}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes(),
            );
        }
        guard::Verdict::Deny(status, text) => {
            return write_response(&mut stream, status, "text/plain; charset=utf-8", text.as_bytes());
        }
    }
    if method=="GET" && open_api::matches(path) {
        if !stream.peer_addr()?.ip().is_loopback() {
            return write_response(&mut stream,"403 Forbidden","text/plain",b"Local clients only");
        }
        return open_api::serve(&mut stream,kernel,platform_label,path,query,None);
    }

    if method == "POST" && ["/api/import-list", "/api/upload-lx-source", "/api/upload-font", "/api/upload-picture", "/api/upload-plugin", "/api/read-code", "/api/covers", "/api/command"].contains(&path) && content_length > body.len() {
        // Playlists of a whole library are large, and so are some scripts.
        let most = match path { "/api/upload-font" => 120, "/api/upload-picture" => 40, _ => 64 };
        if content_length > most * 1024 * 1024 {
            return write_response(&mut stream, "413 Payload Too Large", "text/plain; charset=utf-8", format!("文件超过 {most} MiB").as_bytes());
        }
        body = vec![0u8; content_length];
        reader.read_exact(&mut body)?;
    }

    // The device that asks, which has its own lists. Programs that name none are where the last command came from.
    let who = extract_query_param(query, "who").filter(|w| w.len() <= 32 && w.bytes().all(|b| b.is_ascii_alphanumeric()));
    let who = who.as_deref();
    match (method, path) {
        ("GET", "/api/export-list") => {
            let id = extract_query_param(query, "id").unwrap_or_default();
            let what = extract_query_param(query, "what").unwrap_or_default();
            let kind = match what.as_str() {
                "source" => "js".into(),
                "lyrics" => "lrc".into(),
                _ => extract_query_param(query, "kind").filter(|k| ["json", "txt", "csv"].contains(&k.as_str())).unwrap_or_else(|| "lxmc".into()),
            };
            let file = passing_file(&kind);
            let mut guard = lx_kernel::seen(&kernel, who);
            let snap = guard.snapshot(platform_label);
            let name = match what.as_str() {
                "settings" => "LX Music 设置".to_owned(),
                "source" => snap.sources.scripts.iter().find(|s| s.id == id).map_or_else(|| "音源".into(), |s| s.name.clone()),
                "lyrics" => snap.playback.current_track.as_ref().map_or_else(|| "歌词".into(), |t| format!("{} - {}", t.title, t.artist)),
                _ => snap.playlists.iter().find(|l| l.id == id).map_or_else(|| "LX Music 歌单".into(), |l| l.name.clone()),
            };
            let target = file.to_string_lossy().into_owned();
            let done = guard.execute(match (what.as_str(), id.is_empty()) {
                ("settings", _) => KernelCommand::Moving { action: lx_contract::MovingAction::SaveSettings { path: target } },
                ("source", _) => KernelCommand::ExportSource { plugin_id: id, target_path: target },
                ("lyrics", _) => KernelCommand::ExportCurrentLrc { target_path: target },
                (_, true) => KernelCommand::ExportBackup { target_path: target },
                (_, false) => KernelCommand::Lists { action: lx_contract::ListsAction::Export { list_id: id, path: target } },
            });
            drop(guard);
            let data = done.and_then(|_| std::fs::read(&file).map_err(|e| e.to_string()));
            let _ = std::fs::remove_file(&file);
            match data {
                Ok(data) => {
                    let name: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                    let kind = format!("application/octet-stream\r\nContent-Disposition: attachment; filename*=UTF-8''{name}.{kind}");
                    write_response(&mut stream, "200 OK", &kind, &data)
                }
                Err(e) => write_response(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
            }
        }
        ("POST", "/api/import-list") => {
            let file = passing_file("lxmc");
            let done = match std::fs::write(&file, &body) {
                Ok(()) => lx_kernel::seen(&kernel, who).execute(KernelCommand::Moving { action: lx_contract::MovingAction::File { path: file.to_string_lossy().into_owned() } }),
                Err(e) => Err(format!("保存上传文件失败: {e}")),
            };
            let _ = std::fs::remove_file(&file);
            let snap = lean::capture(&mut lx_kernel::seen(&kernel, who), platform_label);
            let payload = outcome(done, snap, &extract_query_param(query, "have").unwrap_or_default(), who.unwrap_or_default());
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &payload)
        }
        ("GET", "/") | ("GET", "/index.html") if is_old(&browser) => {
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8\r\nContent-Encoding: gzip", OLD_PAGE)
        }
        ("GET", "/") | ("GET", "/index.html") if is_mid(&browser) => {
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8\r\nContent-Encoding: gzip", MID_PAGE)
        }
        ("GET", "/") | ("GET", "/index.html") => {
            #[cfg(target_os = "ios")]
            let scripts = format!("{}\nlxVideoFrame = lxDirectFrame;", PAGES);
            #[cfg(not(target_os = "ios"))]
            let scripts = PAGES;
            #[cfg(target_os = "linux")]
            let (gtk, windowed);
            // Only the page in our own window has a picture behind it.
            #[cfg(target_os = "linux")]
            let scripts = if FILM.get().is_some() && query.split('&').any(|q| q == "lx-window" || q == "lx-gtk-canvas") {
                windowed = format!("{scripts}\nconst lxOwnScreen = true;");
                windowed.as_str()
            } else {
                scripts
            };
            #[cfg(target_os = "linux")]
            let scripts = if query.split('&').any(|q| q == "lx-gtk-canvas") {
                gtk = format!("{}\n{}", scripts, include_str!("../../../assets/hevc/gtk.js"));
                gtk.as_str()
            } else {
                scripts
            };
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", with_icons(UI_HTML).replacen("/*PAGES*/", &scripts, 1).as_bytes())
        }
        #[cfg(target_os = "linux")]
        ("GET", "/lx-gtk-hevc.js") => write_response(&mut stream, "200 OK", "application/javascript", include_bytes!("../../../assets/hevc/ios-worker.min.js")),
        ("GET", "/lx-mpv.js") => write_response(&mut stream, "200 OK", "application/javascript", include_bytes!("../../../assets/hevc/mpv-worker.js")),
        ("GET", "/icon.png" | "/favicon.ico") => write_response(&mut stream, "200 OK", "image/png", ICON),
        #[cfg(target_os = "ios")]
        ("GET", "/lx-hevc.js") => write_response(&mut stream, "200 OK", "application/javascript", include_bytes!("../../../assets/hevc/ios-worker.min.js")),
        #[cfg(not(target_os = "ios"))]
        ("GET", "/lx-hevc.js") => write_response(&mut stream, "200 OK", "application/javascript", include_bytes!("../../../assets/hevc/worker.min.js")),
        ("GET", "/touch.png") => write_response(&mut stream, "200 OK", "image/png", TOUCH),
        // What the tab of a page says that nobody looks at.
        ("GET", "/api/title") => {
            let snap = lx_kernel::seen(&kernel, who).snapshot(platform_label);
            let track = snap.playback.current_track.as_ref();
            let json = serde_json::json!({ "title": track.map(|t| &t.title), "artist": track.map(|t| &t.artist) });
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", json.to_string().as_bytes())
        }
        ("GET", "/manifest.json") => {
            let text = r##"{"name":"LX Music","short_name":"LX Music","start_url":"/","display":"standalone","background_color":"#1C1C1E","theme_color":"#1C1C1E","icons":[{"src":"/icon.png","sizes":"512x512","type":"image/png"},{"src":"/touch.png","sizes":"192x192","type":"image/png","purpose":"maskable"}]}"##;
            write_response(&mut stream, "200 OK", "application/manifest+json; charset=utf-8", with_icons(text).as_bytes())
        }
        // Visibility is per device, never the device of the last command.
        // It needs neither an expensive snapshot nor a playback command.
        ("POST", "/api/catalog-view") => {
            let page = extract_query_param(query, "page");
            let (Some(id), Some(name @ ("search" | "songlist" | "other"))) = (who, page.as_deref()) else {
                return write_response(&mut stream, "400 Bad Request", "text/plain", b"Invalid view");
            };
            {
                let mut guard = lx_kernel::seen(&kernel, Some(id));
                let current = match lean::catalog_order(who, query) {
                    Ok(Some((epoch, seq))) => guard.accept_catalog_view(epoch, seq),
                    Ok(None) => true,
                    Err(()) => false,
                };
                if current {
                    guard.catalog_view(lx_contract::CatalogView::from_page(name));
                }
            }
            write_response(&mut stream, "204 No Content", "text/plain", b"")
        }
        ("GET", "/api/snapshot") => {
            let init = who.is_some() && extract_query_param(query, "init").as_deref() == Some("1");
            let snap = {
                let mut guard = lx_kernel::seen(&kernel, who);
                let snap = lean::capture(&mut guard, platform_label);
                if init {
                    guard.advance_catalog_epoch(snap.web_seq);
                }
                snap
            };
            let have = extract_query_param(query, "have").unwrap_or_default();
            let json = if have.is_empty() { serde_json::to_vec(&snap).unwrap_or_default() } else { lean::state(snap, &have, who.unwrap_or_default()) };
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &json)
        }
        ("GET", "/live") => write_response(&mut stream, "200 OK", "text/html; charset=utf-8", live::PAGE.as_bytes()),
        ("GET", "/api/live") => {
            let snap = lx_kernel::seen(&kernel, who).snapshot(platform_label);
            let all = live::state(&snap, &extract_query_param(query, "have").unwrap_or_default(), &extract_query_param(query, "locale").unwrap_or_default());
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", all.to_string().as_bytes())
        }
        ("GET" | "HEAD", "/api/theme-picture") => {
            let id = extract_query_param(query, "id").unwrap_or_default();
            let still = extract_query_param(query, "still").is_some();
            if let Some((path, mime)) = kernel.lock().unwrap().theme_film(&id).filter(|_| !still) {
                return sound::send(&mut stream, Some(sound::file(path, mime)), &range, method == "HEAD");
            }
            let guard = kernel.lock().unwrap();
            let picture = if still { guard.theme_still(&id) } else { guard.theme_picture(&id) };
            let blur = extract_query_param(query, "blur").and_then(|n| n.parse().ok()).filter(|n| (1..=100).contains(n));
            let soften = blur.and_then(|_| guard.soft_picture());
            drop(guard);
            if let Some(blur) = blur {
                return match picture.zip(soften).and_then(|(raw, soften)| soften(&raw, blur)) {
                    Some(picture) => write_kept(&mut stream, "200 OK", "image/jpeg", "private, max-age=600", &picture),
                    None => write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found"),
                };
            }
            match picture {
                Some(picture) => write_response(&mut stream, "200 OK", "image/jpeg", &picture),
                None => write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found"),
            }
        }
        // How loud the microphone is, for the meter beside its name.
        ("GET", "/api/microphone") => {
            stream.set_write_timeout(Some(std::time::Duration::from_secs(5)))?;
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
            loop {
                let level = kernel.lock().unwrap().microphone();
                stream.write_all(format!("data: {}\n\n", level.map_or("null".into(), |v| v.to_string())).as_bytes())?;
                thread::sleep(std::time::Duration::from_millis(if level.is_some() { 60 } else { 500 }));
            }
        }
        ("GET", "/api/spectrum") => {
            // An event for every change until the page closes the connection.
            stream.set_write_timeout(Some(std::time::Duration::from_secs(5)))?;
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
            let (mut last, mut quiet) = (None, 0);
            loop {
                let bars = kernel.lock().unwrap().spectrum().unwrap_or_default();
                quiet += 1;
                if last.as_ref() != Some(&bars) {
                    stream.write_all(format!("data: {}\n\n", serde_json::to_string(&bars).unwrap_or_default()).as_bytes())?;
                    (last, quiet) = (Some(bars), 0);
                } else if quiet % 40 == 0 {
                    // Tells whether anybody is still there.
                    stream.write_all(b": quiet\n\n")?;
                }
                thread::sleep(std::time::Duration::from_millis(if quiet > 20 { 250 } else { 45 }));
            }
        }
        ("GET", "/api/cover") => {
            let of = extract_query_param(query, "of").unwrap_or_default();
            let snap = lx_kernel::seen(&kernel, who).snapshot(platform_label);
            if !of.is_empty() {
                let listed = lean::listed(&snap, &of);
                let ask = if listed { kernel.lock().unwrap().song_picture() } else { None };
                return match ask.and_then(|ask| ask(&of)) {
                    Some(picture) => write_kept(&mut stream, "200 OK", "image/jpeg", "private, max-age=3600", &picture),
                    // A file without a picture is not read again for every look.
                    None => write_kept(&mut stream, "404 Not Found", "text/plain; charset=utf-8", if listed { "private, max-age=600" } else { "no-store" }, b"Not Found"),
                };
            }
            match lean::cover(&snap) {
                Some(picture) => write_response(&mut stream, "200 OK", "image/bmp", &picture),
                None => write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found"),
            }
        }
        // The colours of a cover for the top of a page. Without an address: of the song that plays.
        ("GET", "/api/tone") => {
            let cover = extract_query_param(query, "cover").unwrap_or_default();
            let found = if cover.is_empty() {
                // The song may have changed since the page asked.
                let song = extract_query_param(query, "song").unwrap_or_default();
                let snap = lx_kernel::seen(&kernel, who).snapshot(platform_label);
                let same = song.is_empty() || snap.playback.current_track.as_ref().is_some_and(|t| t.id == song);
                snap.artwork.filter(|_| same).map(|a| lx_contract::tones(&a))
            } else {
                let mut guard = lx_kernel::seen(&kernel, who);
                let ask = if !cover.starts_with("file:") || lean::listed(&guard.snapshot(platform_label), &cover) { guard.tones() } else { None };
                drop(guard);
                ask.and_then(|ask| ask(&cover))
            };
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &serde_json::to_vec(&found).unwrap_or_default())
        }
        ("GET", "/api/lang") => {
            let table = lx_contract::lang::table(&extract_query_param(query, "base").unwrap_or_default());
            let status = if table.is_some() { "200 OK" } else { "404 Not Found" };
            write_response(&mut stream, status, "text/plain; charset=utf-8", table.unwrap_or_default().as_bytes())
        }
        ("GET", "/api/queue") => {
            let ask = |key: &str| extract_query_param(query, key).and_then(|n| n.parse().ok());
            let find = extract_query_param(query, "find").unwrap_or_default();
            let kernel = kernel.lock().unwrap();
            let queue = if find.trim().is_empty() { kernel.queue(ask("first"), ask("count").unwrap_or(100)) } else { kernel.find_in_queue(&find, ask("count").unwrap_or(100)) };
            drop(kernel);
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &serde_json::to_vec(&queue).unwrap_or_default())
        }
        ("GET", "/api/folders") => {
            let ask = |key: &str| extract_query_param(query, key).unwrap_or_default();
            let found = folders::list(&ask("path"), &ask("want"), ask("strict") == "1");
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", found.to_string().as_bytes())
        }
        ("POST", "/api/folders") => {
            let made: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let made = folders::create(made["path"].as_str().unwrap_or_default(), made["name"].as_str().unwrap_or_default());
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", made.to_string().as_bytes())
        }
        ("GET", "/api/plugin-guide") => write_response(&mut stream, "200 OK", "text/plain; charset=utf-8", lx_contract::PLUGIN_GUIDE.as_bytes()),
        ("GET", "/api/plugin-file") => {
            let rel = extract_query_param(query, "path").unwrap_or_default();
            let res = kernel.lock().unwrap().read_plugin_source(&rel);
            match res {
                Ok(content) => {
                    let payload = serde_json::to_vec(&serde_json::json!({
                        "ok": true,
                        "path": rel,
                        "content": content
                    }))
                    .unwrap_or_default();
                    write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &payload)
                }
                Err(err) => {
                    let payload = serde_json::to_vec(&serde_json::json!({
                        "ok": false,
                        "error": err
                    }))
                    .unwrap_or_default();
                    write_response(&mut stream, "400 Bad Request", "application/json; charset=utf-8", &payload)
                }
            }
        }
        // The video of a plugin, in the window on this computer. Pages elsewhere show it themselves.
        ("POST", "/api/screen") => {
            let film = FILM.get().filter(|_| stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback()));
            let asked = serde_json::from_slice(&body).unwrap_or_default();
            let said = film.map_or_else(|| Err("这里没有播放窗口".to_owned()), |act| act(&asked)).unwrap_or_else(|e| serde_json::json!({ "open": false, "error": e }));
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", said.to_string().as_bytes())
        }
        // The page in the window of the app is heard from the chosen device.
        ("POST", "/api/loud") => {
            // `LOUD` is only there on systems where the window of the app is a web view.
            let near = caller.in_app && stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback());
            let number = |name: &str| extract_query_param(query, name).and_then(|v| v.parse::<u64>().ok()).unwrap_or_default();
            match LOUD.get().filter(|_| near).ok_or_else(|| "只有应用自己的窗口能这样出声".to_owned()).and_then(|play| play(number("from"), number("rate") as u32, &body)) {
                Ok(()) => stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n"),
                Err(e) => write_response(&mut stream, "409 Conflict", "text/plain; charset=utf-8", e.as_bytes()),
            }
        }
        // Only for who sits in front of this computer: others would not see the window.
        ("GET" | "POST", "/api/window") => {
            let window = WINDOW.get().filter(|_| stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback()));
            let what = extract_query_param(query, "do").unwrap_or_default();
            let done = window.map_or(Done::No, |act| if method == "GET" { Done::Yes } else { act(&what) });
            let mut said = serde_json::json!({ "ok": done == Done::Yes });
            if done == Done::Failed {
                said["failed"] = true.into();
            }
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", said.to_string().as_bytes())
        }
        ("POST", "/api/command") => {
            let parsed = serde_json::from_slice::<KernelCommand>(&body);
            match parsed {
                Ok(cmd) => {
                    let mut guard = lx_kernel::seen(&kernel, who);
                    // A later view changes visibility, not the user's query. A later
                    // search or document must win before plugins or history see it.
                    let search_view = if let KernelCommand::SearchOnline { search_lists, .. } = &cmd {
                        use lx_kernel::CatalogSearch;
                        let order = match lean::catalog_order(who, query) {
                            Ok(Some((epoch, seq))) => guard.accept_catalog_search(epoch, seq),
                            Ok(None) => CatalogSearch::KeepView,
                            Err(()) => CatalogSearch::Superseded,
                        };
                        match order {
                            CatalogSearch::Superseded => {
                                drop(guard);
                                return write_response(&mut stream, "200 OK", "application/json; charset=utf-8", br#"{"ok":false,"superseded":true}"#);
                            }
                            CatalogSearch::KeepView => None,
                            CatalogSearch::UpdateView => Some(if *search_lists {
                                lx_contract::CatalogView::Search
                            } else {
                                lx_contract::CatalogView::Other
                            }),
                        }
                    } else {
                        None
                    };
                    // The page in the window of the app on this computer may do what the window may.
                    let near = caller.in_app && WINDOW.get().is_some() && stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback());
                    let refused = match &cmd {
                        KernelCommand::Options { action } if !near => action.from_afar(),
                        // Who sits elsewhere would not see the folder. It says where to look instead.
                        KernelCommand::RevealPlugin { plugin_id } if std::env::var_os("LX_DOCKER").is_some() || !stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback()) => {
                            guard.plugin_place(plugin_id).and_then(|(path, _)| Err(format!("只能在运行播放器的电脑上打开。位置：{}", path.display())))
                        }
                        // Programs run on this computer: who sits at it decides.
                        KernelCommand::AllowProgram { allow: true, .. } if !caller.at_home(stream.peer_addr().ok().map(|a| a.ip())) => Err("只能在运行播放器的电脑上允许".into()),
                        KernelCommand::Record { action: lx_contract::RecordAction::Reveal } if std::env::var_os("LX_DOCKER").is_some() || !stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback()) => {
                            Err(format!("只能在运行播放器的电脑上打开。位置：{}", guard.snapshot(platform_label).record.folder))
                        }
                        _ => Ok(()),
                    };
                    // Directory scans can block on a network drive. Only this request
                    // waits for the answer. Capture its snapshot after the worker commits.
                    let asking = matches!(&cmd, KernelCommand::Lists { action: lx_contract::ListsAction::AskRemove { .. } });
                    let relocating = matches!(&cmd, KernelCommand::Lists { action: lx_contract::ListsAction::Relocate { .. } });
                    if relocating { drop(guard.pending_relocation()); }
                    let mut exec_res = refused.and_then(|()| guard.execute(cmd));
                    // Only show the shelf after begin() clears the old cards.
                    // When hidden, clear() deliberately preserves that state.
                    if let (Ok(_), Some(view)) = (&exec_res, search_view) {
                        guard.catalog_view(view);
                    }
                    let confirmation = if asking && exec_res.is_ok() { guard.removal_confirmation() } else { None };
                    if relocating && exec_res.is_ok() {
                        if let Some(receipt) = guard.pending_relocation() {
                            drop(guard);
                            exec_res = receipt.recv().unwrap_or_else(|_| Err("文件查找已中断".into()));
                            guard = lx_kernel::seen(&kernel, who);
                        }
                    }
                    let snap = lean::capture(&mut guard, platform_label);
                    drop(guard);
                    let payload = command_outcome(exec_res, confirmation, snap, &extract_query_param(query, "have").unwrap_or_default(), who.unwrap_or_default());
                    write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &payload)
                }
                Err(e) => {
                    let payload = serde_json::to_vec(&serde_json::json!({
                        "ok": false,
                        "error": format!("无效指令: {}", e)
                    }))
                    .unwrap_or_default();
                    write_response(&mut stream, "400 Bad Request", "application/json; charset=utf-8", &payload)
                }
            }
        }
        // What plugins and the player offer to other programs, by name.
        ("GET", "/api/interfaces") => {
            let all = kernel.lock().unwrap().interfaces();
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &serde_json::to_vec(&all).unwrap_or_default())
        }
        ("POST", "/api/call") => {
            let asked = serde_json::from_slice::<serde_json::Value>(&body).ok().filter(|v| v["name"].is_string());
            // The kernel is free while they work: they may need it.
            let ask = kernel.lock().unwrap().caller();
            let said = match (asked, ask) {
                (Some(mut v), Some(ask)) => {
                    let args = Some(v["args"].take()).filter(|a| !a.is_null()).unwrap_or_else(|| serde_json::json!({}));
                    ask(v["name"].as_str().unwrap_or_default(), args)
                }
                _ => Err("要写 { \"name\": 接口名, \"args\": 参数 }".into()),
            };
            let payload = match said {
                Ok(result) => serde_json::json!({ "ok": true, "result": result }),
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &serde_json::to_vec(&payload).unwrap_or_default())
        }
        ("POST", "/mcp") => {
            let raw = String::from_utf8_lossy(&body);
            match lx_mcp::handle_mcp_request(&kernel, &raw) {
                Some(resp) => {
                    write_response(&mut stream, "200 OK", "application/json; charset=utf-8", resp.as_bytes())
                }
                None => write_response(&mut stream, "202 Accepted", "application/json", b""),
            }
        }
        ("GET" | "HEAD", "/api/audio") => {
            let sound = extract_query_param(query, "sound").and_then(|n| n.parse().ok()).unwrap_or_default();
            let open = kernel.lock().unwrap().sound(sound);
            sound::send(&mut stream, open, &range, method == "HEAD")
        }
        ("POST", "/api/covers") => {
            let wanted: Vec<String> = serde_json::from_slice(&body).unwrap_or_default();
            let ask = kernel.lock().unwrap().find_covers();
            let found = ask.map(|ask| ask(&wanted[..wanted.len().min(100)])).unwrap_or_default();
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &serde_json::to_vec(&found).unwrap_or_default())
        }
        ("GET", "/api/fonts") => {
            let list = kernel.lock().unwrap().fonts();
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &serde_json::to_vec(&list()).unwrap_or_default())
        }
        ("GET" | "HEAD", "/api/font") => {
            let file = extract_query_param(query, "id").and_then(|id| kernel.lock().unwrap().font_file(&id));
            sound::send(&mut stream, file.map(|path| sound::file(path, "font/sfnt")), &range, method == "HEAD")
        }
        ("POST", "/api/upload-font") => {
            let name = extract_query_param(query, "name").unwrap_or_default().to_ascii_lowercase();
            let ending = ["ttf", "otf", "ttc"].into_iter().find(|e| name.ends_with(&format!(".{e}"))).unwrap_or("bin");
            let path = std::env::temp_dir().join(format!("lx-font-{}-{:p}.{ending}", std::process::id(), &body));
            let written = std::fs::write(&path, &body).map_err(|e| format!("保存字体失败：{e}"));
            let mut guard = lx_kernel::seen(&kernel, who);
            let done = written.and_then(|()| guard.execute(KernelCommand::Font { action: lx_contract::FontAction::Import { path: path.to_string_lossy().into_owned(), apply: extract_query_param(query, "apply").as_deref() != Some("0") } }));
            let snap = lean::capture(&mut guard, platform_label);
            drop(guard);
            let _ = std::fs::remove_file(&path);
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &outcome(done, snap, &extract_query_param(query, "have").unwrap_or_default(), who.unwrap_or_default()))
        }
        // The picture behind the window, from the device that shows the page.
        ("POST", "/api/upload-picture") => {
            let path = std::env::temp_dir().join(format!("lx-picture-{}-{:p}.bin", std::process::id(), &body));
            let written = std::fs::write(&path, &body).map_err(|e| format!("无法保存背景: {e}"));
            let mut guard = lx_kernel::seen(&kernel, who);
            let done = written.and_then(|()| guard.execute(KernelCommand::Appearance { action: lx_contract::AppearanceAction::Picture { path: path.to_string_lossy().into_owned() } }));
            let snap = lean::capture(&mut guard, platform_label);
            drop(guard);
            let _ = std::fs::remove_file(&path);
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &outcome(done, snap, &extract_query_param(query, "have").unwrap_or_default(), who.unwrap_or_default()))
        }
        // What a code to scan says, in a photo or a picture of the camera.
        ("POST", "/api/read-code") => {
            let read = kernel.lock().unwrap().code_reader();
            match read.ok_or("没有可以识别二维码的功能".to_owned()).and_then(|read| read(&body)) {
                Ok(text) => write_response(&mut stream, "200 OK", "text/plain; charset=utf-8", text.unwrap_or_default().as_bytes()),
                Err(e) => write_response(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
            }
        }
        ("POST", "/api/upload-plugin") => {
            let name = extract_query_param(query, "name").unwrap_or_default();
            let mut guard = lx_kernel::seen(&kernel, who);
            let done = guard.take_package(&body, &name);
            let snap = lean::capture(&mut guard, platform_label);
            drop(guard);
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &outcome(done, snap, &extract_query_param(query, "have").unwrap_or_default(), who.unwrap_or_default()))
        }
        ("GET", "/api/plugin-check") => {
            let checked = kernel.lock().unwrap().check_plugin(&extract_query_param(query, "id").unwrap_or_default());
            let told = match checked {
                Ok(check) => serde_json::json!({ "ok": true, "check": check }),
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", told.to_string().as_bytes())
        }
        ("GET", "/api/plugin-package") => {
            let id = extract_query_param(query, "id").unwrap_or_default();
            let guard = kernel.lock().unwrap();
            let (made, name) = (guard.package_of(&id), guard.package_name(&id));
            drop(guard);
            match made {
                Ok((_, data)) => write_response(&mut stream, "200 OK", &format!("application/octet-stream\r\nContent-Disposition: attachment; filename=\"{name}\""), &data),
                Err(e) => write_response(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
            }
        }
        // A plugin's video under the name the decoder of Apple knows, for the app on this device.
        ("GET" | "HEAD", "/api/episode") => {
            let url = extract_query_param(query, "url").unwrap_or_default();
            if !stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback()) {
                return write_response(&mut stream, "403 Forbidden", "text/plain; charset=utf-8", b"");
            }
            let open = kernel.lock().unwrap().episode(&url, query.split('&').any(|q| q == "always"));
            match open.map_or(Ok(None), |open| open()) {
                Ok(Some(film)) => sound::send(&mut stream, Some(Box::new(move || Ok(film))), &range, method == "HEAD"),
                // It is fine as it is.
                Ok(None) => write_response(&mut stream, "302 Found", &format!("text/plain\r\nCache-Control: no-store\r\nLocation: {url}"), b""),
                Err(e) => write_response(&mut stream, "502 Bad Gateway", "text/plain; charset=utf-8", e.as_bytes()),
            }
        }
        ("GET" | "HEAD", "/api/film") => {
            let song = extract_query_param(query, "song").unwrap_or_default();
            let open = kernel.lock().unwrap().film(&song);
            sound::send(&mut stream, open, &range, method == "HEAD")
        }
        ("POST", "/api/heard") => {
            // Comes every second, so nothing goes back.
            match serde_json::from_slice(&body) {
                Ok(report) => {
                    let _ = kernel.lock().unwrap().execute(KernelCommand::Heard { report });
                    stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                }
                Err(e) => write_response(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", e.to_string().as_bytes()),
            }
        }
        ("POST", "/api/upload-lx-source") => {
            let raw_name = extract_query_param(query, "name").unwrap_or_else(|| "lx-source.js".into());
            let safe_name: String = raw_name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
                .collect();
            let fname = if safe_name.to_ascii_lowercase().ends_with(".js") {
                safe_name
            } else {
                format!("{}.js", safe_name)
            };
            let tmp_dir = std::env::temp_dir().join("lx-harness-upload");
            let _ = std::fs::create_dir_all(&tmp_dir);
            let tmp_path = tmp_dir.join(&fname);
            match std::fs::write(&tmp_path, &body) {
                Ok(()) => {
                    let mut guard = lx_kernel::seen(&kernel, who);
                    let exec_res = guard.execute(KernelCommand::ImportLxSourceScript {
                        path: tmp_path.to_string_lossy().into_owned(),
                    });
                    let _ = std::fs::remove_file(&tmp_path);
                    let snap = lean::capture(&mut guard, platform_label);
                    drop(guard);
                    let payload = outcome(exec_res, snap, &extract_query_param(query, "have").unwrap_or_default(), who.unwrap_or_default());
                    write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &payload)
                }
                Err(e) => {
                    let payload = serde_json::to_vec(&serde_json::json!({
                        "ok": false,
                        "error": format!("保存上传脚本失败: {}", e)
                    }))
                    .unwrap_or_default();
                    write_response(&mut stream, "500 Internal Server Error", "application/json; charset=utf-8", &payload)
                }
            }
        }
        ("GET", "/health") => {
            write_response(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#)
        }
        _ => write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found"),
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    write_kept(stream, status, content_type, "no-store", body)
}
/// The same with how long a browser may keep it.
fn write_kept(stream: &mut TcpStream, status: &str, content_type: &str, keep: &str, body: &[u8]) -> std::io::Result<()> {
    let header = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: {keep}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

/// A file of its own for something on its way between a browser and the library.
fn passing_file(kind: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("lx-harness-{}-{n}.{kind}", std::process::id()))
}

/// What a command did, with the state after it.
fn outcome(done: Result<String, String>, snap: lean::Snapshot, have: &str, who: &str) -> Vec<u8> {
    command_outcome(done, None, snap, have, who)
}

fn command_outcome(done: Result<String, String>, confirmation: Option<String>, snap: lean::Snapshot, have: &str, who: &str) -> Vec<u8> {
    let head = match done {
        Ok(message) if confirmation.is_some() => serde_json::json!({ "ok": true, "message": message, "confirmation": confirmation }),
        Ok(message) => serde_json::json!({ "ok": true, "message": message }),
        Err(error) => serde_json::json!({ "ok": false, "error": error }),
    };
    let mut out = head.to_string().into_bytes();
    out.pop();
    out.extend(b",\"snapshot\":");
    out.extend(if have.is_empty() { serde_json::to_vec(&snap).unwrap_or_default() } else { lean::state(snap, have, who) });
    out.push(b'}');
    out
}

fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
