//! What the lyrics above the desktop and the lyrics island share: windows without a frame, their
//! timers, menus and the state of the player. Only the main thread comes here.
use super::*;
use lx_contract::KernelSnapshot;
use std::sync::atomic::AtomicBool;

/// Points from the top left corner of the first screen downwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Place {
    pub fn has(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn meets(&self, o: &Place) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}
pub struct Screen {
    pub all: Place,
    /// Without the menu bar and the Dock.
    pub free: Place,
    pub notch: bool,
}

/// Four numbers that a method returns. Intel has another entry for these.
pub unsafe fn four(to: Id, name: &str) -> Rect {
    let entry = if cfg!(target_arch = "x86_64") { c"objc_msgSend_stret" } else { c"objc_msgSend" };
    let call: unsafe extern "C" fn(Id, Sel) -> Rect = std::mem::transmute(libc::dlsym(libc::RTLD_DEFAULT, entry.as_ptr()));
    call(to, sel(name))
}
unsafe fn height() -> f64 {
    let first = send!(send!(class("NSScreen"), "screens"), "firstObject");
    if first.is_null() { 0. } else { four(first, "frame").3 }
}
pub unsafe fn screens() -> Vec<Screen> {
    let all = send!(class("NSScreen"), "screens");
    let base = height();
    let place = |r: Rect| Place { x: r.0, y: base - r.1 - r.3, w: r.2, h: r.3 };
    (0..send!(all, "count"; usize))
        .map(|i| {
            let s = send!(all, "objectAtIndex:", usize => i);
            Screen { all: place(four(s, "frame")), free: place(four(s, "visibleFrame")), notch: knows(s, "safeAreaInsets") && four(s, "safeAreaInsets").0 > 0. }
        })
        .collect()
}
/// The screen where this place is, or the nearest one.
pub unsafe fn screen_of(place: &Place) -> Option<Screen> {
    let middle = (place.x + place.w / 2., place.y + place.h / 2.);
    let far = |s: &Screen| {
        let out = |v: f64, from: f64, long: f64| (from - v).max(v - from - long).max(0.);
        out(middle.0, s.all.x, s.all.w).powi(2) + out(middle.1, s.all.y, s.all.h).powi(2)
    };
    screens().into_iter().min_by(|a, b| far(a).total_cmp(&far(b)))
}
pub unsafe fn mouse() -> (f64, f64) {
    if let Some(told) = *TOLD.lock().unwrap_or_else(|e| e.into_inner()) {
        return told;
    }
    let p = send!(class("NSEvent"), "mouseLocation"; Size);
    (p.0, height() - p.1)
}
/// Where a check says the mouse is, without moving it. No number is on both windows, but on none of their buttons.
static TOLD: Mutex<Option<(f64, f64)>> = Mutex::new(None);
fn tell(place: Option<(f64, f64)>) {
    *TOLD.lock().unwrap_or_else(|e| e.into_inner()) = place;
}
/// Where in the view the mouse did something.
pub unsafe fn spot_of(event: Id, view: Id) -> (f64, f64) {
    let p = send!(event, "locationInWindow"; Size);
    let p = send!(view, "convertPoint:fromView:", Size => p, Id => NIL; Size);
    (p.0, p.1)
}

/// A window without a frame that never takes the keyboard, and its view.
pub unsafe fn panel(kind: &str, level: isize, hide_from_full_screen: bool) -> (Id, Id) {
    let first = Rect(0., 0., 10., 10.);
    // Without a title bar, and a click there leaves the other program in front.
    let w = send!(send!(class("LXOverlay"), "alloc"), "initWithContentRect:styleMask:backing:defer:", Rect => first, usize => 1 << 7, usize => 2, bool => false);
    send!(w, "setReleasedWhenClosed:", bool => false; ());
    send!(w, "setOpaque:", bool => false; ());
    send!(w, "setBackgroundColor:", Id => send!(class("NSColor"), "clearColor"); ());
    send!(w, "setHasShadow:", bool => false; ());
    send!(w, "setHidesOnDeactivate:", bool => false; ());
    send!(w, "setAnimationBehavior:", isize => 2; ());
    send!(w, "setExcludedFromWindowsMenu:", bool => true; ());
    let view = send!(send!(class(kind), "alloc"), "initWithFrame:", Rect => first);
    send!(w, "setContentView:", Id => view; ());
    send!(view, "release"; ());
    send!(w, "setLevel:", isize => level; ());
    spaces(w, hide_from_full_screen);
    (w, view)
}
/// On every desktop, and beside a program that fills the screen only if wanted.
pub unsafe fn spaces(w: Id, hide_from_full_screen: bool) {
    let kinds = 1 | 1 << 4 | 1 << 6 | if hide_from_full_screen { 1 << 9 } else { 1 << 8 };
    send!(w, "setCollectionBehavior:", usize => kinds; ());
}
pub unsafe fn put(w: Id, p: Place) {
    send!(w, "setFrame:display:", Rect => Rect(p.x, height() - p.y - p.h, p.w, p.h), bool => false; ());
}
pub unsafe fn redraw(view: Id) {
    send!(view, "setNeedsDisplay:", bool => true; ());
}
pub unsafe fn drop_window(w: Id) {
    send!(w, "orderOut:", Id => NIL; ());
    send!(w, "release"; ());
}
pub unsafe fn context() -> Id {
    send!(send!(class("NSGraphicsContext"), "currentContext"), "CGContext")
}
/// A view that counts from the top, with these methods besides.
pub unsafe fn view_class(name: &CStr, methods: &[Method]) {
    unsafe extern "C" fn yes(_: Id, _: Sel) -> bool {
        true
    }
    unsafe extern "C" fn first(_: Id, _: Sel, _: Id) -> bool {
        true
    }
    let made = objc_allocateClassPair(class("NSView"), name.as_ptr(), 0);
    let own: [Method; 2] = [("isFlipped", yes as *const c_void, "B@:"), ("acceptsFirstMouse:", first as *const c_void, "B@:@")];
    for (name, code, types) in own.iter().chain(methods) {
        class_addMethod(made, sel(name), *code, CString::new(*types).unwrap().as_ptr());
    }
    objc_registerClassPair(made);
}

/// Calls a method of the helper once after so many seconds, also while a menu is open. An earlier wish is forgotten.
pub unsafe fn later(name: &str, seconds: f64) {
    let modes = send!(class("NSArray"), "arrayWithObject:", Id => text("kCFRunLoopCommonModes"));
    send!(class("NSObject"), "cancelPreviousPerformRequestsWithTarget:selector:object:", Id => HELPER, Sel => sel(name), Id => NIL; ());
    send!(HELPER, "performSelector:withObject:afterDelay:inModes:", Sel => sel(name), Id => NIL, f64 => seconds, Id => modes; ());
}
/// Timers bring no pool of their own.
pub unsafe fn pooled(work: impl FnOnce()) {
    let pool = send!(class("NSAutoreleasePool"), "new");
    work();
    send!(pool, "drain"; ());
}

/// Done before this returns when the player is ours, so that nothing old is seen afterwards.
pub fn act_now(command: serde_json::Value) {
    match &app().kernel {
        Some(kernel) => {
            if let Ok(cmd) = serde_json::from_value(command) {
                let _ = kernel.lock().unwrap_or_else(|e| e.into_inner()).execute(cmd);
            }
            unsafe { later("lxFollow:", 0.) }
        }
        None => act(command),
    }
}
pub fn options(settings: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "cmd": "options", "action": { "op": "set", "settings": settings } })
}

/// The state of a player in another process, and when it was seen.
static FAR: Mutex<Option<(KernelSnapshot, Instant)>> = Mutex::new(None);
static ANY: AtomicBool = AtomicBool::new(false);
/// A panel that stays where it is put: AppKit would push it below the menu bar.
unsafe fn overlay_class() {
    unsafe extern "C" fn there(_: Id, _: Sel, wanted: Rect, _: Id) -> Rect {
        wanted
    }
    let made = objc_allocateClassPair(class("NSPanel"), c"LXOverlay".as_ptr(), 0);
    let types = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{CGRect={CGPoint=dd}{CGSize=dd}}@";
    class_addMethod(made, sel("constrainFrameRect:toScreen:"), there as *const c_void, types.as_ptr());
    objc_registerClassPair(made);
}
pub fn begin() {
    if app().kernel.is_none() {
        std::thread::spawn(|| loop {
            if let Some(snap) = ask(&app().url, "GET", "/api/snapshot", "").and_then(|v| serde_json::from_value(v).ok()) {
                *FAR.lock().unwrap_or_else(|e| e.into_inner()) = Some((snap, Instant::now()));
            }
            std::thread::sleep(Duration::from_millis(if ANY.load(Ordering::Relaxed) { 400 } else { 1200 }));
        });
    }
    unsafe {
        overlay_class();
        desk::register();
        hint::register();
        island::register();
        system::register();
        later("lxFollow:", 0.1);
    }
}
/// Opens, updates or closes both windows a few times a second. In between they go on by themselves.
pub unsafe extern "C" fn follow(_: Id, _: Sel, _: Id) {
    pooled(|| {
        let seen = match &app().kernel {
            Some(kernel) => kernel.try_lock().ok().map(|mut k| (k.snapshot(LABEL), Instant::now())),
            None => FAR.lock().unwrap_or_else(|e| e.into_inner()).take(),
        };
        if let Some((snap, when)) = seen {
            speak(&snap.language);
            let island_on = snap.plugins.iter().any(|p| p.enabled && p.manifest.id == island::ID);
            OPEN.store(snap.playback.desktop_lyrics_open, Ordering::Relaxed);
            ISLAND.store(island_on, Ordering::Relaxed);
            desk::follow(&snap, when);
            island::follow(&snap, when, island_on);
            system::follow(&snap, when);
            ANY.store(snap.playback.desktop_lyrics_open || island_on || system::hurry(), Ordering::Relaxed);
        }
        photograph();
        later("lxFollow:", if ANY.load(Ordering::Relaxed) { 0.25 } else { 0.7 });
    })
}
static OPEN: AtomicBool = AtomicBool::new(false);
static ISLAND: AtomicBool = AtomicBool::new(false);
pub unsafe extern "C" fn toggle_desk(_: Id, _: Sel, _: Id) {
    act_now(serde_json::json!({ "cmd": "toggle-desktop-lyrics" }));
}
pub unsafe extern "C" fn toggle_island(_: Id, _: Sel, _: Id) {
    act_now(serde_json::json!({ "cmd": "toggle-plugin", "plugin_id": island::ID }));
}
/// Puts the marks in the menus.
pub unsafe extern "C" fn validate(_: Id, _: Sel, item: Id) -> bool {
    let action = send!(item, "action"; Sel);
    for (name, on) in [("lxDesk:", &OPEN), ("lxIsland:", &ISLAND)] {
        if action == sel(name) {
            send!(item, "setState:", isize => isize::from(on.load(Ordering::Relaxed)); ());
        }
    }
    if let Some(on) = system::mark(action) {
        send!(item, "setState:", isize => isize::from(on); ());
    }
    true
}

/// What an entry of a menu does.
#[derive(Clone)]
pub enum Pick {
    Act(serde_json::Value),
    /// The colour panel of macOS.
    Palette,
    Settings,
    Window,
}
static PICKS: Mutex<Vec<Pick>> = Mutex::new(Vec::new());
/// Opens at the mouse. No state may be held: the timers go on while it is open.
pub unsafe fn menu(items: Vec<(String, bool, Option<Pick>)>) {
    let menu = send!(new_menu(""), "autorelease");
    let mut picks = PICKS.lock().unwrap_or_else(|e| e.into_inner());
    picks.clear();
    for (name, on, pick) in items {
        let Some(pick) = pick else {
            send!(menu, "addItem:", Id => send!(class("NSMenuItem"), "separatorItem"); ());
            continue;
        };
        let item = send!(menu, "addItemWithTitle:action:keyEquivalent:", Id => text(&name), Sel => sel("lxPick:"), Id => text(""));
        send!(item, "setTarget:", Id => HELPER; ());
        send!(item, "setTag:", isize => picks.len() as isize; ());
        send!(item, "setState:", isize => isize::from(on); ());
        picks.push(pick);
    }
    drop(picks);
    let at = send!(class("NSEvent"), "mouseLocation"; Size);
    send!(menu, "popUpMenuPositioningItem:atLocation:inView:", Id => NIL, Size => at, Id => NIL; bool);
}
pub unsafe extern "C" fn picked(_: Id, _: Sel, item: Id) {
    let pick = PICKS.lock().unwrap_or_else(|e| e.into_inner()).get(send!(item, "tag"; isize) as usize).cloned();
    match pick {
        Some(Pick::Act(command)) => act_now(command),
        Some(Pick::Palette) => {
            let panel = send!(class("NSColorPanel"), "sharedColorPanel");
            send!(panel, "setTarget:", Id => HELPER; ());
            send!(panel, "setAction:", Sel => sel("lxColor:"); ());
            send!(panel, "setLevel:", isize => 102; ());
            send!(panel, "orderFrontRegardless"; ());
        }
        Some(Pick::Settings) => open_settings(Some("desktop")),
        Some(Pick::Window) => window(NIL, std::ptr::null(), NIL),
        None => {}
    }
}
pub unsafe extern "C" fn colored(_: Id, _: Sel, panel: Id) {
    let own = send!(send!(panel, "color"), "colorUsingColorSpace:", Id => send!(class("NSColorSpace"), "sRGBColorSpace"));
    if !own.is_null() {
        let part = |v: f64| (v.clamp(0., 1.) * 255.).round() as u8;
        let (r, g, b) = (send!(own, "redComponent"; f64), send!(own, "greenComponent"; f64), send!(own, "blueComponent"; f64));
        act_now(desk::set(serde_json::json!({ "played": format!("#{:02X}{:02X}{:02X}", part(r), part(g), part(b)) })));
    }
}

/// Presses the mouse at `x` and `y` of a window, moves it and lets go, for this program only.
unsafe fn pull(w: Id, view: Id, [x, y, dx, dy]: [f64; 4]) {
    let (r, high) = (four(w, "frame"), four(view, "bounds").3);
    let from = (r.0 + x, height() - r.1 - r.3 + y);
    let send = |kind: usize, to: (f64, f64)| {
        tell(Some(to));
        // The window may have moved along since.
        let r = four(w, "frame");
        let (x, y) = (to.0 - r.0, to.1 - (height() - r.1 - r.3));
        let event = send!(class("NSEvent"), "mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:",
            usize => kind, Size => Size(x, high - y), usize => 0, f64 => 0., isize => send!(w, "windowNumber"; isize), Id => NIL, isize => 0, isize => 1, f32 => 1.);
        send!(w, "sendEvent:", Id => event; ());
    };
    tell(Some(from));
    desk::tick(NIL, std::ptr::null(), NIL);
    island::tick(NIL, std::ptr::null(), NIL);
    send(1, from);
    if (dx, dy) != (0., 0.) {
        send(6, (from.0 + dx / 2., from.1 + dy / 2.));
        send(6, (from.0 + dx, from.1 + dy));
    }
    send(2, (from.0 + dx, from.1 + dy));
}

/// For checks (`LX_OVERLAY_SHOTS` is a folder): the file `want` there holds a name, and after it `hover` if the
/// mouse shall seem to be there, or `desk x y` (or `island`) to rest it there, or `desk x y dx dy` to press and
/// pull. Then the windows are saved under the name, with what is known of them.
unsafe fn photograph() {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    static NEXT: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let Some(folder) = FOLDER.get_or_init(|| std::env::var_os("LX_OVERLAY_SHOTS").map(PathBuf::from)) else { return };
    let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    if next.is_none() {
        let Ok(want) = std::fs::read_to_string(folder.join("want")) else { return };
        let _ = std::fs::remove_file(folder.join("want"));
        let words: Vec<&str> = want.split_whitespace().collect();
        let at: Vec<f64> = words.iter().skip(2).filter_map(|w| w.parse().ok()).collect();
        let on = match words.get(1) {
            Some(&"desk") => desk::window(),
            Some(&"island") => island::window(),
            // A key as the system would tell it.
            Some(&"press") => { if let [x, y] = at[..] { frame::press(x, y) }; None }
            Some(&"size") => { if let [w, h] = at[..] { frame::resize(w, h) }; None }
            Some(&"key") => { system::press(words.get(2).copied().unwrap_or_default()); None }
            _ => None,
        };
        match (on, at.as_slice()) {
            (Some((w, view)), [x, y, dx, dy]) => pull(w, view, [*x, *y, *dx, *dy]),
            (Some((w, _)), [x, y]) => {
                let r = four(w, "frame");
                tell(Some((r.0 + x, height() - r.1 - r.3 + y)));
            }
            _ => tell(want.contains("hover").then_some((f64::NAN, 0.))),
        }
        // Time to grow, to fade and to draw.
        *next = Some((want.split_whitespace().next().unwrap_or("x").into(), Instant::now() + Duration::from_millis(900)));
    }
    if next.as_ref().is_some_and(|n| Instant::now() < n.1) {
        return;
    }
    let (name, _) = next.take().unwrap();
    let mut known = serde_json::Map::new();
    for (kind, found) in [("desk", desk::window()), ("island", island::window()), ("hint", hint::window())] {
        let Some((w, view)) = found else { continue };
        let all = four(view, "bounds");
        let copy = send!(view, "bitmapImageRepForCachingDisplayInRect:", Rect => all);
        send!(view, "cacheDisplayInRect:toBitmapImageRep:", Rect => all, Id => copy; ());
        let data = send!(copy, "representationUsingType:properties:", usize => 4, Id => send!(class("NSDictionary"), "dictionary"));
        send!(data, "writeToFile:atomically:", Id => text(&folder.join(format!("{name}-{kind}.png")).to_string_lossy()), bool => true; bool);
        let r = four(w, "frame");
        known.insert(kind.into(), serde_json::json!({
            "frame": [r.0, height() - r.1 - r.3, r.2, r.3], "level": send!(w, "level"; isize), "visible": send!(w, "isVisible"; bool),
            "through": send!(w, "ignoresMouseEvents"; bool), "key": send!(w, "isKeyWindow"; bool), "spaces": send!(w, "collectionBehavior"; usize),
        }));
    }
    let all: Vec<_> = screens().iter().map(|s| serde_json::json!({ "all": [s.all.x, s.all.y, s.all.w, s.all.h], "free": [s.free.x, s.free.y, s.free.w, s.free.h], "notch": s.notch })).collect();
    known.insert("screens".into(), all.into());
    known.insert("system".into(), system::report());
    tell(None);
    let _ = std::fs::write(folder.join(format!("{name}.json")), serde_json::Value::Object(known).to_string());
}
