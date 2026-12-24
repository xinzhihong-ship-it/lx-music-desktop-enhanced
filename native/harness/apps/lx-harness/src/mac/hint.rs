//! What a button does, in words beside it once the mouse has rested there: for the windows above the
//! desktop, which have nothing but icons.
use super::{above::*, draw::*, *};
use lx_contract::overlay::{self, HINT};
use std::cell::RefCell;

/// Where a hint belongs: its button on the screen, and the side that is free, see `overlay::hint_place`.
#[derive(Clone, Copy, PartialEq)]
pub struct Side {
    pub button: Place,
    pub upright: bool,
    pub before: bool,
}
struct Hint {
    window: Id,
    view: Id,
    /// The window it speaks for.
    of: Id,
    shown: (String, Side, String),
    line: Line,
}
thread_local! { static SHOWN: RefCell<Option<Hint>> = const { RefCell::new(None) }; }

pub fn window() -> Option<(Id, Id)> {
    SHOWN.with(|cell| cell.try_borrow().ok()?.as_ref().map(|h| (h.window, h.view)))
}
pub unsafe fn register() {
    view_class(c"LXHint", &[("drawRect:", draw as *const c_void, "v@:{CGRect={CGPoint=dd}{CGSize=dd}}")]);
}
/// Shows the text, which is in the language of the interface already, or takes the hint of this window away.
pub unsafe fn show(of: Id, wish: Option<(String, Side)>, family: &str) {
    let Some((words, side)) = wish else { return hide(of) };
    let new = (words, side, family.to_string());
    if SHOWN.with(|cell| cell.borrow().as_ref().is_some_and(|h| h.of == of && h.shown == new)) {
        return;
    }
    let old = SHOWN.with(|cell| cell.borrow_mut().take());
    let fresh = old.is_none();
    let (window, view) = old.map_or_else(
        || {
            // Above the lyrics, wherever they are.
            let (window, view) = panel("LXHint", 102, false);
            send!(window, "setIgnoresMouseEvents:", bool => true; ());
            (window, view)
        },
        |h| (h.window, h.view),
    );
    let [letters, room, above, _, gap] = HINT.map(f64::from);
    let line = Line::new(&new.0, &font(family, letters, false), false);
    let (w, h) = ((line.width + room * 2.).ceil(), (line.up + line.down + above * 2.).ceil());
    let b = side.button;
    let s = screen_of(&b).map_or(b, |s| s.all);
    let (x, y) = overlay::hint_place([b.x, b.y, b.x + b.w, b.y + b.h], (w, h), [s.x, s.y, s.x + s.w, s.y + s.h], side.upright, side.before, gap);
    SHOWN.with(|cell| *cell.borrow_mut() = Some(Hint { window, view, of, shown: new, line }));
    put(window, Place { x: x.round(), y: y.round(), w, h });
    redraw(view);
    if fresh {
        send!(window, "orderFrontRegardless"; ());
    }
}
pub unsafe fn hide(of: Id) {
    let gone = SHOWN.with(|cell| cell.borrow_mut().take_if(|h| h.of == of));
    if let Some(hint) = gone {
        drop_window(hint.window);
    }
}
unsafe extern "C" fn draw(view: Id, _: Sel, _: Rect) {
    SHOWN.with(|cell| {
        let Ok(hint) = cell.try_borrow() else { return redraw(view) };
        let Some(hint) = hint.as_ref() else { return };
        let (c, [_, room, above, corner, _]) = (context(), HINT.map(f64::from));
        let (w, h) = ((hint.line.width + room * 2.).ceil(), (hint.line.up + hint.line.down + above * 2.).ceil());
        round_box(c, Rect(0., 0., w, h), corner, WHITE, 0.16);
        round_box(c, Rect(1., 1., w - 2., h - 2.), corner - 1., [24, 24, 28], 0.95);
        ink(c, WHITE, 0.95);
        hint.line.draw(c, room, above + hint.line.up, false);
    });
}
