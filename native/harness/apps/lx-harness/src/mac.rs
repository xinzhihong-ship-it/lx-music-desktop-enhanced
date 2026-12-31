//! `LX Music.app`: a window of its own for the page of this program, a menu and an icon in the Dock.
//! Speaks to AppKit and WebKit through the Objective-C runtime, so no other crates are needed.
use crate::*;
use lx_contract::lang;
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{Read, Write};
use std::sync::{atomic::AtomicUsize, OnceLock};
use std::time::Instant;

type Id = *mut c_void;
type Sel = *const c_void;
const NIL: Id = std::ptr::null_mut();
#[repr(C)]
#[derive(Clone, Copy)]
struct Rect(f64, f64, f64, f64);
#[repr(C)]
#[derive(Clone, Copy)]
struct Size(f64, f64);

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_getProtocol(name: *const c_char) -> Id;
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Sel, code: *const c_void, types: *const c_char) -> bool;
    fn class_addProtocol(class: Id, protocol: Id) -> bool;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
}

/// `send!(receiver, "name:other:", type => value, …; result)`
macro_rules! send {
    ($to:expr, $name:literal $(, $t:ty => $v:expr)* ; $r:ty) => {{
        let call: unsafe extern "C" fn(Id, Sel $(, $t)*) -> $r = std::mem::transmute(objc_msgSend as *const c_void);
        call($to, sel_registerName(concat!($name, "\0").as_ptr().cast()) $(, $v)*)
    }};
    ($to:expr, $name:literal $(, $t:ty => $v:expr)*) => { send!($to, $name $(, $t => $v)*; Id) };
}
mod above;
mod desk;
mod draw;
mod frame;
mod hint;
mod island;
mod system;

unsafe fn class(name: &str) -> Id {
    objc_getClass(CString::new(name).unwrap().as_ptr())
}
unsafe fn sel(name: &str) -> Sel {
    sel_registerName(CString::new(name).unwrap().as_ptr())
}
unsafe fn text(s: &str) -> Id {
    let s = CString::new(s.replace('\0', "")).unwrap();
    send!(class("NSString"), "stringWithUTF8String:", *const c_char => s.as_ptr())
}
unsafe fn read(s: Id) -> String {
    let p = if s.is_null() { std::ptr::null() } else { send!(s, "UTF8String"; *const c_char) };
    if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
}
unsafe fn link(address: &str) -> Id {
    send!(class("NSURL"), "URLWithString:", Id => text(address))
}
unsafe fn knows(who: Id, name: &str) -> bool {
    send!(who, "respondsToSelector:", Sel => sel(name); bool)
}

/// A block that WebKit gave us to answer with.
#[repr(C)]
struct Block {
    _head: [usize; 2],
    invoke: *const c_void,
}
unsafe fn answer<T>(block: Id, value: T) {
    let call: unsafe extern "C" fn(Id, T) = std::mem::transmute((*(block as *const Block)).invoke);
    call(block, value)
}

struct App {
    url: String,
    /// Not ours when the player was running already.
    kernel: Option<Arc<Mutex<Kernel>>>,
    words: Mutex<(String, Vec<(String, String)>)>,
}
/// The page knows by its beginning that this program shows lyrics above the desktop.
const LABEL: &str = "macOS App + Web + MCP";
static APP: OnceLock<App> = OnceLock::new();
/// The window, the page in it and what answers for them. Only the main thread touches them.
static mut WINDOW: Id = NIL;
static mut PAGE: Id = NIL;
static mut HELPER: Id = NIL;
static mut BROWSER: bool = false;
/// What the page shall do once it is there.
static mut THEN: Option<String> = None;

fn app() -> &'static App {
    APP.get().expect("the app has started")
}
/// A text of the interface in its language.
fn say(chinese: &str) -> String {
    let (base, own) = &*app().words.lock().unwrap_or_else(|e| e.into_inner());
    lang::Language::open(base, own).and_then(|w| w.say(chinese)).map_or_else(|| chinese.into(), |t| t.to_string())
}

/// Started by a double click on the app, not from a terminal for the server.
pub fn is_app(args: &[String]) -> bool {
    let inside = std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"));
    let server = ["--headless", "--web", "--mcp", "--help", "-h"];
    args.iter().any(|a| a == "--app") || inside && !args.iter().any(|a| server.contains(&a.as_str()))
}

/// The app that this program lies in, or the one where apps usually are.
pub fn installed() -> Option<PathBuf> {
    let own = std::env::current_exe().ok().and_then(|p| Some(p.ancestors().find(|a| a.extension().is_some_and(|e| e == "app"))?.to_path_buf()));
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications/LX Music.app"));
    own.into_iter().chain([PathBuf::from("/Applications/LX Music.app")]).chain(home).find(|p| p.join("Contents/MacOS").is_dir())
}
/// Starts it, or shows the one that runs.
pub fn bring(app: &std::path::Path) -> bool {
    std::process::Command::new("/usr/bin/open").arg("-a").arg(app).args(["--args", "--window"]).status().is_ok_and(|s| s.success())
}

/// One request to the player, with what it says.
fn ask(url: &str, method: &str, path: &str, body: &str) -> Option<serde_json::Value> {
    let host = url.strip_prefix("http://")?;
    let mut wire = std::net::TcpStream::connect_timeout(&host.parse().ok()?, Duration::from_millis(600)).ok()?;
    wire.set_read_timeout(Some(Duration::from_secs(6))).ok()?;
    write!(wire, "{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).ok()?;
    let mut raw = Vec::new();
    wire.read_to_end(&mut raw).ok()?;
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    serde_json::from_slice(&raw[at..]).ok()
}
fn act(command: serde_json::Value) {
    std::thread::spawn(move || ask(&app().url, "POST", "/api/command", &command.to_string()));
}

pub fn run(args: &[String]) {
    unsafe {
        for name in ["AppKit", "WebKit"] {
            let path = CString::new(format!("/System/Library/Frameworks/{name}.framework/{name}")).unwrap();
            if libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL).is_null() {
                eprintln!("[lx-harness] 无法载入 {name}");
                std::process::exit(1);
            }
        }
        send!(class("NSAutoreleasePool"), "new");
        let ns = send!(class("NSApplication"), "sharedApplication");
        // Checks look at the lyrics only: no icon in the Dock and no window for the page.
        let check = std::env::var_os("LX_OVERLAY_SHOTS").is_some();
        send!(ns, "setActivationPolicy:", isize => isize::from(check); bool);

        let bind = args.iter().position(|a| a == "--bind").and_then(|i| args.get(i + 1)).map_or("127.0.0.1:19520", String::as_str);
        let (url, kernel) = match player(bind) {
            Ok(done) => done,
            Err(e) => {
                journal::note(&format!("启动失败: {e}"));
                alert(ns, "LX Music 无法启动", &e, &["好"], None);
                std::process::exit(1);
            }
        };
        let state = ask(&url, "GET", "/api/snapshot", "").unwrap_or_default();
        let language = serde_json::from_value(state["language"].clone()).unwrap_or_default();
        let _ = APP.set(App { url, kernel, words: Mutex::new(words(&language)) });
        #[cfg(unix)]
        if let Some(kernel) = app().kernel.clone() {
            signals::on_end(move || shut_down(&kernel));
        }

        HELPER = send!(send!(helper(), "alloc"), "init");
        let _ = WINDOW_ENDS.set(|| unsafe {
            ASKED.lock().unwrap_or_else(|e| e.into_inner()).push("close".into());
            send!(HELPER, "performSelectorOnMainThread:withObject:waitUntilDone:", Sel => sel("lxAsked:"), Id => NIL, bool => false; ());
        });
        send!(ns, "setDelegate:", Id => HELPER);
        lx_shell_web::window_does(|what| {
            if what == "default-player" {
                return system::open_songs();
            }
            ASKED.lock().unwrap_or_else(|e| e.into_inner()).push(what.into());
            send!(HELPER, "performSelectorOnMainThread:withObject:waitUntilDone:", Sel => sel("lxAsked:"), Id => NIL, bool => false; ());
            true.into()
        });
        menus(ns);
        above::begin();
        let start = |id: &str| args.iter().any(|a| a == id);
        let saved = state["options"]["start_in"].as_str().unwrap_or_default().to_owned();
        BROWSER = if start("--window") || check {
            false
        } else if start("--browser") {
            true
        } else {
            match saved.as_str() {
                "window" => false,
                "browser" => true,
                _ => {
                    let (chosen, keep) = alert(ns, &say("打开 LX Music"), &say("应用窗口是独立的窗口，关掉后音乐继续播放。网页在浏览器里打开。两种方式用的是同一份歌单和设置。"),
                        &[&say("应用窗口"), &say("网页")], Some(&say("记住选择，以后直接打开（在设置里可以改）")));
                    if keep {
                        act(serde_json::json!({ "cmd": "options", "action": { "op": "set", "settings": { "start_in": if chosen == 1 { "browser" } else { "window" } } } }));
                    }
                    chosen == 1
                }
            }
        };
        let full = !BROWSER && state["options"]["start_full"] == true;
        if !check || full {
            if full {
                THEN = Some(once_ready("page !== 'lyrics' && toggleLyricsStage()"));
                // Only a program with a place in the Dock may have the whole screen.
                send!(ns, "setActivationPolicy:", isize => 0; bool);
            }
            show();
            if full {
                // Before the program runs macOS pays no attention to this.
                send!(WINDOW, "performSelector:withObject:afterDelay:", Sel => sel("toggleFullScreen:"), Id => NIL, f64 => 0.4; ());
            }
        }
        send!(ns, "run");
    }
}
/// The language of the interface and the words the user gave it.
fn words(dto: &lx_contract::LanguageDto) -> (String, Vec<(String, String)>) {
    let base = match dto.base.as_str() {
        "" | "auto" => unsafe {
            let all = send!(class("NSLocale"), "preferredLanguages");
            lang::nearest(&read(send!(all, "firstObject"))).to_owned()
        },
        other => other.to_owned(),
    };
    (base, dto.strings.clone())
}
/// Another language was chosen: the menus and the windows above the desktop speak it at once.
unsafe fn speak(dto: &std::sync::Arc<lx_contract::LanguageDto>) {
    static LAST: Mutex<Option<std::sync::Arc<lx_contract::LanguageDto>>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref() == Some(dto) {
        return;
    }
    *last = Some(dto.clone());
    let (new, app) = (words(dto), app());
    let mut now = app.words.lock().unwrap_or_else(|e| e.into_inner());
    if *now != new {
        *now = new;
        drop(now);
        menus(send!(class("NSApplication"), "sharedApplication"));
    }
}
/// The player that runs already, or a new one, with the address of its page.
fn player(bind: &str) -> std::result::Result<(String, Option<Arc<Mutex<Kernel>>>), String> {
    let there = format!("http://{bind}");
    if ask(&there, "GET", "/api/snapshot", "").is_some_and(|v| v["playback"].is_object() && v["page_id"].is_string()) {
        return Ok((there, None));
    }
    journal::catch_panics();
    let mut kernel = Kernel::new(default_plugins_dir());
    kernel.mount_bundle(&OfficialPresetBundle);
    kernel.mount_runtime(Box::new(OfficialRuntime::new()));
    kernel.bootstrap();
    let kernel = Arc::new(Mutex::new(kernel));
    keep_running(kernel.clone());
    journal::note(&format!("启动 {}（应用）", env!("CARGO_PKG_VERSION")));
    // Somebody else may have the usual address.
    let web = spawn_web_shell(kernel.clone(), bind, LABEL.into())
        .or_else(|_| spawn_web_shell(kernel.clone(), "127.0.0.1:0", LABEL.into()))?;
    spawn_open_api(kernel.clone(), "Open API".into());
    Ok((web.url, Some(kernel)))
}

/// Which button was chosen, counted from 0, and whether the box below was ticked.
unsafe fn alert(ns: Id, title: &str, note: &str, buttons: &[&str], tick: Option<&str>) -> (isize, bool) {
    let a = send!(send!(class("NSAlert"), "alloc"), "init");
    send!(a, "setMessageText:", Id => text(title));
    send!(a, "setInformativeText:", Id => text(note));
    for b in buttons {
        send!(a, "addButtonWithTitle:", Id => text(b));
    }
    if let Some(tick) = tick {
        send!(a, "setShowsSuppressionButton:", bool => true);
        send!(send!(a, "suppressionButton"), "setTitle:", Id => text(tick));
    }
    send!(ns, "activateIgnoringOtherApps:", bool => true);
    let chosen = send!(a, "runModal"; isize) - 1000;
    let ticked = tick.is_some() && send!(send!(a, "suppressionButton"), "state"; isize) == 1;
    (chosen, ticked)
}

/// The window, or the page in a browser, as chosen.
unsafe fn show() {
    if BROWSER {
        return outside(link(&app().url));
    }
    if WINDOW.is_null() {
        open_window();
    }
    send!(WINDOW, "makeKeyAndOrderFront:", Id => NIL);
    send!(send!(class("NSApplication"), "sharedApplication"), "activateIgnoringOtherApps:", bool => true);
}
unsafe fn outside(url: Id) {
    send!(send!(class("NSWorkspace"), "sharedWorkspace"), "openURL:", Id => url; bool);
}
unsafe fn open_window() {
    let frame = Rect(0., 0., 1220., 780.);
    // Title bar, close, minimise and resize; the page lies below all of them.
    let w = send!(send!(class("NSWindow"), "alloc"), "initWithContentRect:styleMask:backing:defer:", Rect => frame, usize => 15 | 1 << 15, usize => 2, bool => false);
    send!(w, "setReleasedWhenClosed:", bool => false);
    send!(w, "setTitle:", Id => text("LX Music"));
    send!(w, "setTitlebarAppearsTransparent:", bool => true; ());
    send!(w, "setTitleVisibility:", isize => 1; ());
    send!(w, "setMinSize:", Size => Size(360., 420.));
    send!(w, "setTabbingMode:", isize => 2);
    send!(w, "setDelegate:", Id => HELPER);
    send!(w, "center");
    send!(w, "setFrameAutosaveName:", Id => text("LX Music"); bool);

    let config = send!(send!(class("WKWebViewConfiguration"), "alloc"), "init");
    // Playing in the page starts without a click there.
    send!(config, "setMediaTypesRequiringUserActionForPlayback:", usize => 0);
    send!(config, "setApplicationNameForUserAgent:", Id => text("LXMusicApp"));
    let choices = send!(config, "preferences");
    // Lyrics and sandboxed plugin videos can fill the screen since macOS 12.3.
    if knows(choices, "setElementFullscreenEnabled:") {
        send!(choices, "setElementFullscreenEnabled:", bool => true; ());
    }
    send!(send!(config, "userContentController"), "addScriptMessageHandler:name:", Id => HELPER, Id => text("lxWindow"); ());
    // WebKit moves its view to a separate window for element fullscreen. Keep the
    // original content view in place so WebKit can put the page back on exit.
    let content = send!(w, "contentView");
    let page = send!(send!(frame::page_class(), "alloc"), "initWithFrame:configuration:", Rect => above::four(content, "bounds"), Id => config);
    send!(page, "setUIDelegate:", Id => HELPER);
    send!(page, "setNavigationDelegate:", Id => HELPER);
    send!(page, "setAllowsMagnification:", bool => false);
    send!(page, "setAutoresizingMask:", usize => 2 | 16; ()); // width and height
    send!(content, "addSubview:", Id => page; ());
    send!(page, "loadRequest:", Id => send!(class("NSURLRequest"), "requestWithURL:", Id => link(&app().url)));
    (WINDOW, PAGE) = (w, page);
    frame::lights();
}

/// One entry: name, what it does, its key. An empty name is a rule.
unsafe fn entry(menu: Id, name: &str, action: &str, key: &str, target: Id) {
    if name.is_empty() {
        send!(menu, "addItem:", Id => send!(class("NSMenuItem"), "separatorItem"));
        return;
    }
    let item = send!(menu, "addItemWithTitle:action:keyEquivalent:", Id => text(&say(name)), Sel => sel(action), Id => text(key));
    if !target.is_null() {
        send!(item, "setTarget:", Id => target);
    }
}
unsafe fn new_menu(title: &str) -> Id {
    send!(send!(class("NSMenu"), "alloc"), "initWithTitle:", Id => text(&say(title)))
}
unsafe fn menus(ns: Id) {
    let bar = new_menu("");
    let add = |title: &str, all: &[(&str, &str, &str, Id)]| {
        let (menu, item) = (new_menu(title), send!(send!(class("NSMenuItem"), "alloc"), "init"));
        for (name, action, key, target) in all {
            entry(menu, name, action, key, *target);
        }
        send!(item, "setSubmenu:", Id => menu);
        send!(bar, "addItem:", Id => item);
        menu
    };
    let line = ("", "", "", NIL);
    add("LX Music", &[
        ("关于 LX Music", "orderFrontStandardAboutPanel:", "", NIL), line,
        ("设置…", "lxSettings:", ",", HELPER), ("在浏览器中打开", "lxBrowser:", "b", HELPER), line,
        ("隐藏 LX Music", "hide:", "h", NIL), ("显示全部", "unhideAllApplications:", "", NIL), line,
        ("退出 LX Music", "terminate:", "q", NIL),
    ]);
    // Without these the usual keys for copying do nothing in the page.
    add("编辑", &[
        ("撤销", "undo:", "z", NIL), ("重做", "redo:", "Z", NIL), line,
        ("剪切", "cut:", "x", NIL), ("复制", "copy:", "c", NIL), ("粘贴", "paste:", "v", NIL), ("全选", "selectAll:", "a", NIL),
    ]);
    add("播放", &[("播放 / 暂停", "lxPlay:", "p", HELPER), ("上一首", "lxPrevious:", "[", HELPER), ("下一首", "lxNext:", "]", HELPER)]);
    let windows = add("窗口", &[
        ("打开应用窗口", "lxWindow:", "0", HELPER), ("重新载入", "lxReload:", "r", HELPER), line,
        ("桌面歌词", "lxDesk:", "d", HELPER), ("歌词岛", "lxIsland:", "", HELPER), line,
        ("最小化", "performMiniaturize:", "m", NIL), ("关闭窗口", "performClose:", "w", NIL),
    ]);
    send!(ns, "setMainMenu:", Id => bar);
    send!(ns, "setWindowsMenu:", Id => windows);
}

type Method = (&'static str, *const c_void, &'static str);
/// The object that AppKit and WebKit ask.
unsafe fn helper() -> Id {
    let made = objc_allocateClassPair(class("NSObject"), c"LXMusicHelper".as_ptr(), 0);
    let methods: [Method; 44] = [
        ("applicationShouldHandleReopen:hasVisibleWindows:", reopen as *const c_void, "B@:@B"),
        ("applicationWillTerminate:", ending as *const c_void, "v@:@"),
        ("applicationDockMenu:", dock as *const c_void, "@@:@"),
        ("windowShouldClose:", closing as *const c_void, "B@:@"),
        ("windowDidResize:", frame::resized as *const c_void, "v@:@"),
        ("windowWillEnterFullScreen:", frame::fills as *const c_void, "v@:@"),
        ("windowDidEnterFullScreen:", frame::filled as *const c_void, "v@:@"),
        ("windowDidFailToExitFullScreen:", frame::filled as *const c_void, "v@:@"),
        ("windowDidExitFullScreen:", frame::stands as *const c_void, "v@:@"),
        ("windowDidFailToEnterFullScreen:", frame::stands as *const c_void, "v@:@"),
        ("userContentController:didReceiveScriptMessage:", frame::said as *const c_void, "v@:@@"),
        ("lxPlay:", play as *const c_void, "v@:@"),
        ("lxPrevious:", previous as *const c_void, "v@:@"),
        ("lxNext:", next as *const c_void, "v@:@"),
        ("lxSettings:", settings as *const c_void, "v@:@"),
        ("lxBrowser:", browser as *const c_void, "v@:@"),
        ("lxWindow:", window as *const c_void, "v@:@"),
        ("lxReload:", reload as *const c_void, "v@:@"),
        ("lxDesk:", above::toggle_desk as *const c_void, "v@:@"),
        ("lxIsland:", above::toggle_island as *const c_void, "v@:@"),
        ("lxFollow:", above::follow as *const c_void, "v@:@"),
        ("lxAsked:", asked as *const c_void, "v@:@"),
        ("lxLove:", system::love as *const c_void, "v@:@"),
        ("lxLock:", system::lock as *const c_void, "v@:@"),
        ("lxLine:", system::line as *const c_void, "v@:@"),
        ("lxHeld:", system::held as *const c_void, "v@:@"),
        ("lxRemote:", system::remote as *const c_void, "q@:@"),
        ("application:openURLs:", system::open_urls as *const c_void, "v@:@@"),
        ("lxDeskTick:", desk::tick as *const c_void, "v@:@"),
        ("lxIslandTick:", island::tick as *const c_void, "v@:@"),
        ("lxPick:", above::picked as *const c_void, "v@:@"),
        ("lxColor:", above::colored as *const c_void, "v@:@"),
        ("validateMenuItem:", above::validate as *const c_void, "B@:@"),
        ("webView:didFinishNavigation:", arrived as *const c_void, "v@:@@"),
        ("webView:decidePolicyForNavigationAction:decisionHandler:", leaving as *const c_void, "v@:@@@?"),
        ("webView:decidePolicyForNavigationResponse:decisionHandler:", arriving as *const c_void, "v@:@@@?"),
        ("webView:navigationAction:didBecomeDownload:", saving as *const c_void, "v@:@@@"),
        ("webView:navigationResponse:didBecomeDownload:", saving as *const c_void, "v@:@@@"),
        ("download:decideDestinationUsingResponse:suggestedFilename:completionHandler:", save_as as *const c_void, "v@:@@@@?"),
        ("webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:", another as *const c_void, "@@:@@@@"),
        ("webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:", choose as *const c_void, "v@:@@@@?"),
        ("webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:", confirm as *const c_void, "v@:@@@@?"),
        ("webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:", microphone as *const c_void, "v@:@@@q@?"),
        ("webViewWebContentProcessDidTerminate:", crashed as *const c_void, "v@:@"),
    ];
    for (name, code, types) in methods {
        class_addMethod(made, sel(name), code, CString::new(types).unwrap().as_ptr());
    }
    for name in [c"NSApplicationDelegate", c"NSWindowDelegate", c"WKUIDelegate", c"WKNavigationDelegate", c"WKDownloadDelegate", c"WKScriptMessageHandler"] {
        let protocol = objc_getProtocol(name.as_ptr());
        if !protocol.is_null() {
            class_addProtocol(made, protocol);
        }
    }
    objc_registerClassPair(made);
    made
}

/// A click on the icon in the Dock.
unsafe extern "C" fn reopen(_: Id, _: Sel, _: Id, _: bool) -> bool {
    show();
    false
}
unsafe extern "C" fn ending(_: Id, _: Sel, _: Id) {
    if let Some(kernel) = &app().kernel {
        journal::note("应用已退出");
        shut_down(kernel);
    }
}
unsafe extern "C" fn dock(_: Id, _: Sel, _: Id) -> Id {
    let menu = new_menu("");
    for (name, action) in [("播放 / 暂停", "lxPlay:"), ("上一首", "lxPrevious:"), ("下一首", "lxNext:"), ("", ""), ("桌面歌词", "lxDesk:"), ("歌词岛", "lxIsland:"), ("", ""), ("打开应用窗口", "lxWindow:"), ("在浏览器中打开", "lxBrowser:")] {
        entry(menu, name, action, "", HELPER);
    }
    send!(menu, "autorelease")
}
/// The music goes on, and the window comes back as it was.
unsafe extern "C" fn closing(_: Id, _: Sel, w: Id) -> bool {
    send!(w, "orderOut:", Id => NIL);
    false
}
unsafe extern "C" fn play(_: Id, _: Sel, _: Id) {
    act(serde_json::json!({ "cmd": "toggle-play" }));
}
unsafe extern "C" fn previous(_: Id, _: Sel, _: Id) {
    act(serde_json::json!({ "cmd": "prev-track" }));
}
unsafe extern "C" fn next(_: Id, _: Sel, _: Id) {
    act(serde_json::json!({ "cmd": "next-track" }));
}
unsafe extern "C" fn settings(_: Id, _: Sel, _: Id) {
    open_settings(None);
}
unsafe fn open_settings(tab: Option<&str>) {
    let tab = tab.map(|t| format!("settingsTab='{t}';")).unwrap_or_default();
    in_page(&format!("{tab}setPage('settings')"));
}
/// The state of the player reaches the page a moment after the page itself.
fn once_ready(script: &str) -> String {
    format!("(function go(){{ if (typeof snap === 'object' && snap && snap.plugins) {{ {script} }} else setTimeout(go, 150) }})()")
}
/// Shows the window and does something on its page.
unsafe fn in_page(script: &str) {
    let script = once_ready(script);
    let fresh = WINDOW.is_null();
    if fresh {
        THEN = Some(script.clone());
    }
    window(NIL, std::ptr::null(), NIL);
    if !fresh {
        send!(PAGE, "evaluateJavaScript:completionHandler:", Id => text(&script), Id => NIL);
    }
}
/// What the page or a program asked the window for, from another thread.
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
unsafe extern "C" fn asked(_: Id, _: Sel, _: Id) {
    let all = std::mem::take(&mut *ASKED.lock().unwrap_or_else(|e| e.into_inner()));
    for what in all {
        on_window(&what);
    }
}
/// The shortcuts that are about the window. Whether this was one.
unsafe fn on_window(action: &str) -> bool {
    let there = !WINDOW.is_null();
    let small = there && send!(WINDOW, "isMiniaturized"; bool);
    let seen = there && !small && send!(WINDOW, "isVisible"; bool);
    match action {
        "min" | "toggle-min" if seen => send!(WINDOW, "miniaturize:", Id => NIL; ()),
        "min" => {}
        "toggle-hide" if seen => send!(WINDOW, "orderOut:", Id => NIL; ()),
        "" | "toggle-min" | "toggle-hide" => window(NIL, std::ptr::null(), NIL),
        "close" => send!(send!(class("NSApplication"), "sharedApplication"), "terminate:", Id => NIL; ()),
        "focus-search" => in_page("document.getElementById('globalSearch').select()"),
        "new-list" => in_page("quickCreatePlaylist()"),
        "add-files" => in_page("addLocal()"),
        _ => return false,
    }
    true
}
unsafe extern "C" fn arrived(_: Id, _: Sel, page: Id, _: Id) {
    frame::tell(frame::whole());
    if let Some(script) = (*std::ptr::addr_of_mut!(THEN)).take() {
        send!(page, "evaluateJavaScript:completionHandler:", Id => text(&script), Id => NIL);
    }
}
unsafe extern "C" fn browser(_: Id, _: Sel, _: Id) {
    outside(link(&app().url));
}
unsafe extern "C" fn window(_: Id, _: Sel, _: Id) {
    BROWSER = false;
    if WINDOW.is_null() {
        open_window();
    }
    // Asked for by the page in a browser, macOS refuses `activateIgnoringOtherApps:` and then puts the window
    // behind the browser again, whatever follows. So only the older call is used here, and that one works.
    send!(WINDOW, "orderFrontRegardless"; ());
    if !to_front() {
        send!(send!(class("NSApplication"), "sharedApplication"), "activateIgnoringOtherApps:", bool => true);
    }
    send!(WINDOW, "makeKeyWindow"; ());
}
unsafe fn to_front() -> bool {
    let find = |name: &CStr| libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
    let (own, front) = (find(c"GetCurrentProcess"), find(c"SetFrontProcessWithOptions"));
    if own.is_null() || front.is_null() {
        return false;
    }
    let own: unsafe extern "C" fn(*mut [u32; 2]) -> i32 = std::mem::transmute(own);
    let front: unsafe extern "C" fn(*const [u32; 2], u32) -> i32 = std::mem::transmute(front);
    let mut me = [0; 2];
    own(&mut me) == 0 && front(&me, 1) == 0
}
unsafe extern "C" fn reload(_: Id, _: Sel, _: Id) {
    if !PAGE.is_null() {
        send!(PAGE, "reload");
    }
}
unsafe extern "C" fn crashed(_: Id, _: Sel, page: Id) {
    send!(page, "reload");
}

/// Our own page stays here, other addresses go to the browser, files are saved.
unsafe extern "C" fn leaving(_: Id, _: Sel, _: Id, action: Id, decide: Id) {
    let url = send!(send!(action, "request"), "URL");
    let address = read(send!(url, "absoluteString"));
    let own = address.starts_with(&app().url) || address.starts_with("blob:") || address.starts_with("about:") || address.starts_with("data:");
    if own && knows(action, "shouldPerformDownload") && send!(action, "shouldPerformDownload"; bool) {
        return answer(decide, 2isize);
    }
    let frame = send!(action, "targetFrame");
    let main = frame.is_null() || send!(frame, "isMainFrame"; bool);
    if !own && main {
        outside(url);
    }
    answer(decide, isize::from(own || !main))
}
unsafe extern "C" fn arriving(_: Id, _: Sel, _: Id, response: Id, decide: Id) {
    let head = send!(response, "response");
    let kept = knows(head, "valueForHTTPHeaderField:") && read(send!(head, "valueForHTTPHeaderField:", Id => text("Content-Disposition"))).starts_with("attachment");
    let shown = send!(response, "canShowMIMEType"; bool) && !kept;
    let can_save = !objc_getClass(c"WKDownload".as_ptr()).is_null();
    if !shown && !can_save {
        outside(send!(head, "URL"));
    }
    answer(decide, if shown { 1isize } else if can_save { 2 } else { 0 })
}
unsafe extern "C" fn saving(me: Id, _: Sel, _: Id, _: Id, download: Id) {
    send!(download, "setDelegate:", Id => me);
}
unsafe extern "C" fn save_as(_: Id, _: Sel, _: Id, _: Id, name: Id, done: Id) {
    let panel = send!(class("NSSavePanel"), "savePanel");
    send!(panel, "setNameFieldStringValue:", Id => name);
    let url = if send!(panel, "runModal"; isize) == 1 { send!(panel, "URL") } else { NIL };
    if !url.is_null() {
        // The user agreed to replace it, but WebKit does not write over a file.
        send!(send!(class("NSFileManager"), "defaultManager"), "removeItemAtURL:error:", Id => url, Id => NIL; bool);
    }
    answer(done, url)
}
unsafe extern "C" fn another(_: Id, _: Sel, _: Id, _: Id, action: Id, _: Id) -> Id {
    outside(send!(send!(action, "request"), "URL"));
    NIL
}
unsafe extern "C" fn choose(_: Id, _: Sel, _: Id, wanted: Id, _: Id, done: Id) {
    let panel = send!(class("NSOpenPanel"), "openPanel");
    send!(panel, "setAllowsMultipleSelection:", bool => send!(wanted, "allowsMultipleSelection"; bool));
    let folders = knows(wanted, "allowsDirectories") && send!(wanted, "allowsDirectories"; bool);
    send!(panel, "setCanChooseDirectories:", bool => folders);
    send!(panel, "setCanChooseFiles:", bool => true);
    answer(done, if send!(panel, "runModal"; isize) == 1 { send!(panel, "URLs") } else { NIL })
}
unsafe extern "C" fn confirm(_: Id, _: Sel, _: Id, message: Id, _: Id, done: Id) {
    let ns = send!(class("NSApplication"), "sharedApplication");
    answer(done, alert(ns, &read(message), "", &[&say("确定"), &say("取消")], None).0 == 0)
}
/// Only our own page is in this window. macOS itself asks the first time.
unsafe extern "C" fn microphone(_: Id, _: Sel, _: Id, _: Id, _: Id, _: isize, decide: Id) {
    answer(decide, 1isize)
}
