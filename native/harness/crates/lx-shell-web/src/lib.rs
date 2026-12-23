//! Cross-platform pure-std Web & Docker UI Shell Plugin (`lx-shell-web`).
//!
//! Zero heavy web framework dependencies: runs on Windows, macOS, Linux, and Docker
//! with ~2–4 MiB overhead, serving the exact same `lx-kernel` plugin tree over HTTP/JSON.

mod folders;
mod guard;
mod lean;
mod api_port;
mod open_api;
mod sound;
pub use api_port::spawn_open_api;
use lx_contract::KernelCommand;
use lx_kernel::Kernel;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

const PAGES: &str = concat!(include_str!("lang.js"), include_str!("stage.js"), include_str!("sing.js"), include_str!("desk.js"), include_str!("pages.js"), "const EFFECT_KINDS = `", include_str!("../../lx-contract/assets/effect-kinds.tsv"), "`\n", include_str!("fuzzy.js"), "const MENU_TABLE = `", include_str!("../../lx-contract/assets/menu-icons.tsv"), "`\n", include_str!("menu.js"));
const ICON: &[u8] = include_bytes!("../../../assets/icons/app.png");
const TOUCH: &[u8] = include_bytes!("../../../assets/icons/full.png");
/// Browsers keep the icon of an address for weeks, whatever the answer says. A new icon has a new address.
fn with_icons(page: &str) -> String {
    let mark = |bytes: &[u8]| bytes.iter().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193));
    page.replace("/icon.png", &format!("/icon.png?v={:08x}", mark(ICON))).replace("/touch.png", &format!("/touch.png?v={:08x}", mark(TOUCH)))
}
const UI_HTML: &str = include_str!("ui.html");

pub struct WebShellHandle {
    pub bind_addr: String,
    pub url: String,
}

type Window = Box<dyn Fn(&str) -> bool + Send + Sync>;
static WINDOW: std::sync::OnceLock<Window> = std::sync::OnceLock::new();
/// Lets a page on this computer bring the window of the player to the front, or do to it what a shortcut
/// says (`min`, `toggle-hide`…). `act` says whether it could.
pub fn window_does(act: impl Fn(&str) -> bool + Send + Sync + 'static) {
    let _ = WINDOW.set(Box::new(act));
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

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let k = Arc::clone(&kernel);
            let plat = platform_label.clone();
            thread::spawn(move || {
                let _ = handle_client(stream, k, &plat);
            });
        }
    });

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
    for stream in listener.incoming().flatten() {
        let k = Arc::clone(&kernel);
        let plat = platform_label.clone();
        thread::spawn(move || {
            let _ = handle_client(stream, k, &plat);
        });
    }
    Ok(())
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

    let mut caller = guard::Caller::default();
    let mut content_length: usize = 0;
    let mut range = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            caller.header(k, v.trim());
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("range") {
                range = v.trim().to_owned();
            }
        }
    }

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

    if method == "POST" && ["/api/import-list", "/api/upload-lx-source", "/api/command"].contains(&path) && content_length > body.len() {
        // Playlists of a whole library are large, and so are some scripts.
        if content_length > 64 * 1024 * 1024 {
            return write_response(&mut stream, "413 Payload Too Large", "text/plain; charset=utf-8", "文件超过 64 MiB".as_bytes());
        }
        body = vec![0u8; content_length];
        reader.read_exact(&mut body)?;
    }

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
            let mut guard = kernel.lock().unwrap();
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
                Ok(()) => kernel.lock().unwrap().execute(KernelCommand::Moving { action: lx_contract::MovingAction::File { path: file.to_string_lossy().into_owned() } }),
                Err(e) => Err(format!("保存上传文件失败: {e}")),
            };
            let _ = std::fs::remove_file(&file);
            let snap = kernel.lock().unwrap().snapshot(platform_label);
            let payload = outcome(done, snap, &extract_query_param(query, "have").unwrap_or_default());
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &payload)
        }
        ("GET", "/") | ("GET", "/index.html") => {
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", with_icons(UI_HTML).replacen("/*PAGES*/", PAGES, 1).as_bytes())
        }
        ("GET", "/icon.png" | "/favicon.ico") => write_response(&mut stream, "200 OK", "image/png", ICON),
        ("GET", "/touch.png") => write_response(&mut stream, "200 OK", "image/png", TOUCH),
        // What the tab of a page says that nobody looks at.
        ("GET", "/api/title") => {
            let snap = kernel.lock().unwrap().snapshot(platform_label);
            let track = snap.playback.current_track.as_ref();
            let json = serde_json::json!({ "title": track.map(|t| &t.title), "artist": track.map(|t| &t.artist) });
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", json.to_string().as_bytes())
        }
        ("GET", "/manifest.json") => {
            let text = r##"{"name":"LX Music","short_name":"LX Music","start_url":"/","display":"standalone","background_color":"#1C1C1E","theme_color":"#1C1C1E","icons":[{"src":"/icon.png","sizes":"512x512","type":"image/png"},{"src":"/touch.png","sizes":"192x192","type":"image/png","purpose":"maskable"}]}"##;
            write_response(&mut stream, "200 OK", "application/manifest+json; charset=utf-8", with_icons(text).as_bytes())
        }
        ("GET", "/api/snapshot") => {
            let snap = kernel.lock().unwrap().snapshot(platform_label);
            let have = extract_query_param(query, "have").unwrap_or_default();
            let json = if have.is_empty() { serde_json::to_vec(&snap).unwrap_or_default() } else { lean::state(snap, &have) };
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", &json)
        }
        ("GET", "/api/theme-picture") => {
            let id = extract_query_param(query, "id").unwrap_or_default();
            let picture = kernel.lock().unwrap().theme_picture(&id);
            match picture {
                Some(picture) => write_response(&mut stream, "200 OK", "image/jpeg", &picture),
                None => write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found"),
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
                    write!(stream, "data: {}\n\n", serde_json::to_string(&bars).unwrap_or_default())?;
                    (last, quiet) = (Some(bars), 0);
                } else if quiet % 40 == 0 {
                    // Tells whether anybody is still there.
                    stream.write_all(b": quiet\n\n")?;
                }
                thread::sleep(std::time::Duration::from_millis(if quiet > 20 { 250 } else { 45 }));
            }
        }
        ("GET", "/api/cover") => {
            let snap = kernel.lock().unwrap().snapshot(platform_label);
            match lean::cover(&snap) {
                Some(picture) => write_response(&mut stream, "200 OK", "image/bmp", &picture),
                None => write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", b"Not Found"),
            }
        }
        ("GET", "/api/lang") => {
            let table = lx_contract::lang::table(&extract_query_param(query, "base").unwrap_or_default());
            let status = if table.is_some() { "200 OK" } else { "404 Not Found" };
            write_response(&mut stream, status, "text/plain; charset=utf-8", table.unwrap_or_default().as_bytes())
        }
        ("GET", "/api/queue") => {
            let ask = |key: &str| extract_query_param(query, key).and_then(|n| n.parse().ok());
            let queue = kernel.lock().unwrap().queue(ask("first"), ask("count").unwrap_or(100));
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
        // Only for who sits in front of this computer: others would not see the window.
        ("GET" | "POST", "/api/window") => {
            let window = WINDOW.get().filter(|_| stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback()));
            let what = extract_query_param(query, "do").unwrap_or_default();
            let done = window.is_some_and(|act| method == "GET" || act(&what));
            write_response(&mut stream, "200 OK", "application/json; charset=utf-8", format!("{{\"ok\":{done}}}").as_bytes())
        }
        ("POST", "/api/command") => {
            let parsed = serde_json::from_slice::<KernelCommand>(&body);
            match parsed {
                Ok(cmd) => {
                    let mut guard = kernel.lock().unwrap();
                    // The page in the window of the app on this computer may do what the window may.
                    let near = caller.in_app && WINDOW.get().is_some() && stream.peer_addr().is_ok_and(|a| a.ip().to_canonical().is_loopback());
                    let refused = match &cmd {
                        KernelCommand::Options { action } if !near => action.from_afar(),
                        _ => Ok(()),
                    };
                    let exec_res = refused.and_then(|()| guard.execute(cmd));
                    let snap = guard.snapshot(platform_label);
                    drop(guard);
                    let payload = outcome(exec_res, snap, &extract_query_param(query, "have").unwrap_or_default());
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
                    let mut guard = kernel.lock().unwrap();
                    let exec_res = guard.execute(KernelCommand::ImportLxSourceScript {
                        path: tmp_path.to_string_lossy().into_owned(),
                    });
                    let _ = std::fs::remove_file(&tmp_path);
                    let snap = guard.snapshot(platform_label);
                    drop(guard);
                    let payload = outcome(exec_res, snap, &extract_query_param(query, "have").unwrap_or_default());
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
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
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
fn outcome(done: Result<String, String>, snap: lx_contract::KernelSnapshot, have: &str) -> Vec<u8> {
    let head = match done {
        Ok(message) => serde_json::json!({ "ok": true, "message": message }),
        Err(error) => serde_json::json!({ "ok": false, "error": error }),
    };
    let mut out = head.to_string().into_bytes();
    out.pop();
    out.extend(b",\"snapshot\":");
    out.extend(if have.is_empty() { serde_json::to_vec(&snap).unwrap_or_default() } else { lean::state(snap, have) });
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
