//! Only HTML content gets a child WebView. No HTTP endpoint, plugin navigation or external launch.
use super::*;
#[allow(dead_code)]
#[path = "../../../lx-shell-web/src/clip_mpv.rs"]
mod clip_mpv;

#[derive(Default)]
struct ClipQueue {
    id: u64,
    frames: Option<std::sync::mpsc::Receiver<Vec<u8>>>,
}
impl ClipQueue {
    fn request(&mut self, path: &str, bytes: Vec<u8>) -> (i32, Vec<u8>) {
        use std::sync::mpsc::{sync_channel, TryRecvError, TrySendError};
        if let Some(args) = path.strip_prefix("frames?") {
            let mut parts = args.split('x');
            let mut number = || parts.next().and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
            let (w,h,n) = (number(),number(),number());
            if parts.next().is_some() || !clip_mpv::is_fragment(&bytes) || !(1..=240).contains(&n) ||
               !(16..=960).contains(&w) || !(16..=960).contains(&h) || w*h>540*960 {
                return (400,vec![]);
            }
            if std::env::var_os("LX_VIDEO_DIAGNOSTICS").is_some(){eprintln!("begin clip {} {w}x{h} frames {n}",self.id+1)}
            self.frames.take();
            self.id=self.id.wrapping_add(1);
            let (tx,rx)=sync_channel(3);
            self.frames=Some(rx);
            std::thread::spawn(move || {
                for _ in 0..40 {
                    let result=clip_mpv::decode(&bytes,w,h,n as usize,|pixels| {
                        let mut owned=pixels.to_vec();
                        let t=std::time::Instant::now();
                        loop {
                            match tx.try_send(owned) {
                                Ok(())=>return true,
                                Err(TrySendError::Full(v)) if t.elapsed().as_secs()<25 => owned=v,
                                _=>return false
                            }
                            std::thread::sleep(std::time::Duration::from_millis(4));
                        }
                    });
                    if result.as_ref().err().map(String::as_str) != Some("busy"){
                        if std::env::var_os("LX_VIDEO_DIAGNOSTICS").is_some(){
                            eprintln!("LX clip {w}x{h} expected={n} result={result:?}");
                        }
                        break
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            });
            return (200,self.id.to_string().into_bytes());
        }
        let Some((op,key))=path.split_once('?') else{return (400,vec![])};
        if key.parse().ok()!=Some(self.id) {return (409,vec![])}
        if op=="drop" { if std::env::var_os("LX_VIDEO_DIAGNOSTICS").is_some(){eprintln!("drop clip {key}")} self.frames.take(); return (200,vec![]) }
        if op!="pull" {return (400,vec![])}
        match self.frames.as_ref().map(|rx|rx.try_recv()) {
            Some(Ok(bytes))=>(200,bytes),
            Some(Err(TryRecvError::Empty))=>(202,vec![]),
            None=>(410,vec![]), _=>(422,vec![])
        }
    }
}
fn bundled_mpv() -> bool {
    std::env::current_exe().ok().and_then(|exe|exe.parent().map(|dir|dir.join("libmpv-2.dll").is_file())).unwrap_or(false)
}

use lx_contract::ui::BlockDto;
use serde_json::Value;
use std::cell::Cell;
use std::result::Result::Ok;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use wv_windows::{
    core::{Result as WinResult, HSTRING, PCWSTR, PWSTR},
    Win32::Foundation as wf,
};

pub(super) const EVENT: u32 = WM_APP + 9;
struct Block {
    page: String,
    /// A video, shown by the player and not by a page of the plugin.
    film: bool,
    run: String,
    html: String,
    data: Value,
    rect: RECT,
    covered: bool,
    /// From before the plugin has changed. A video does not begin with that: it could be another one by now.
    old: bool,
    /// The video engine and the controls in use.
    chosen: Value,
}
struct View {
    id: usize,
    block: Block,
    controller: Option<ICoreWebView2Controller>,
    ready: bool,
    dirty: bool,
    /// What the page was told of that.
    chosen: Value,
    failed: bool,
    /// How often it has been started again, and when it is time for that.
    tries: u32,
    again: Option<std::time::Instant>,
    last: Option<wf::RECT>,
}
impl Drop for View {
    fn drop(&mut self) {
        if self.block.film && self.id != 0 {
            film::end(self.id);
        }
        if let Some(c) = self.controller.take() {
            unsafe {
                let _ = c.Close();
            }
        }
    }
}
enum Event {
    Attach(ICoreWebView2Controller),
    Fail(String),
    Message(Value),
    Full(bool),
}
#[path = "film.rs"]
pub(super) mod film;
thread_local! {
    static NEXT:Cell<usize> = const {Cell::new(1)};
    static PLAN:RefCell<Option<Vec<Block>>> = const {RefCell::new(None)};
    static VIEWS:RefCell<Vec<View>> = const {RefCell::new(Vec::new())};
    static EVENTS:RefCell<Vec<(usize,Event)>> = const {RefCell::new(Vec::new())};
    static CHOSEN:RefCell<Value> = const {RefCell::new(Value::Null)};
    static OUTPUT:RefCell<String> = const {RefCell::new(String::new())};
    static BUSY:Cell<bool> = const {Cell::new(false)};
    static MISSED:Cell<bool> = const {Cell::new(false)};
    static FULL:Cell<Option<(usize,isize,WINDOWPLACEMENT)>> = const {Cell::new(None)};
    static COM:bool = unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx,COINIT_APARTMENTTHREADED};
        CoInitializeEx(null(),COINIT_APARTMENTTHREADED as u32)>=0
    };
}

pub(super) fn begin() {
    PLAN.replace(Some(vec![]));
}
/// What decodes videos and what their controls look like, for all drawn from now on.
pub(super) fn choose(snap: &KernelSnapshot) {
    let active = |group: lx_contract::PluginGroup| snap.plugins.iter().find(|p| p.active && p.manifest.group == group).map_or("", |p| p.manifest.id.as_str());
    let by = active(lx_contract::PluginGroup::VideoPlayer);
    let device = &snap.playback.active_device;
    // The first of them is the usual one.
    let output = if snap.audio_devices.first() == Some(device) { "" } else { device.as_str() };
    OUTPUT.set(output.into());
    CHOSEN.set(serde_json::json!({ "lxOutput": output, "chosen": active(lx_contract::PluginGroup::VideoEngine), "player": snap.ui.players.iter().find(|p| p.plugin == by) }));
}
pub(super) fn place(page: &str, b: &BlockDto, rect: RECT, covered: bool, old: bool) -> bool {
    let chosen = if b.kind == "video" { CHOSEN.with_borrow(Value::clone) } else { serde_json::json!({ "lxOutput": OUTPUT.with_borrow(String::clone) }) };
    PLAN.with_borrow_mut(|plan| {
        let Some(plan) = plan else { return false };
        let failed = VIEWS
            .try_with(|v| {
                v.try_borrow()
                    .ok()
                    .is_some_and(|v| v.get(plan.len()).is_some_and(|p| p.failed))
            })
            .unwrap_or(false);
        plan.push(Block {
            page: page.into(),
            run: b.act.run.clone(),
            film: b.kind == "video",
            html: b.name.clone(),
            data: b.data.clone(),
            rect,
            covered,
            old,
            chosen,
        });
        failed
    })
}
fn send(h: HWND, id: usize, event: Event) {
    EVENTS.with_borrow_mut(|q| q.push((id, event)));
    unsafe {
        PostMessageW(h, EVENT, 0, 0);
    }
}
const FILM_WORDS: &[&str] = &["视频没有加载成功，或者这台设备不能播放这种格式", "上一集", "播放", "下一集", "进度", "连播", "倍速", "画质", "静音", "音量", "全屏", "点一下开始播放", "正在加载…", "重试", "装上 MPV 就能播放。从 mpv 官方下载，约 {} MB，装好后接着放", "安装 MPV 并播放", "重新安装 MPV", "装上 MPV 就能播放，装好后接着放", "取消", "换成 MPV 视频引擎就能播放", "换成 MPV 视频引擎就能播放，要从 mpv 官方下载约 {} MB", "换成 MPV", "这台设备不能播放这种格式的视频", "视频没有加载成功"];
fn film_document(id: usize) -> String {
    // Its texts in the language of the window.
    let words: serde_json::Map<String, Value> = FILM_WORDS.iter().map(|w| ((*w).into(), language::say(w).as_ref().into())).collect();
    include_str!("film.html")
        .replace("__WORDS__", &Value::Object(words).to_string().replace('<', "\\u003c"))
        .replace("__NATIVE__", if film::take(id) { "true" } else { "false" })
        .replace("__SOUND__", include_str!("../../../lx-shell-web/src/sound-out.js"))
        .replace("__FILM__", include_str!("../../../lx-shell-web/src/film.js"))
}
fn document(html: &str) -> String {
    let text = serde_json::to_string(html).unwrap().replace('<', "\\u003c");
    include_str!("embedded.html")
        .replace("__SOUND__", include_str!("../../../lx-shell-web/src/sound-out.js"))
        .replace("__BRIDGE__", &format!("const lxBundledMpv={};\n{}\n{}", bundled_mpv(),
            include_str!("../../../../assets/hevc/bridge.js"),
            include_str!("../../../../assets/hevc/ios-frame.js")))
        .replace("__CONTENT__", &text)
}
/// The loader beside the program, or else the one inside it, put with the data. An update replaces only the program, so
/// a file beside it cannot be relied on.
#[cfg(not(target_env = "msvc"))]
fn loader() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.with_file_name("WebView2Loader.dll");
    if beside.is_file() {
        return Some(beside);
    }
    #[cfg(target_arch = "x86_64")]
    {
        let ours: &[u8] = include_bytes!("../../../../assets/webview2/WebView2Loader-x64.dll");
        let file = data_dir().join("LX Music/WebView2Loader.dll");
        if std::fs::read(&file).ok().as_deref() != Some(ours) {
            std::fs::create_dir_all(file.parent()?).ok()?;
            std::fs::write(&file, ours).ok()?;
        }
        Some(file)
    }
    #[cfg(not(target_arch = "x86_64"))]
    None
}
fn data_dir() -> PathBuf {
    std::env::var_os("LX_NATIVE_DATA_DIR")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}
unsafe fn new_view(h: HWND) -> usize {
    let id = NEXT.get();
    NEXT.set(id + 1);
    begin_view(h, id);
    id
}
unsafe fn begin_view(h: HWND, id: usize) {
    if let Err(e) = start(h, id) {
        send(h, id, Event::Fail(format!("start {e}")))
    }
}
unsafe fn start(h: HWND, id: usize) -> WinResult<()> {
    if !COM.with(|ok| *ok) {
        send(h, id, Event::Fail("COM".into()));
        return Ok(());
    }
    // For tests: as if Windows had no web component, as long as this file is there.
    if std::env::var_os("LX_TEST_NO_WEBVIEW").is_some_and(|file| std::path::Path::new(&file).exists()) {
        send(h, id, Event::Fail("no web component".into()));
        return Ok(());
    }
    let dir = data_dir().join("LX Music/WebView");
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, env| {
            let mut why = format!("environment {result:?}");
            if let (Ok(()), Some(env)) = (result, env) {
                let done = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |result, c| {
                        let why = format!("controller {result:?}");
                        if let (Ok(()), Some(c)) = (result, c) {
                            send(h, id, Event::Attach(c))
                        } else {
                            send(h, id, Event::Fail(why))
                        }
                        Ok(())
                    },
                ));
                if IsWindow(h) != 0 {
                    match env.CreateCoreWebView2Controller(wf::HWND(h), &done) {
                        Ok(()) => return Ok(()),
                        Err(e) => why = format!("controller {e}"),
                    }
                }
            }
            send(h, id, Event::Fail(why));
            Ok(())
        }));
    let dir = HSTRING::from(dir.as_os_str());
    #[cfg(target_env = "msvc")]
    return CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &dir, None, &handler);
    // The GNU SDK provides a dynamic loader. Resolve only the copy beside our executable or our own one,
    // so a missing optional component never prevents the rest of LX from starting.
    #[cfg(not(target_env = "msvc"))]
    {
        use std::ffi::c_void;
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        use wv_windows::core::{Interface, HRESULT};
        type Create =
            unsafe extern "system" fn(PCWSTR, PCWSTR, *mut c_void, *mut c_void) -> HRESULT;
        static LOADER: std::sync::OnceLock<Option<Create>> = std::sync::OnceLock::new();
        let create = LOADER.get_or_init(|| {
            let file = loader()?;
            let dll = LoadLibraryExW(
                HSTRING::from(file.as_os_str()).as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if dll.is_null() {
                return None;
            }
            let fun = GetProcAddress(
                dll,
                c"CreateCoreWebView2EnvironmentWithOptions".as_ptr().cast(),
            )?;
            Some(std::mem::transmute::<_, Create>(fun))
        });
        let Some(create) = create else {
            send(h, id, Event::Fail("WebView2Loader.dll".into()));
            return Ok(());
        };
        create(
            PCWSTR::null(),
            PCWSTR(dir.as_ptr()),
            null_mut(),
            handler.as_raw(),
        )
        .ok()
    }
}
unsafe fn attach(h: HWND, id: usize, c: &ICoreWebView2Controller, html: &str, is_film: bool) -> WinResult<()> {
    let web = c.CoreWebView2()?;
    let settings = web.Settings()?;
    settings.SetIsWebMessageEnabled(true)?;
    settings.SetAreHostObjectsAllowed(false)?;
    settings.SetAreDefaultContextMenusEnabled(false)?;
    settings.SetAreDefaultScriptDialogsEnabled(false)?;
    settings.SetAreDevToolsEnabled(false)?;
    settings.SetIsZoomControlEnabled(false)?;
    settings.SetIsStatusBarEnabled(false)?;
    let mut token = 0;
    web.add_NewWindowRequested(
        &NewWindowRequestedEventHandler::create(Box::new(|_, a| {
            if let Some(a) = a {
                a.SetHandled(true)?
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_PermissionRequested(
        &PermissionRequestedEventHandler::create(Box::new(|_, a| {
            if let Some(a) = a {
                a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?
            }
            Ok(())
        })),
        &mut token,
    )?;
    // Serve the wrapper from memory at a secure, non-routable origin. The player
    // still runs in an opaque sandbox. No files, remote page, HTTP server or ports.
    use windows_sys::Win32::UI::Shell::SHCreateMemStream;
    use wv_windows::{core::Interface, Win32::System::Com::IStream};
    let env = web.cast::<ICoreWebView2_2>()?.Environment()?;
    let body = if is_film { film_document(id) } else { document(html) };
    let native = !is_film && bundled_mpv() && html.contains("data-lx-hevc");
    let clips = std::cell::RefCell::new(ClipQueue::default());
    web.AddWebResourceRequestedFilter(&HSTRING::from("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
    web.add_WebResourceRequested(
        &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(a) = args else { return Ok(()) };
            let mut uri = PWSTR::null();
            a.Request()?.Uri(&mut uri)?;
            let url = take_pwstr(uri);
            if url.starts_with("blob:") || url.starts_with("data:") || url == "about:srcdoc" {
                return Ok(());
            }
            if is_film && url.starts_with("https://") && !url.starts_with(URL) {
                let mut kind = Default::default();
                a.ResourceContext(&mut kind)?;
                // The addresses were checked before the page got them.
                if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA {
                    return Ok(());
                }
            }
            let mpv = native && url=="https://lx-view.invalid/lx-mpv.js";
            let worker = mpv || url == "https://lx-view.invalid/lx-hevc.js";
            if let Some(path)=url.strip_prefix("https://lx-view.invalid/api/video/").filter(|_|native) {
                let mut data=Vec::new();
                if path.starts_with("frames?") {
                    let content=a.Request()?.Content()?;
                    let mut buf=vec![0u8;65536];
                    while data.len()<=8*1024*1024 {
                        let mut n=0;
                        content.Read(buf.as_mut_ptr().cast(),buf.len() as u32,Some(&mut n)).ok()?;
                        if n==0 {break}
                        data.extend_from_slice(&buf[..n as usize]);
                    }
                    if data.len()>8*1024*1024 {data.clear()}
                }
                let (status,mut bytes)=clips.borrow_mut().request(path,data);
                if bytes.is_empty(){bytes.push(0)}
                let raw=SHCreateMemStream(bytes.as_ptr(),bytes.len() as u32);
                if raw.is_null(){return Ok(())}
                let content=IStream::from_raw(raw);
                let reply=env.CreateWebResourceResponse(&content,status,&HSTRING::from("Video"),
                    &HSTRING::from("Content-Type: application/octet-stream\r\nCache-Control: no-store"))?;
                a.SetResponse(&reply)?;
                return Ok(())
            }
            let response = if url == URL || worker {
                let bytes: &[u8] = if mpv {
                    include_bytes!("../../../../assets/hevc/mpv-worker.js")
                } else if worker {
                    include_bytes!("../../../../assets/hevc/worker.min.js")
                } else {
                    body.as_bytes()
                };
                let mem = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
                if mem.is_null() {
                    send(h, id, Event::Fail("the page did not load".into()));
                    return Ok(());
                }
                let stream = IStream::from_raw(mem);
                env.CreateWebResourceResponse(
                    &stream,
                    200,
                    &HSTRING::from("OK"),
                    &HSTRING::from(if mpv {
                        "Content-Type: application/javascript\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; connect-src 'self'"
                    } else if worker {
                        "Content-Type: application/javascript\r\nContent-Security-Policy: default-src 'none'; script-src 'wasm-unsafe-eval'"
                    } else {
                        "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store"
                    }),
                )?
            } else {
                env.CreateWebResourceResponse(
                    None,
                    403,
                    &HSTRING::from("Forbidden"),
                    PCWSTR::null(),
                )?
            };
            a.SetResponse(&response)
        })),
        &mut token,
    )?;
    let first = Cell::new(true);
    web.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                let mut uri = PWSTR::null();
                a.Uri(&mut uri)?;
                a.SetCancel(take_pwstr(uri) != URL || !first.replace(false))?
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_FrameNavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(|_, a| {
            if let Some(a) = a {
                let mut url = PWSTR::null();
                a.Uri(&mut url)?;
                a.SetCancel(take_pwstr(url) != "about:srcdoc")?
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_WebMessageReceived(
        &WebMessageReceivedEventHandler::create(Box::new(move |_, a| {
            if let Some(a) = a {
                let mut msg = PWSTR::null();
                a.WebMessageAsJson(&mut msg)?;
                let msg = take_pwstr(msg);
                if msg.len() <= 1024 * 1024 {
                    if let Ok(value) = serde_json::from_str(&msg) {
                        send(h, id, Event::Message(value))
                    }
                }
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_ContainsFullScreenElementChanged(
        &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |web, _| {
            if let Some(web) = web {
                let mut on = Default::default();
                web.ContainsFullScreenElement(&mut on)?;
                send(h, id, Event::Full(on.as_bool()))
            }
            Ok(())
        })),
        &mut token,
    )?;
    web.add_ProcessFailed(
        &ProcessFailedEventHandler::create(Box::new(move |_, _| {
            send(h, id, Event::Fail("it ended".into()));
            Ok(())
        })),
        &mut token,
    )?;
    // A device that is chosen before the permission is in force looks right, but the first sound comes from the usual one.
    if OUTPUT.with_borrow(|o| !o.is_empty()) {
        let page = web.clone();
        if may_choose(&web, true, Box::new(move || page.Navigate(&HSTRING::from(URL)))) {
            return Ok(());
        }
    }
    web.Navigate(&HSTRING::from(URL))
}
unsafe fn fullscreen(h: HWND, id: usize, on: bool) {
    if let Some((owner, style, place)) = FULL.get() {
        if on || id != owner {
            return;
        }
        FULL.set(None);
        SetWindowLongPtrW(h, GWL_STYLE, style);
        SetWindowPlacement(h, &place);
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    } else if on {
        let mut place: WINDOWPLACEMENT = std::mem::zeroed();
        place.length = size_of::<WINDOWPLACEMENT>() as u32;
        let mut screen: MONITORINFO = std::mem::zeroed();
        screen.cbSize = size_of::<MONITORINFO>() as u32;
        if GetWindowPlacement(h, &mut place) == 0
            || GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut screen) == 0
        {
            return;
        }
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        FULL.set(Some((id, style, place)));
        let r = screen.rcMonitor;
        SetWindowLongPtrW(h, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW as isize));
        SetWindowPos(
            h,
            HWND_TOP,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_FRAMECHANGED,
        );
    }
    InvalidateRect(h, null(), 0);
}
const URL: &str = "https://lx-view.invalid/";
/// Browsers tell the names of the output devices, and let one be chosen, only where the microphone is allowed as well.
/// That is for the page around: it never asks for the microphone, and what a plugin brings is closed off from both.
/// `then` comes when it is in force. False where the component is too old for it.
unsafe fn may_choose(web: &ICoreWebView2, on: bool, then: Box<dyn FnOnce() -> WinResult<()>>) -> bool {
    use wv_windows::core::Interface;
    let profile = web.cast::<ICoreWebView2_13>().and_then(|w| w.Profile()).and_then(|p| p.cast::<ICoreWebView2Profile4>());
    let Ok(profile) = profile else { return false };
    let state = if on { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DEFAULT };
    profile.SetPermissionState(COREWEBVIEW2_PERMISSION_KIND_MICROPHONE, &HSTRING::from(URL.trim_end_matches('/')), state, &SetPermissionStateCompletedHandler::create(Box::new(move |_| then()))).is_ok()
}
impl View {
    unsafe fn show(&mut self, h: HWND) -> WinResult<()> {
        let Some(c) = &self.controller else {
            return Ok(());
        };
        let mut rect = self.block.rect;
        let mut visible = rect.bottom > rect.top && !self.block.covered;
        if let Some((owner, _, _)) = FULL.get() {
            visible = owner == self.id;
            if visible {
                GetClientRect(h, &mut rect);
            }
        }
        let bounds = visible.then_some(wf::RECT {
            top: rect.top,
            left: rect.left,
            right: rect.right,
            bottom: rect.bottom,
        });
        if bounds != self.last {
            if let Some(r) = bounds {
                c.SetBounds(r)?
            }
            c.SetIsVisible(visible)?;
            self.last = bounds;
        }
        if self.block.film {
            film::settle(h, self.id, visible.then_some(rect));
        }
        if self.ready && self.chosen != self.block.chosen {
            if self.chosen["lxOutput"] != self.block.chosen["lxOutput"] {
                may_choose(&c.CoreWebView2()?, self.block.chosen["lxOutput"].as_str().is_some_and(|o| !o.is_empty()), Box::new(|| Ok(())));
            }
            c.CoreWebView2()?
                .PostWebMessageAsJson(&HSTRING::from(self.block.chosen.to_string()))?;
            self.chosen = self.block.chosen.clone();
        }
        if self.ready && self.dirty {
            c.CoreWebView2()?
                .PostWebMessageAsJson(&HSTRING::from(self.block.data.to_string()))?;
            self.dirty = false;
        }
        Ok(())
    }
}
/// Calls into the web component can bring further messages before they return. While the views are taken out for one
/// of them nothing else may look for them, or it is lost: it waits until they are back.
unsafe fn alone(h: HWND, run: impl FnOnce()) {
    if BUSY.replace(true) {
        MISSED.set(true);
        return;
    }
    run();
    BUSY.set(false);
    film::answer();
    if MISSED.replace(false) {
        PostMessageW(h, EVENT, 0, 0);
        InvalidateRect(h, null(), 0);
    }
}
pub(super) unsafe fn commit(h: HWND) {
    let Some(plan) = PLAN.take() else { return };
    alone(h, || commit_now(h, plan))
}
unsafe fn commit_now(h: HWND, plan: Vec<Block>) {
    // No RefCell borrow across COM calls or synchronous window notifications.
    let mut views = VIEWS.take();
    let mut old = views.drain(..);
    let mut next = Vec::new();
    for block in plan {
        let prev = old
            .next()
            .filter(|v| v.block.page == block.page && v.block.html == block.html && v.block.film == block.film);
        let mut view = if let Some(mut v) = prev {
            v.dirty |= v.block.data != block.data;
            v.block = block;
            if v.id == 0 && !v.block.old {
                v.id = new_view(h);
            }
            v
        } else {
            let id = if block.old { 0 } else { new_view(h) };
            View {
                id,
                block,
                controller: None,
                ready: false,
                dirty: true,
                chosen: Value::Null,
                failed: false,
                tries: 0,
                again: None,
                last: None,
            }
        };
        if let Err(e) = view.show(h) {
            send(h, view.id, Event::Fail(format!("show {e}")))
        }
        next.push(view);
    }
    drop(old);
    let leave = FULL
        .get()
        .filter(|(id, _, _)| !next.iter().any(|v| v.id == *id));
    VIEWS.replace(next);
    if let Some((id, _, _)) = leave {
        fullscreen(h, id, false)
    }
}
/// Tells the page of a view something. False if it is not ready for that yet.
unsafe fn tell(id: usize, text: &Value) -> bool {
    let found = VIEWS.with_borrow(|all| all.iter().find(|v| v.id == id && v.ready).and_then(|v| v.controller.clone()));
    let Some(web) = found.and_then(|c| c.CoreWebView2().ok()) else { return false };
    web.PostWebMessageAsJson(&HSTRING::from(text.to_string())).is_ok()
}
/// Keys go to the video that was clicked.
unsafe fn focus(id: usize) {
    let found = VIEWS.with_borrow(|all| all.iter().find(|v| v.id == id).and_then(|v| v.controller.clone()));
    if let Some(c) = found {
        let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    }
}
/// The web component of Windows does not always start, for one while it is updated or the computer is busy, and it
/// can end by itself. It gets more chances before the page says that there is none.
fn once_more(h: HWND, v: &mut View, why: &str) {
    eprintln!("[lx-embedded] {why}");
    if v.again.is_some() {
        return;
    }
    if let Some(c) = v.controller.take() {
        let _ = unsafe { c.Close() };
    }
    if v.tries >= 4 {
        v.failed = true;
        if !runtime() {
            wait_for_runtime(h);
        }
        return;
    }
    v.tries += 1;
    let wait = std::time::Duration::from_millis(250 << v.tries);
    v.again = Some(std::time::Instant::now() + wait);
    (v.ready, v.dirty, v.last) = (false, true, None);
    let h = h as usize;
    std::thread::spawn(move || {
        std::thread::sleep(wait + std::time::Duration::from_millis(20));
        unsafe { PostMessageW(h as HWND, EVENT, 0, 0) };
    });
}
/// Windows has its web component, as its installer writes it down.
pub(super) fn runtime() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    if std::env::var_os("LX_TEST_NO_WEBVIEW").is_some_and(|file| std::path::Path::new(&file).exists()) {
        return false;
    }
    const ID: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    [(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\"), (HKEY_LOCAL_MACHINE, r"SOFTWARE\"), (HKEY_CURRENT_USER, r"Software\")].iter().any(|(root, at)| {
        let (mut text, mut size) = ([0u16; 64], 128u32);
        let read = unsafe { RegGetValueW(*root, wide(&format!("{at}{ID}")).as_ptr(), wide("pv").as_ptr(), RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast(), &mut size) };
        read == 0 && text[0] != 0 && !String::from_utf16_lossy(&text).starts_with("0.0.0.0")
    })
}
/// Goes on by itself once the user has installed it.
fn wait_for_runtime(h: HWND) {
    static WAITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if WAITS.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let h = h as usize;
    std::thread::spawn(move || {
        while !runtime() && unsafe { IsWindow(h as HWND) } != 0 {
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        WAITS.store(false, std::sync::atomic::Ordering::Release);
        BACK.store(true, std::sync::atomic::Ordering::Release);
        unsafe { PostMessageW(h as HWND, EVENT, 0, 0) };
    });
}
static BACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Those that were given up begin again.
pub(super) unsafe fn try_again(h: HWND) {
    BACK.store(true, std::sync::atomic::Ordering::Release);
    PostMessageW(h, EVENT, 0, 0);
}
unsafe fn start_again(h: HWND) {
    if BACK.swap(false, std::sync::atomic::Ordering::AcqRel) {
        let mut views = VIEWS.take();
        for v in views.iter_mut().filter(|v| v.failed) {
            (v.failed, v.tries, v.again) = (false, 0, Some(std::time::Instant::now()));
        }
        VIEWS.replace(views);
        InvalidateRect(h, null(), 0);
    }

    let mut views = VIEWS.take();
    let mut now = vec![];
    for v in views.iter_mut().filter(|v| v.again.is_some_and(|t| t <= std::time::Instant::now())) {
        // Under a new number: what the last try still says is not about this one.
        if v.block.film {
            film::end(v.id);
        }
        v.again = None;
        v.id = NEXT.get();
        NEXT.set(v.id + 1);
        now.push(v.id);
    }
    VIEWS.replace(views);
    for id in now {
        begin_view(h, id);
    }
}
pub(super) unsafe fn dispatch(h: HWND) {
    alone(h, || dispatch_now(h))
}
unsafe fn dispatch_now(h: HWND) {
    start_again(h);
    for (id, event) in EVENTS.take() {
        let mut views = VIEWS.take();
        let Some(v) = views.iter_mut().find(|v| v.id == id && !v.failed) else {
            if let Event::Attach(c) = event {
                let _ = c.Close();
            }
            VIEWS.replace(views);
            continue;
        };
        let mut full = None;
        let mut action = None;
        let mut mpv = None;
        let mut quiet = false;
        match event {
            Event::Attach(c) => {
                if let Err(e) = c
                    .SetIsVisible(false)
                    .and_then(|_| attach(h, id, &c, &v.block.html, v.block.film))
                {
                    let _ = c.Close();
                    once_more(h, v, &format!("attach {e}"));
                } else {
                    v.controller = Some(c)
                }
            }
            Event::Fail(why) => {
                once_more(h, v, &why);
                full = Some(false);
            }
            Event::Full(on) => full = Some(on),
            Event::Message(mut m) => {
                if m["ready"] == true {
                    v.ready = true;
                    v.dirty = true;
                    v.chosen = Value::Null;
                } else if v.block.film && !m["film"].is_null() {
                    film::ask(h, id, m["n"].take(), m["film"].take());
                } else if let Some(on) = m["full"].as_bool().filter(|_| v.block.film) {
                    full = Some(on);
                } else if let Some(device) = m["unrouted"].as_str() {
                    lx_runtime::film::unrouted(device);
                } else if v.block.film && m["quiet"] == true {
                    quiet = true;
                } else if v.block.film && m["allow"] == true {
                    // The click that opened the page went to the window, so the view waits for one of its own.
                    if let Some(web) = v.controller.as_ref().and_then(|c| c.CoreWebView2().ok()) {
                        let _ = web.CallDevToolsProtocolMethod(&HSTRING::from("Runtime.evaluate"), &HSTRING::from(r#"{"expression":"film.play()","userGesture":true}"#), None);
                    }
                } else if let Some(what) = m["mpv"].as_str().filter(|_| v.block.film) {
                    mpv = Some((what.to_owned(), m["n"].clone()));
                } else if let Some(value) = m.get_mut("value").filter(|_| !v.block.run.is_empty()) {
                    action = Some((v.block.run.clone(), value.take()));
                }
            }
        }
        VIEWS.replace(views);
        if let Some(on) = full {
            fullscreen(h, id, on)
        }
        if quiet {
            film::quiet(h);
        }
        match mpv.as_ref().map(|(what, n)| (what.as_str(), n)) {
            Some(("look", n)) => {
                let now = picked::state().map(|snap| {
                    let mut now = serde_json::json!(snap.mpv);
                    now["note"] = language::say(&snap.mpv.note).as_ref().into();
                    now
                });
                tell(id, &serde_json::json!({ "answer": n, "state": now }));
            }
            Some(("install", _)) => tray::run(h, KernelCommand::Mpv { action: lx_contract::MpvAction::Install { then_use: false } }),
            Some(("stop", _)) => tray::run(h, KernelCommand::Mpv { action: lx_contract::MpvAction::Stop }),
            Some((what @ ("choose" | "choose-install"), _)) => {
                tray::run(h, KernelCommand::ActivatePlugin { plugin_id: lx_contract::MPV_VIDEO.into() });
                if what == "choose-install" {
                    tray::run(h, KernelCommand::Mpv { action: lx_contract::MpvAction::Install { then_use: false } });
                }
            }
            _ => {}
        }
        if let Some((run, value)) = action {
            tray::run(
                h,
                KernelCommand::Ui {
                    action: lx_contract::ui::UiAction::Press {
                        run,
                        value,
                        tracks: vec![],
                        list: String::new(),
                    },
                },
            );
        }
        InvalidateRect(h, null(), 0);
    }
}
pub(super) unsafe fn close(h: HWND) {
    if let Some((id, _, _)) = FULL.get() {
        fullscreen(h, id, false)
    }
    drop(VIEWS.take());
    for (_, event) in EVENTS.take() {
        if let Event::Attach(c) = event {
            let _ = c.Close();
        }
    }
}

#[test]
fn script_is_only_srcdoc_data() {
    let html = document("</script><script>top.location='https://example.invalid'</script>");
    assert_eq!(html.matches("</script>").count(), 1);
    assert!(html.contains("view.sandbox = 'allow-scripts'"));
    assert!(html.contains("event.source === view.contentWindow"));
    assert!(!html.contains("allow-same-origin"));
}
