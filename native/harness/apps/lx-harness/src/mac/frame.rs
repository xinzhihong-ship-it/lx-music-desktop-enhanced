//! The window has no title bar of its own to see: the page reaches up to the edge, and the three buttons of
//! macOS lie on it. The page says when an empty place of its top was pressed, and then the window follows the mouse.
use super::*;
use above::four;

/// Middle of the buttons below the edge of the window, and the first one from the left.
const MIDDLE: f64 = 23.;
const FIRST: f64 = 18.;
/// Presses that arrived, for checks.
static TAKEN: AtomicUsize = AtomicUsize::new(0);

pub unsafe fn whole() -> bool {
    !WINDOW.is_null() && send!(WINDOW, "styleMask"; usize) & 1 << 14 != 0
}
/// The page leaves no room for the buttons on the whole screen, where they are out of sight.
pub unsafe fn tell(whole: bool) {
    if !PAGE.is_null() {
        let script = format!("document.documentElement.classList.toggle('whole', {whole})");
        send!(PAGE, "evaluateJavaScript:completionHandler:", Id => text(&script), Id => NIL);
    }
}
unsafe fn button(i: usize) -> Id {
    send!(WINDOW, "standardWindowButton:", usize => i)
}
/// AppKit puts the buttons close to the edge, and again after every change of the size.
pub unsafe fn lights() {
    if WINDOW.is_null() || whole() {
        return;
    }
    let close = button(0);
    let bar = if close.is_null() { NIL } else { send!(close, "superview") };
    let holder = if bar.is_null() { NIL } else { send!(bar, "superview") };
    let window = if holder.is_null() { NIL } else { send!(holder, "superview") };
    if window.is_null() {
        return;
    }
    let (all, mut r) = (four(window, "bounds"), four(holder, "frame"));
    (r.1, r.3) = (all.3 - MIDDLE * 2., MIDDLE * 2.);
    send!(holder, "setFrame:", Rect => r; ());
    let high = four(bar, "bounds").3;
    let (one, two) = (four(close, "frame"), button(1));
    let step = if two.is_null() { 20. } else { (four(two, "frame").0 - one.0).clamp(16., 30.) };
    for i in 0..3 {
        let b = button(i);
        if !b.is_null() {
            let r = four(b, "frame");
            send!(b, "setFrameOrigin:", Size => Size(FIRST + step * i as f64, ((high - r.3) / 2.).round()); ());
        }
    }
}
/// A new title makes AppKit put them back, at once or when it draws next.
pub unsafe fn keep_lights() {
    if !WINDOW.is_null() && !button(0).is_null() && four(button(0), "frame").0 != FIRST {
        lights();
    }
}
pub unsafe extern "C" fn resized(_: Id, _: Sel, _: Id) {
    lights();
}
pub unsafe extern "C" fn fills(_: Id, _: Sel, _: Id) {
    tell(true);
}
// Keep the video in the original WKWebView. AppKit owns the transition and
// reports its actual result, including Escape, the green button and failures.
unsafe fn report_fullscreen(on: bool) {
    if !PAGE.is_null() {
        let script = format!("window.dispatchEvent(new CustomEvent('lx-window-fullscreen',{{detail:{on}}}))");
        send!(PAGE, "evaluateJavaScript:completionHandler:", Id => text(&script), Id => NIL; ());
    }
}
pub unsafe extern "C" fn filled(_: Id, _: Sel, _: Id) {
    report_fullscreen(true);
}
pub unsafe extern "C" fn stands(_: Id, _: Sel, _: Id) {
    tell(false);
    report_fullscreen(false);
    lights();
}

/// Only the main LX page can request a native window operation.
pub unsafe extern "C" fn said(_: Id, _: Sel, _: Id, message: Id) {
    if WINDOW.is_null() || !send!(send!(message, "frameInfo"), "isMainFrame"; bool) {
        return;
    }
    let body = send!(message, "body");
    if !send!(body, "isKindOfClass:", Id => class("NSString"); bool) {
        return;
    }
    match read(body).as_str() {
        op @ ("video-enter" | "video-exit") => {
            let now = whole();
            if now == (op == "video-enter") || !send!(WINDOW, "isVisible"; bool) {
                report_fullscreen(now);
            } else {
                send!(WINDOW, "toggleFullScreen:", Id => NIL; ());
            }
            return;
        }
        "take" => {}
        _ => return,
    }
    TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let event = send!(send!(class("NSApplication"), "sharedApplication"), "currentEvent");
    // The page answers a moment later: the button may be up again.
    let kind = if event.is_null() { 0 } else { send!(event, "type"; usize) };
    if WINDOW.is_null() || whole() || kind != 1 && kind != 6 {
        return;
    }
    if send!(event, "clickCount"; isize) != 2 {
        return send!(WINDOW, "performWindowDragWithEvent:", Id => event; ());
    }
    // What a double click on a title bar does is chosen in the settings of macOS.
    match read(send!(send!(class("NSUserDefaults"), "standardUserDefaults"), "stringForKey:", Id => text("AppleActionOnDoubleClick"))).as_str() {
        "None" => {}
        "Minimize" => send!(WINDOW, "performMiniaturize:", Id => NIL; ()),
        _ => send!(WINDOW, "performZoom:", Id => NIL; ()),
    }
}

/// The page, whose top also takes the first click while another program is in front, as a title bar does.
pub unsafe fn page_class() -> Id {
    let made = objc_allocateClassPair(class("WKWebView"), c"LXMusicPage".as_ptr(), 0);
    if made.is_null() {
        return class("WKWebView");
    }
    class_addMethod(made, sel("acceptsFirstMouse:"), first_click as *const c_void, c"B@:@".as_ptr());
    objc_registerClassPair(made);
    made
}
unsafe extern "C" fn first_click(view: Id, name: Sel, event: Id) -> bool {
    if !event.is_null() && four(view, "bounds").3 - send!(event, "locationInWindow"; Size).1 < 56. {
        return true;
    }
    let find = libc::dlsym(libc::RTLD_DEFAULT, c"class_getMethodImplementation".as_ptr());
    if find.is_null() {
        return false;
    }
    let find: unsafe extern "C" fn(Id, Sel) -> *const c_void = std::mem::transmute(find);
    let usual: unsafe extern "C" fn(Id, Sel, Id) -> bool = std::mem::transmute(find(class("WKWebView"), name));
    usual(view, name, event)
}

/// For checks: a click at a place counted from the upper left corner, as if macOS had told the window of it.
pub unsafe fn press(x: f64, y: f64) {
    if WINDOW.is_null() {
        return;
    }
    let at = Size(x, four(WINDOW, "frame").3 - y);
    for kind in [1usize, 2] {
        let event = send!(class("NSEvent"), "mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:",
            usize => kind, Size => at, usize => 0, f64 => 0., isize => send!(WINDOW, "windowNumber"; isize), Id => NIL, isize => 0, isize => 1, f32 => 1.);
        send!(WINDOW, "sendEvent:", Id => event; ());
    }
}
/// For checks: another size.
pub unsafe fn resize(w: f64, h: f64) {
    if !WINDOW.is_null() {
        let r = four(WINDOW, "frame");
        send!(WINDOW, "setFrame:display:", Rect => Rect(r.0, r.1, w, h), bool => true; ());
    }
}
/// For checks: where the buttons are, and who gets a click at the top.
pub unsafe fn report() -> serde_json::Value {
    if WINDOW.is_null() {
        return serde_json::Value::Null;
    }
    let all = four(WINDOW, "frame");
    let theme = send!(send!(WINDOW, "contentView"), "superview");
    let lights: Vec<_> = (0..3).map(|i| button(i)).filter(|b| !b.is_null()).map(|b| {
        let r = send_rect(b);
        [r.0 + r.2 / 2., all.3 - r.1 - r.3 / 2., r.2, r.3]
    }).collect();
    let who = |x: f64, y: f64| {
        let v = send!(theme, "hitTest:", Size => Size(x, all.3 - y));
        if v.is_null() { String::new() } else { read(send!(v, "className")) }
    };
    let page = four(PAGE, "frame");
    let hits: Vec<_> = [(300., 6.), (300., 20.), (300., 40.), (all.2 - 30., 20.)].iter().map(|p| who(p.0, p.1)).collect();
    let on_lights: Vec<_> = lights.iter().map(|l| who(l[0], l[1])).collect();
    serde_json::json!({ "size": [all.2, all.3], "page": [page.0, page.1, page.2, page.3], "lights": lights, "hits": hits, "on_lights": on_lights, "taken": TAKEN.load(std::sync::atomic::Ordering::Relaxed) })
}
/// The place of a view in its window.
unsafe fn send_rect(view: Id) -> Rect {
    let r = four(view, "bounds");
    let low = send!(view, "convertPoint:toView:", Size => Size(r.0, r.1), Id => NIL; Size);
    let high = send!(view, "convertPoint:toView:", Size => Size(r.0 + r.2, r.1 + r.3), Id => NIL; Size);
    Rect(low.0.min(high.0), low.1.min(high.1), (high.0 - low.0).abs(), (high.1 - low.1).abs())
}
