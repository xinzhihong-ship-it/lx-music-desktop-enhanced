//! The picture of a plugin's video: MPV draws into a window above the web view with the controls. That view
//! says where, and gets the mouse of this window, which is disabled so that MPV never sees it.
use super::*;
use std::sync::{mpsc::Sender, Mutex, OnceLock};
use windows_sys::Win32::Graphics::Gdi::CreateRectRgn;

struct Said {
    view: usize,
    order: Value,
    state: Value,
}
struct Order {
    h: isize,
    view: usize,
    number: Value,
    what: Value,
}
static SAID: Mutex<Vec<Said>> = Mutex::new(Vec::new());
static WORK: OnceLock<Sender<Order>> = OnceLock::new();
#[derive(Clone, Copy, Default, PartialEq)]
struct Spot {
    at: [i32; 4],
    seen: [i32; 2],
}
struct Screen {
    /// The view that has it. There is one, further videos of a page play in their web views.
    view: usize,
    window: HWND,
    room: Option<RECT>,
    wish: Option<Spot>,
    shown: Option<RECT>,
    placed: Option<(RECT, [i32; 2])>,
    last: (i32, i32),
}
thread_local! {
    static SCREEN: RefCell<Screen> = const { RefCell::new(Screen { view: 0, window: null_mut(), room: None, wish: None, shown: None, placed: None, last: (0, 0) }) };
    static MUSIC: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn take(view: usize) -> bool {
    SCREEN.with_borrow_mut(|s| {
        if s.view != 0 && s.view != view {
            return false;
        }
        s.view = view;
        true
    })
}
fn work(order: Order) {
    let sender = WORK.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Order>();
        // One after the other: starting MPV takes a moment, and nothing may overtake it.
        std::thread::spawn(move || {
            for o in rx {
                let done = if o.what["op"] == "state" { std::result::Result::Ok(()) } else { lx_runtime::film::act(&o.what).map_err(|e| e.to_string()) };
                if o.view == 0 {
                    continue;
                }
                let mut state = lx_runtime::film::state();
                if let Err(e) = done {
                    state["error"] = e.into();
                }
                SAID.lock().unwrap_or_else(|e| e.into_inner()).push(Said { view: o.view, order: o.number, state });
                unsafe { PostMessageW(o.h as HWND, EVENT, 0, 0) };
            }
        });
        tx
    });
    let _ = sender.send(order);
}
/// The page of the view is gone.
pub(super) fn end(view: usize) {
    let _ = SCREEN.try_with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        if s.view != view {
            return;
        }
        (s.view, s.room, s.wish, s.shown, s.placed) = (0, None, None, None, None);
        unsafe { ShowWindow(s.window, SW_HIDE) };
        drop(s);
        work(Order { h: 0, view: 0, number: Value::Null, what: serde_json::json!({ "op": "close" }) });
    });
}
unsafe fn window(h: HWND) -> HWND {
    let class = wide("LXFilmHost");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(DefWindowProcW),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: GetModuleHandleW(null()),
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
    };
    RegisterClassW(&wc);
    CreateWindowExW(0, class.as_ptr(), null(), WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 16, 9, h, null_mut(), wc.hInstance, null())
}
pub(super) unsafe fn ask(h: HWND, view: usize, number: Value, what: Value) {
    let mine = SCREEN.with_borrow_mut(|s| {
        if s.view != view {
            return false;
        }
        if s.window.is_null() {
            s.window = window(h);
            lx_runtime::film::lend(s.window as isize);
        }
        if what["op"] == "place" {
            let scale = what["scale"].as_f64().filter(|n| (0.25..=8.).contains(n)).unwrap_or(1.);
            let n = |v: &Value| (v.as_f64().unwrap_or_default().clamp(-1e5, 1e5) * scale).round() as i32;
            let (at, seen) = (&what["at"], &what["seen"]);
            s.wish = (what["on"] == true).then(|| Spot { at: [n(&at[0]), n(&at[1]), n(&at[2]), n(&at[3])], seen: [n(&seen[0]), n(&seen[1])] });
        }
        true
    });
    if mine {
        lay();
        work(Order { h: h as isize, view, number, what });
    }
}
/// Where the web view lies, or nothing while something covers it.
pub(super) unsafe fn settle(_: HWND, view: usize, room: Option<RECT>) {
    if SCREEN.with_borrow_mut(|s| s.view == view && { s.room = room; true }) {
        lay();
    }
}
unsafe fn lay() {
    SCREEN.with_borrow_mut(|s| {
        if s.window.is_null() {
            return;
        }
        let want = s.room.zip(s.wish).filter(|(_, w)| w.at[2] > 0 && w.at[3] > 0 && w.seen[1] > w.seen[0]);
        let Some((room, w)) = want else {
            if s.shown.take().is_some() {
                ShowWindow(s.window, SW_HIDE);
            }
            return;
        };
        let r = RECT { left: room.left + w.at[0], top: room.top + w.at[1], right: room.left + w.at[0] + w.at[2], bottom: room.top + w.at[1] + w.at[3] };
        let same = s.placed.is_some_and(|(o, seen)| (o.left, o.top, o.right, o.bottom) == (r.left, r.top, r.right, r.bottom) && seen == w.seen);
        if !same {
            MoveWindow(s.window, r.left, r.top, w.at[2], w.at[3], 0);
            // The system keeps the region it is given. The controls are seen through what it leaves out.
            SetWindowRgn(s.window, CreateRectRgn(0, w.seen[0], w.at[2], w.seen[1]), 1);
            s.placed = Some((r, w.seen));
        }
        if s.shown.is_none() {
            SetWindowPos(s.window, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        s.shown = Some(RECT { top: r.top + w.seen[0], bottom: r.top + w.seen[1], ..r });
    });
}
pub(super) unsafe fn answer() {
    let mut all = std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()));
    let view = SCREEN.with_borrow(|s| s.view);
    // The page asks before it says that it is ready. An answer that is too early waits, as the page waits for it.
    all.retain(|s| s.view == view && !tell(s.view, &serde_json::json!({ "answer": s.order, "state": s.state })));
    if !all.is_empty() {
        SAID.lock().unwrap_or_else(|e| e.into_inner()).splice(0..0, all);
    }
}
/// The mouse over the picture, in the client area of the main window. True if it was there.
pub(crate) unsafe fn pointer(x: i32, y: i32, what: &str) -> bool {
    let view = SCREEN.with_borrow_mut(|s| {
        let inside = s.shown.is_some_and(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom);
        // Windows says that the mouse moved when something below it changes, too.
        let news = what != "move" || std::mem::replace(&mut s.last, (x, y)) != (x, y);
        (inside && news).then_some(s.view)
    });
    let Some(view) = view else { return false };
    if what == "tap" {
        focus(view);
    }
    tell(view, &serde_json::json!({ "pointer": what }));
    true
}
/// The video begins: the music stops.
pub(super) unsafe fn quiet(h: HWND) {
    let Some(k) = tray::kernel() else { return };
    let playing = k.lock().unwrap().snapshot("Windows").playback.playing;
    // Until it is seen to be quiet: a picture of before still says that it plays, and that is no new music.
    MUSIC.set(playing);
    if playing {
        tray::run(h, KernelCommand::TogglePlay);
    }
}
/// The music begins: the video stops.
pub(crate) unsafe fn music(playing: bool) {
    if playing && !MUSIC.replace(playing) {
        let view = SCREEN.with_borrow(|s| s.view);
        if view != 0 {
            tell(view, &serde_json::json!({ "pause": true }));
        }
    }
    MUSIC.set(playing);
}
