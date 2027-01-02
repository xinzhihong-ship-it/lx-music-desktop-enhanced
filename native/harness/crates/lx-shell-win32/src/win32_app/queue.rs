//! What plays and what follows, beside the page.
use super::*;
use kit::{Pane, BODY, CAPTION, CENTER, HEADING, LEFT, RIGHT};
use lx_contract::{PlayQueueDto, QueueAction, Track};
use std::time::Instant;

const ROW: i32 = 46;
const HEAD: i32 = 56;
/// The field that finds, below the head.
const FIND: i32 = 40;
const SECTION: i32 = 32;
const WIDE: i32 = 344;

#[derive(Default)]
pub(super) struct Queue {
    pub open: bool,
    area: RECT,
    pub(super) scroll: i32,
    /// How many songs stood before the list in the last picture.
    later: usize,
    extra: bool,
    /// The song that was brought into view.
    seen: String,
    /// The songs of the last picture, where they were.
    rows: Vec<(RECT, Spot)>,
    held: Option<Held>,
    /// The words that are looked for. Only what has them is shown.
    pub find: String,
    /// What was found last, for which list and when.
    found: Option<(String, Instant, PlayQueueDto)>,
}
/// One song: in the list, or among those that go first.
#[derive(Clone)]
struct Spot {
    later: bool,
    place: usize,
    track: Track,
}
/// The song that is being moved.
struct Held {
    spot: Spot,
    from: i32,
    y: i32,
    /// From the upper edge of the row to the mouse.
    grip: i32,
    moved: bool,
    to: usize,
}
pub(super) const TIMER: usize = 9;
impl Queue {
    pub fn toggle(&mut self, open: bool) {
        *self = Queue { open, ..Default::default() };
    }
    pub fn look_for(&mut self, words: String) {
        if self.find != words {
            (self.find, self.found, self.scroll) = (words, None, 0);
            // Afterwards the song that plays comes into view again.
            self.seen.clear();
        }
    }
    pub fn cancel(&mut self) -> bool {
        self.held.take().is_some()
    }
    pub fn moved(&mut self, y: i32, dpi: i32) -> bool {
        let Some(held) = &mut self.held else { return false };
        held.y = y;
        held.moved |= (y - held.from).abs() > s(5, dpi);
        held.moved
    }
    /// The list goes on by itself while a song is held near an edge. Nothing when none is held.
    pub fn creep(&mut self, dpi: i32) -> Option<bool> {
        let held = self.held.as_ref()?;
        let near = s(44, dpi);
        let (up, down) = (self.area.top + near - held.y, held.y - self.area.bottom + near);
        let by = if up > 0 { -up.min(near) } else { down.clamp(0, near) } / 4;
        let old = self.scroll;
        // The end is known when it is drawn.
        self.scroll = (old + by).max(0);
        Some(held.moved && self.scroll != old)
    }
    /// The wheel was turned at this point. True when it was above the list.
    pub fn wheel(&mut self, x: i32, y: i32, by: i32) -> bool {
        let over = self.open && pt_in(&self.area, x, y);
        if over {
            self.scroll = (self.scroll - by).max(0);
        }
        over
    }
}
fn run(action: QueueAction) -> HitAction {
    HitAction::Run(KernelCommand::Queue { action })
}

/// The button went down. A song is held from here on, it moves with the mouse.
pub(super) unsafe fn press(h: HWND, st: &mut UiState, x: i32, y: i32) -> bool {
    use QueueAction::{Play, PlayLater};
    // What was found is not all there is, so it has no order to change.
    if !st.queue.open || st.popover != ActivePopover::None || !st.queue.find.is_empty() {
        return false;
    }
    let on_song = matches!(st.hits.iter().rev().find(|b| pt_in(&b.rect, x, y)).map(|b| &b.action), Some(HitAction::Run(KernelCommand::Queue { action: Play { .. } | PlayLater { .. } })));
    let Some((r, spot)) = st.queue.rows.iter().find(|(r, _)| pt_in(r, x, y)).filter(|_| on_song) else { return false };
    st.queue.held = Some(Held { spot: spot.clone(), from: y, y, grip: y - r.top, moved: false, to: spot.place });
    SetCapture(h);
    SetTimer(h, TIMER, 15, None);
    true
}
/// The button came up. False when it was only a click.
pub(super) unsafe fn release(st: &mut UiState) -> bool {
    let Some(held) = st.queue.held.take() else { return false };
    ReleaseCapture();
    if held.moved && held.to != held.spot.place {
        let mut k = st.kernel.lock().unwrap();
        if let Err(e) = k.execute(KernelCommand::Queue { action: held.spot.send(held.to) }) {
            k.set_notice(e);
        }
    }
    held.moved
}
impl Spot {
    fn send(&self, to: usize) -> QueueAction {
        let track_id = self.track.id.clone();
        if self.later { QueueAction::MoveLater { track_id, to } } else { QueueAction::Move { place: self.place, track_id, to } }
    }
}
/// The right mouse button. True when it was over the panel.
pub(super) unsafe fn menu(h: HWND, x: i32, y: i32) -> bool {
    use tray::Item::{Do, Head, Line};
    let found = STATE.with(|c| {
        let cell = c.try_borrow().ok()?;
        let st = cell.as_ref().filter(|st| st.queue.open && pt_in(&st.queue.area, x, y))?;
        let q = st.kernel.lock().unwrap().queue(None, 1);
        Some((st.queue.rows.iter().find(|(r, _)| pt_in(r, x, y)).map(|r| r.1.clone()), q, !st.queue.find.is_empty()))
    });
    let Some((spot, q, finds)) = found else { return false };
    let Some(spot) = spot else { return true };
    let (t, place) = (&spot.track, spot.place);
    let id = || t.id.clone();
    let mut items = vec![Head(t.title.clone(), t.artist.clone(), t.cover.clone(), place)];
    items.push(Do("播放".into(), run(if spot.later { QueueAction::PlayLater { track_id: id() } } else { QueueAction::Play { place, track_id: id() } })));
    if let Some(now) = q.now.filter(|now| !spot.later && place != *now && place != now + 1) {
        items.push(Do("移到下一首".into(), run(spot.send(if place < now { now } else { now + 1 }))));
    }
    let last = if spot.later { q.later.len() } else { q.total }.saturating_sub(1);
    // The place among those found that go first is not their place among all.
    let fixed = finds && spot.later;
    if place > 0 && !fixed {
        items.push(Do("移到最前".into(), run(spot.send(0))));
    }
    if place < last && !fixed {
        items.push(Do("移到最后".into(), run(spot.send(last))));
    }
    if let Some(lists) = picked::state().and_then(|snap| picked::targets_but(&snap, &[id()], false, "")) {
        items.push(tray::Item::Sub("添加到歌单".into(), lists));
    }
    items.extend([Line, Do("从播放列表移除".into(), run(if spot.later { QueueAction::RemoveLater { track_id: id() } } else { QueueAction::Remove { place, track_id: id() } }))]);
    tray::choose(h, items);
    true
}

/// Where a song is shown while another one is held over the list.
fn aside(place: usize, held: Option<(usize, usize)>) -> usize {
    match held {
        Some((from, to)) if from < place && place <= to => place - 1,
        Some((from, to)) if to <= place && place < from => place + 1,
        _ => place,
    }
}

unsafe fn line(p: &mut Pane, r: RECT, t: &Track, no: &str, now: bool, play: Option<HitAction>, away: Option<HitAction>) {
    if !p.visible(&r) {
        return;
    }
    let th = p.th;
    let moving = p.st.queue.held.as_ref().is_some_and(|h| h.moved);
    let hover = !moving && p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y) && pt_in(&p.area, x, y));
    if now || hover {
        let fill = p.tint(false);
        p.fill(r, 12, Some(fill), None);
    }
    let color = if now { &th.accent } else { &th.text_muted };
    if hover && away.is_some() && !p.g.is_null() {
        grip(p, r, color);
    } else {
        let sign = match no {
            "▶" => Some(AppleIcon::Start),
            "❚❚" => Some(AppleIcon::Pause),
            _ => None,
        };
        match sign {
            Some(icon) if !p.g.is_null() => draw_apple_icon(p.g, (r.left + p.px(19)) as f32, (r.top + r.bottom) as f32 / 2., p.px(12) as f32, icon, argb(color, 255)),
            _ => p.text(CAPTION, rc(r.left, r.top, p.px(38), r.bottom - r.top), no, color, CENTER),
        }
    }
    let (x, w) = (r.left + p.px(42), r.right - r.left - p.px(42 + 58));
    p.plain(BODY, rc(x, r.top + p.px(5), w, p.px(20)), &t.title, if now { &th.accent } else { &th.text_primary }, LEFT);
    p.plain(CAPTION, rc(x, r.top + p.px(25), w, p.px(16)), &t.artist, &th.text_muted, LEFT);
    if let Some(play) = play {
        p.hit(r, play);
    }
    let length = if t.duration_sec > 0 { format!("{:02}:{:02}", t.duration_sec / 60, t.duration_sec % 60) } else { String::new() };
    let end = rc(r.right - p.px(54), r.top, p.px(46), r.bottom - r.top);
    match away {
        Some(away) if hover => p.icon(rc(end.right - p.px(26), r.top + p.px(10), p.px(26), p.px(26)), AppleIcon::Remove, false, away),
        _ => p.text(CAPTION, end, &length, &th.text_muted, RIGHT),
    }
}

/// Shows that a song can be taken by the mouse.
pub(super) unsafe fn grip(p: &mut Pane, r: RECT, color: &str) {
    let side = p.px(15);
    popup::draw_svg(p.g, "<path d=\"M4 8h16M4 12h16M4 16h16\"/>", (r.left + (p.px(38) - side) / 2) as f32, ((r.top + r.bottom - side) / 2) as f32, side as f32, argb(color, 255));
}

/// The songs that were found, instead of the whole list.
unsafe fn finds(mut p: Pane, snap: &KernelSnapshot, body: RECT, words: &str) {
    let th = p.th;
    let pb = &snap.playback;
    let q = p.st.kernel.lock().unwrap().queue(Some(0), 1);
    let key = format!("{words}\n{}\n{:?}\n{}\n{:?}\n{}", q.title, pb.list, q.total, q.now, q.later.len());
    let fresh = p.st.queue.found.as_ref().is_some_and(|(k, at, _)| *k == key && at.elapsed().as_millis() < 1000);
    if !fresh {
        let found = p.st.kernel.lock().unwrap().find_in_queue(words, 500);
        p.st.queue.found = Some((key, Instant::now(), found));
    }
    let Some((_, _, q)) = p.st.queue.found.clone() else { return };
    let (row, section) = (p.px(ROW), p.px(SECTION));
    let part = |n: usize| if n > 0 { section + n as i32 * row } else { 0 };
    let more = q.found.unwrap_or(0) > q.songs.len();
    let whole = part(q.later.len()) + part(q.songs.len()) + p.px(if more { 54 } else { 10 });
    p.area = body;
    p.st.queue.rows.clear();
    let page = std::mem::replace(&mut p.st.scroll_y, p.st.queue.scroll);
    p.st.scrolls = slide::Scrolled::Queue;
    let mut y = p.scroll(whole);
    p.st.scrolls = slide::Scrolled::Page;
    p.st.queue.scroll = std::mem::replace(&mut p.st.scroll_y, page);
    let wide = body.right - body.left;
    let mark = if pb.playing { "▶" } else { "❚❚" };
    let places = |i: usize| q.places.get(i).copied().unwrap_or(i);
    for (later, songs) in [(true, &q.later), (false, &q.songs)] {
        if songs.is_empty() {
            continue;
        }
        let r = rc(body.left + p.px(8), y + p.px(6), wide - p.px(16), p.px(22));
        if later { p.text(CAPTION, r, "下一首播放", &th.text_muted, LEFT) } else { p.plain(CAPTION, r, &q.title, &th.text_muted, LEFT) }
        y += section;
        for (i, t) in songs.iter().enumerate() {
            let r = rc(body.left, y, wide, row);
            y += row;
            if !p.visible(&r) {
                continue;
            }
            let (place, id) = (if later { i } else { places(i) }, t.id.clone());
            let now = !later && q.now == Some(place);
            let (play, away) = match later {
                true => (QueueAction::PlayLater { track_id: id.clone() }, QueueAction::RemoveLater { track_id: id }),
                false => (QueueAction::Play { place, track_id: id.clone() }, QueueAction::Remove { place, track_id: id }),
            };
            p.st.queue.rows.push((r, Spot { later, place, track: t.clone() }));
            line(&mut p, r, t, &if now { mark.to_string() } else { (place + 1).to_string() }, now, Some(run(play)), Some(run(away)));
        }
    }
    let r = rc(body.left + p.px(8), y + p.px(8), wide - p.px(16), p.px(36));
    if q.later.is_empty() && q.songs.is_empty() {
        p.text(CAPTION, r, "播放列表里没有找到", &th.text_muted, DT_LEFT | DT_WORDBREAK);
    } else if more {
        p.text(CAPTION, r, &format!("只显示前 {} 首，多写几个字可以找得更准", q.songs.len()), &th.text_muted, DT_LEFT | DT_WORDBREAK);
    }
    p.end_scroll();
}

/// `r` is the part of the window below or above the player bar.
pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot, stage: RECT) {
    let th = p.th;
    let w = p.px(WIDE).min(stage.right - stage.left);
    // A sheet of its own above the page.
    let gap = p.px(8);
    let r = RECT { left: stage.right - w - gap, top: stage.top + gap, right: stage.right - gap, bottom: stage.bottom - gap };
    p.st.screen.holes.push(r);
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, p.px(16) as f32, th.dark);
    }
    let hair = p.hairline();
    p.fill(r, 16, Some(argb(&th.bg_surface, 255)), Some(hair));
    p.hit(r, HitAction::Nothing);

    let pb = &snap.playback;
    let row = p.px(ROW);
    let all = p.st.kernel.lock().unwrap().queue(Some(0), 1);
    let finder = all.total + all.later.len() > 1 || !p.st.queue.find.is_empty();
    let body = RECT { top: r.top + p.px(HEAD + if finder { FIND } else { 0 }), left: r.left + p.px(8), right: r.right - p.px(8), bottom: r.bottom - p.px(8) };
    p.st.queue.area = body;
    let room = body.bottom - body.top;
    let playing = pb.current_track.as_ref().map(|t| t.id.clone()).unwrap_or_default();
    let ask = |p: &Pane, first: Option<usize>, count: usize| p.st.kernel.lock().unwrap().queue(first, count);
    // Another song comes into view, otherwise the list stays where it was.
    let fresh = p.st.queue.seen != playing && p.st.queue.held.is_none() && p.st.queue.find.is_empty();
    let before = |p: &Pane, later: usize, extra: bool| {
        let part = |on: bool, n: usize| if on { p.px(SECTION) + n as i32 * row } else { 0 };
        part(extra, 1) + part(later > 0, later) + p.px(SECTION)
    };
    if fresh {
        let q = ask(&p, None, 1);
        let extra = q.now.is_none() && pb.current_track.is_some();
        p.st.queue.scroll = q.now.map_or(0, |at| before(&p, q.later.len(), extra) + at as i32 * row - room / 3).max(0);
        p.st.queue.later = q.later.len();
        p.st.queue.extra = extra;
        p.st.queue.seen = playing;
    }
    let first = ((p.st.queue.scroll - before(&p, p.st.queue.later, p.st.queue.extra)) / row).max(0) as usize;
    // One more at both ends: the songs beside the held one move up or down.
    let q = ask(&p, Some(first.saturating_sub(1)), (room / row + 4) as usize);
    let extra = q.now.is_none() && pb.current_track.is_some();
    p.st.queue.later = q.later.len();
    p.st.queue.extra = extra;
    let whole = before(&p, q.later.len(), extra) + q.total as i32 * row + p.px(10);
    p.st.queue.scroll = p.st.queue.scroll.clamp(0, (whole - room).max(0));

    p.text(HEADING, rc(r.left + p.px(16), r.top + p.px(8), w - p.px(70), p.px(24)), "播放列表", &th.text_primary, LEFT);
    let mode = snap.playback_modes.get(pb.active_mode_idx).map_or("", String::as_str);
    let note = format!("{} · {}", language::say(&format!("{} 首", q.total)), language::say(mode));
    p.plain(CAPTION, rc(r.left + p.px(16), r.top + p.px(31), w - p.px(70), p.px(18)), &note, &th.text_muted, LEFT);
    p.icon(rc(r.right - p.px(42), r.top + p.px(12), p.px(30), p.px(30)), AppleIcon::Remove, false, HitAction::QueuePanel(false));

    if finder {
        let words = p.st.queue.find.clone();
        let at = rc(r.left + p.px(14), r.top + p.px(HEAD), w - p.px(28), p.px(32));
        find::field(&mut p, at, find::Where::Queue, &words);
        if !words.is_empty() {
            return finds(p, snap, body, &words);
        }
    }

    p.area = body;
    let page = std::mem::replace(&mut p.st.scroll_y, p.st.queue.scroll);
    p.st.scrolls = slide::Scrolled::Queue;
    let mut y = p.scroll(whole);
    p.st.scrolls = slide::Scrolled::Page;
    p.st.scroll_y = page;
    let wide = body.right - body.left;
    let mark = if pb.playing { "▶" } else { "❚❚" };
    let head = |p: &mut Pane, y: &mut i32, name: &str, plain: bool| {
        let r = rc(body.left + p.px(8), *y + p.px(6), wide - p.px(70), p.px(22));
        if plain { p.plain(CAPTION, r, name, &th.text_muted, LEFT) } else { p.text(CAPTION, r, name, &th.text_muted, LEFT) }
        *y += p.px(SECTION);
    };
    if let Some(t) = pb.current_track.as_ref().filter(|_| extra) {
        head(&mut p, &mut y, "正在播放", false);
        line(&mut p, rc(body.left, y, wide, row), t, mark, true, None, None);
        y += row;
    }
    // Where the held song would go, from where it is over the list.
    let area = p.area;
    let hold = |p: &mut Pane, later: bool, top: i32, count: usize| {
        let held = p.st.queue.held.as_mut().filter(|h| h.moved && h.spot.later == later && count > 0)?;
        let y = (held.y - held.grip).clamp(top.max(area.top) - row / 4, (top + (count as i32 - 1) * row).min(area.bottom - row) + row / 4);
        held.to = ((y - top + row / 2).div_euclid(row)).clamp(0, count as i32 - 1) as usize;
        Some(((held.spot.place, held.to), y))
    };
    let mut lifted = None;
    p.st.queue.rows.clear();
    if !q.later.is_empty() {
        let r = rc(body.right - p.px(52), y + p.px(4), p.px(48), p.px(24));
        head(&mut p, &mut y, "下一首播放", false);
        p.button(r, "清空", kit::Tone::Quiet, lists::clearing(snap, "native:queue"));
        let held = hold(&mut p, true, y, q.later.len());
        lifted = lifted.or(held.map(|h| h.1));
        let top = y;
        for (i, t) in q.later.iter().enumerate() {
            let id = || t.id.clone();
            let r = rc(body.left, top + aside(i, held.map(|h| h.0)) as i32 * row, wide, row);
            if held.is_some_and(|h| h.0.0 == i) {
                y += row;
                continue;
            }
            p.st.queue.rows.push((r, Spot { later: true, place: i, track: t.clone() }));
            line(&mut p, r, t, &(i + 1).to_string(), false, Some(run(QueueAction::PlayLater { track_id: id() })), Some(run(QueueAction::RemoveLater { track_id: id() })));
            y += row;
        }
    }
    if q.total > 0 {
        head(&mut p, &mut y, &q.title, true);
        let held = hold(&mut p, false, y, q.total);
        lifted = lifted.or(held.map(|h| h.1));
        for (i, t) in q.songs.iter().enumerate() {
            let place = q.first + i;
            if held.is_some_and(|h| h.0.0 == place) {
                continue;
            }
            let r = rc(body.left, y + aside(place, held.map(|h| h.0)) as i32 * row, wide, row);
            p.st.queue.rows.push((r, Spot { later: false, place, track: t.clone() }));
            let now = q.now == Some(place);
            let no = if now { mark.to_string() } else { (place + 1).to_string() };
            let id = || t.id.clone();
            line(&mut p, r, t, &no, now, Some(run(QueueAction::Play { place, track_id: id() })), Some(run(QueueAction::Remove { place, track_id: id() })));
        }
    } else if q.later.is_empty() && !extra {
        p.text(CAPTION, rc(body.left + p.px(8), y + p.px(10), wide - p.px(16), p.px(44)), "播放一首歌或一个歌单后，这里显示接下来的歌曲", &th.text_muted, DT_LEFT | DT_WORDBREAK);
    }
    if let (Some(top), Some(held)) = (lifted, p.st.queue.held.as_ref()) {
        let (t, now) = (held.spot.track.clone(), !held.spot.later && q.now == Some(held.spot.place));
        let r = rc(body.left, top, wide, row);
        if !p.g.is_null() {
            gp_soft_shadow(p.g, r, p.px(8) as f32, th.dark);
        }
        p.fill(r, 12, Some(argb(&th.bg_surface, 255)), Some(hair));
        line(&mut p, r, &t, "", now, None, None);
        if !p.g.is_null() {
            grip(&mut p, r, if now { &th.accent } else { &th.text_muted });
        }
    }
    p.end_scroll();
}

#[cfg(test)]
mod tests {
    #[test]
    fn songs_make_room() {
        let all = |held| (0..5).map(|i| super::aside(i, held)).collect::<Vec<_>>();
        assert_eq!(all(None), [0, 1, 2, 3, 4]);
        // The held one itself is drawn at the mouse.
        assert_eq!(all(Some((1, 3)))[2..], [1, 2, 4]);
        assert_eq!(all(Some((3, 0)))[..3], [1, 2, 3]);
    }
}
