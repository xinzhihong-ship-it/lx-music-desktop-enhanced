//! Songs of a list of the user are put into another order with the mouse.
use super::*;
use kit::{Pane, BODY, CAPTION, LEFT, RIGHT};
use lx_contract::ListsAction;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Reorder {
    /// The list of the last picture whose order can be changed, and the part of the page it is in.
    list: String,
    area: RECT,
    /// Which song the mouse can take, where it is.
    rows: Vec<(RECT, String)>,
    held: Option<Held>,
}
struct Held {
    list: String,
    ids: Vec<String>,
    from: i32,
    y: i32,
    /// From the upper edge of the row to the mouse.
    grip: i32,
    moved: bool,
    /// How many songs of the page stand before the place they would go to.
    gap: usize,
}
impl Reorder {
    pub fn cancel(&mut self) -> bool {
        self.held.take().is_some()
    }
    pub fn moved(&mut self, y: i32, dpi: i32) -> bool {
        let Some(held) = &mut self.held else { return false };
        held.y = y;
        held.moved |= (y - held.from).abs() > s(5, dpi);
        held.moved
    }
    /// Songs of the list on screen can be taken.
    pub fn takes(&self) -> bool {
        !self.list.is_empty()
    }
    pub fn moving(&self) -> bool {
        self.held.as_ref().is_some_and(|h| h.moved)
    }
}

/// Which lists have an order of their own: those played last go by time, those of a platform by the platform.
fn own_order(snap: &KernelSnapshot) -> bool {
    let id = &snap.active_playlist_id;
    id.starts_with("native:") && id != "native:history" && snap.tracks.len() > 1
}
/// Beside which song these go when `at` of the others on the page stand before them, and whether after it.
/// Nothing when all stay where they are.
fn beside(tracks: &[&str], ids: &[String], at: usize) -> Option<(String, bool)> {
    let moving: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let rest: Vec<&str> = tracks.iter().copied().filter(|t| !moving.contains(t)).collect();
    let at = at.min(rest.len());
    let then = rest[..at].iter().copied().chain(ids.iter().map(String::as_str)).chain(rest[at..].iter().copied());
    if then.eq(tracks.iter().copied()) {
        return None;
    }
    // Songs a filter hides stay behind the one that is seen.
    match at {
        0 => rest.first().map(|t| (t.to_string(), false)),
        _ => Some((rest[at - 1].to_owned(), true)),
    }
}
/// To the place `at` among the songs on the page, counted from 0.
pub(super) fn send(snap: &KernelSnapshot, ids: Vec<String>, at: usize) -> Option<KernelCommand> {
    let tracks: Vec<&str> = snap.tracks.iter().map(|t| t.id.as_str()).collect();
    let (other, after) = beside(&tracks, &ids, at)?;
    let (before, after) = if after { (None, Some(other)) } else { (Some(other), None) };
    Some(KernelCommand::Lists { action: ListsAction::Place { track_ids: ids, position: None, before, after } })
}

/// The button went down. A song is held from here on, with the others when it is one of those chosen.
pub(super) unsafe fn press(h: HWND, st: &mut UiState, x: i32, y: i32) -> bool {
    if st.page != "library" || st.reorder.list.is_empty() || st.popover != ActivePopover::None || !pt_in(&st.reorder.area, x, y) {
        return false;
    }
    let Some(HitAction::PlayTrack(on)) = st.hits.iter().rev().find(|b| pt_in(&b.rect, x, y)).map(|b| &b.action) else { return false };
    let Some((r, id)) = st.reorder.rows.iter().find(|(r, id)| id == on && pt_in(r, x, y)) else { return false };
    let grip = y - r.top;
    let ids = if st.picked.has(id) {
        let snap = st.kernel.lock().unwrap().snapshot("");
        st.picked.sorted(&snap)
    } else {
        vec![id.clone()]
    };
    st.glide = None;
    st.reorder.held = Some(Held { list: st.reorder.list.clone(), ids, from: y, y, grip, moved: false, gap: 0 });
    SetCapture(h);
    SetTimer(h, queue::TIMER, 15, None);
    true
}
/// The button came up. False when it was only a click.
pub(super) unsafe fn release(st: &mut UiState) -> bool {
    let Some(held) = st.reorder.held.take() else { return false };
    ReleaseCapture();
    if !held.moved {
        return false;
    }
    let mut k = st.kernel.lock().unwrap();
    let snap = k.snapshot("");
    // Another device may have opened something else meanwhile.
    if snap.active_playlist_id == held.list {
        let moving: HashSet<&str> = held.ids.iter().map(String::as_str).collect();
        let at = snap.tracks.iter().take(held.gap).filter(|t| !moving.contains(t.id.as_str())).count();
        if let Some(Err(e)) = send(&snap, held.ids.clone(), at).map(|c| k.execute(c)) {
            k.set_notice(e);
        }
    }
    true
}
/// The page goes on by itself while songs are held near an edge. Nothing when none are.
pub(super) fn creep(st: &mut UiState) -> Option<bool> {
    let held = st.reorder.held.as_ref()?;
    let (near, area) = (s(44, st.dpi), st.reorder.area);
    let (up, down) = (area.top + near - held.y, held.y - area.bottom + near);
    let by = if up > 0 { -up.min(near) } else { down.clamp(0, near) } / 4;
    if !held.moved || by == 0 {
        return Some(false);
    }
    // The end is known when it is drawn.
    st.scroll_y = (st.scroll_y + by).max(0);
    Some(true)
}

/// Before the rows are drawn.
pub(super) fn begin(p: &mut Pane, snap: &KernelSnapshot, foot: i32) {
    let on = p.st.page == "library" && own_order(snap);
    let re = &mut p.st.reorder;
    re.rows.clear();
    re.list = if on { snap.active_playlist_id.clone() } else { String::new() };
    re.area = RECT { bottom: p.area.bottom - foot, ..p.area };
    if re.held.as_ref().is_some_and(|h| h.list != re.list) {
        re.held = None;
    }
}
/// One row was drawn.
pub(super) fn row(p: &mut Pane, r: RECT, id: &str) {
    if !p.st.reorder.list.is_empty() {
        p.st.reorder.rows.push((r, id.to_owned()));
    }
}
/// After the rows, the first of which is at `top`: where the songs would go, and what is held.
pub(super) unsafe fn finish(p: &mut Pane, snap: &KernelSnapshot, top: i32, row: i32) {
    let area = p.st.reorder.area;
    let Some(held) = p.st.reorder.held.as_mut().filter(|h| h.moved) else { return };
    let y = held.y.clamp(area.top, area.bottom);
    held.gap = (y - top + row / 2).div_euclid(row).clamp(0, snap.tracks.len() as i32) as usize;
    let (gap, count) = (held.gap, held.ids.len());
    let over = (held.y - held.grip).clamp(area.top - row / 4, (area.bottom - row * 3 / 4).max(area.top));
    let first = held.ids.first().and_then(|id| snap.tracks.iter().find(|t| t.id == *id)).cloned();
    let th = p.th;
    let line = (top + gap as i32 * row - p.px(1)).clamp(area.top, area.bottom - p.px(3));
    p.fill(rc(area.left + p.px(4), line, p.width() - p.px(8), p.px(3)), 1, Some(argb(&th.accent, 255)), None);
    let Some(t) = first else { return };
    let (tall, hair) = (row - p.px(8), p.hairline());
    let r = rc(area.left + p.px(12), over + p.px(4), (p.width() - p.px(24)).min(p.px(420)), tall);
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, p.px(8) as f32, th.dark);
    }
    p.fill(r, 12, Some(argb(&th.bg_surface, 255)), Some(hair));
    let side = tall - p.px(12);
    p.art(rc(r.left + p.px(6), r.top + p.px(6), side, side), &t.cover, 0, 6);
    let (x, half) = (r.left + side + p.px(16), tall / 2);
    let end = r.right - p.px(76);
    p.plain(BODY, rc(x, r.top + p.px(2), end - x, half), &t.title, &th.text_primary, LEFT);
    p.plain(CAPTION, rc(x, r.top + half, end - x, half - p.px(2)), &t.artist, &th.text_muted, LEFT);
    if count > 1 {
        p.text(CAPTION, rc(end, r.top, p.px(66), tall), &format!("{count} 首"), &th.accent, RIGHT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn songs_go_beside_the_ones_that_are_seen() {
        let at = |ids: &[&str], at| beside(&["a", "b", "c", "d"], &ids.iter().map(|i| i.to_string()).collect::<Vec<_>>(), at);
        let some = |id: &str, after| Some((id.to_string(), after));
        assert_eq!(at(&["a"], 0), None);
        assert_eq!(at(&["a"], 2), some("c", true));
        assert_eq!(at(&["d"], 0), some("a", false));
        assert_eq!(at(&["d"], 9), None);
        // Chosen apart from each other they come together.
        assert_eq!(at(&["a", "c"], 0), some("b", false));
        assert_eq!(at(&["a", "c"], 2), some("d", true));
        assert_eq!(at(&["b", "c"], 1), None);
        assert_eq!(at(&["a", "b", "c", "d"], 0), None);
    }
}
