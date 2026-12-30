//! The heading of the lists in the sidebar can be pulled up and down. The pages above it get less room, and are
//! turned with the wheel then, or there is more space in between. A double click puts it back.
use super::*;
use lx_contract::LayoutAction;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use std::time::{Duration, Instant};

/// What the lists keep: the heading and one of them.
const LISTS: i32 = 66;
const ROW: i32 = 32;
struct Held {
    from: i32,
    /// How far it was away from its usual place.
    base: i32,
    moved: bool,
    now: i32,
}
#[derive(Default)]
pub(super) struct Split {
    held: Option<Held>,
    clicked: Option<Instant>,
    pub head: RECT,
    /// The pages above it, and how many of them are turned away.
    pages: RECT,
    turned: usize,
    /// How far it is away in the last picture.
    away: i32,
    /// What `room` was asked with then: all pages, all there is, a row and the lists.
    fits: (i32, i32, i32, i32),
}
/// How much room the pages get. `away` is what the user wants, all in the pixels of the window.
fn room(pages: i32, away: i32, all: i32, row: i32, lists: i32) -> i32 {
    (pages + away).min(all - lists).max(row)
}
impl Split {
    /// Before the pages are drawn at `area`, which reaches down to what is at the bottom: how much room they get, and
    /// which one is the first. `count` is how many there are.
    pub fn place(&mut self, area: RECT, count: usize, kept: i32, dpi: i32) -> (i32, usize) {
        let (row, all) = (s(ROW, dpi), count as i32 * s(ROW, dpi));
        let wanted = self.held.as_ref().filter(|h| h.moved).map_or(s(kept.abs(), dpi) * kept.signum(), |h| h.now);
        // At the usual place the pages go first, and the lists take what is left.
        self.fits = (all, area.bottom - area.top, row, s(LISTS, dpi));
        self.away = self.reach(wanted);
        let height = all + self.away;
        self.pages = RECT { bottom: area.top + height, ..area };
        self.turned = self.turned.min(count.saturating_sub((height / row).max(1) as usize));
        (height, self.turned)
    }
    /// How far away it can be, if the user wants it so far.
    fn reach(&self, wanted: i32) -> i32 {
        let (all, whole, row, lists) = self.fits;
        if wanted == 0 { 0 } else { room(all, wanted, whole, row, lists) - all }
    }
    pub fn cancel(&mut self) -> bool {
        self.held.take().is_some()
    }
    pub fn holds(&self) -> bool {
        self.held.is_some()
    }
    pub fn moved(&mut self, y: i32, dpi: i32) -> bool {
        let Some(h) = &mut self.held else { return false };
        h.moved |= (y - h.from).abs() > s(3, dpi);
        h.now = h.base + y - h.from;
        // It stays at its usual place when it comes close.
        if h.now.abs() < s(6, dpi) {
            h.now = 0;
        }
        if h.moved {
            self.clicked = None;
        }
        h.moved
    }
    /// The wheel over the pages that have too little room.
    pub fn wheel(&mut self, x: i32, y: i32, up: bool) -> bool {
        let over = self.away < 0 && pt_in(&self.pages, x, y);
        if over {
            self.turned = if up { self.turned.saturating_sub(1) } else { self.turned + 1 };
        }
        over
    }
}
pub(super) unsafe fn press(h: HWND, st: &mut UiState, x: i32, y: i32) -> bool {
    if st.popover != ActivePopover::None || !pt_in(&st.split.head, x, y) {
        return false;
    }
    // The second click of two puts it back. This window gets no message of its own for that.
    let double = st.split.clicked.take().is_some_and(|t| t.elapsed() < Duration::from_millis(GetDoubleClickTime() as u64));
    let away = if double { 0 } else { st.split.away };
    if double {
        keep(st, 0);
    } else {
        st.split.clicked = Some(Instant::now());
    }
    st.split.held = Some(Held { from: y, base: away, moved: false, now: away });
    SetCapture(h);
    true
}
/// The button came up: it stays where it is in the picture.
pub(super) unsafe fn release(st: &mut UiState) -> bool {
    let Some(held) = st.split.held.take() else { return false };
    ReleaseCapture();
    if held.moved {
        // The last move may not be in a picture yet.
        st.split.away = st.split.reach(held.now);
        keep(st, (st.split.away as f32 * 96. / st.dpi.max(1) as f32).round() as i32);
    }
    true
}
fn keep(st: &UiState, away: i32) {
    let mut k = st.kernel.lock().unwrap();
    if let Err(e) = k.execute(KernelCommand::Layout { action: LayoutAction::Set { layout: serde_json::json!({ "lists_shift": away }) } }) {
        k.set_notice(e);
    }
}

#[test]
fn pages_keep_a_row_and_the_lists_theirs() {
    let area = rc(0, 100, 200, 500);
    let mut split = Split::default();
    assert_eq!(split.place(area, 9, 0, 96), (288, 0));
    assert_eq!(split.place(area, 9, 40, 96), (328, 0));
    assert_eq!((split.place(area, 9, 900, 96), split.away), ((434, 0), 146));
    split.turned = 5;
    assert_eq!(split.place(area, 9, -100, 96), (188, 4));
    assert_eq!((split.place(area, 9, -900, 96), split.away), ((32, 4), -256));
    // Both grow with the scale of the screen.
    assert_eq!(split.place(area, 3, 40, 192), (272, 0));
    split.held = Some(Held { from: 300, base: 0, moved: false, now: 0 });
    assert!(!split.moved(302, 96) && split.moved(350, 96));
    assert_eq!(split.place(area, 9, 0, 96).0, 338);
    // Let go before it was drawn: where it was moved to counts, as far as there is room.
    assert!(split.moved(390, 96));
    assert_eq!((split.away, split.reach(90), split.reach(900), split.reach(0)), (50, 90, 146, 0));
    assert!(split.moved(304, 96));
    assert_eq!(split.place(area, 9, 0, 96).0, 288);
}
