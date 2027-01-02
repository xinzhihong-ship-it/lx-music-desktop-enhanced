//! Rows of songs, the same on every page.
use super::*;
use kit::{Pane, CAPTION, CENTER, LEFT, RIGHT, SMALL};
use lx_contract::Track;

const BOLD: usize = 2;
/// Width of one action behind a row.
const ACTION: i32 = 30;

/// The small print: platform and what else is worth knowing.
fn note(t: &Track) -> String {
    let artist = if t.artist.is_empty() { "未知歌手" } else { &t.artist };
    if t.playable_hint.is_empty() { artist.to_owned() } else { format!("{artist} · {}", t.playable_hint) }
}

pub(super) unsafe fn render(p: Pane, snap: &KernelSnapshot) {
    around(p, snap, 0, 0, |_, _, _| {});
}
/// The rows between something `head` and something `foot` high, which scroll with them and are drawn from the
/// given y on; the last value is true for what lies below.
pub(super) unsafe fn around(mut p: Pane, snap: &KernelSnapshot, head: i32, foot: i32, mut draw: impl FnMut(&mut Pane, i32, bool)) {
    let th = p.th;
    if snap.tracks.is_empty() {
        let label = if snap.catalog_loading {
            "正在加载…"
        } else if snap.active_playlist_id.is_empty() {
            snap.status_message.as_ref().unwrap_or(&snap.active_playlist_title)
        } else if !snap.playlist_filter.is_empty() {
            "没有符合筛选的歌曲"
        } else if snap.active_playlist_id == "local:all" {
            "还没有本地歌曲。点「添加…」选择歌曲，也可以把文件夹拖进窗口"
        } else if snap.active_playlist_id == "native:favorites" {
            "还没有喜欢的歌曲，点歌曲旁的爱心就会出现在这里"
        } else {
            "这里还没有歌曲"
        };
        let top = p.scroll(head + p.px(44) + foot);
        draw(&mut p, top, false);
        let end = top + head + p.px(44);
        draw(&mut p, end, true);
        let r = rc(p.area.left, top + head + p.px(8), p.width(), p.px(28));
        p.text(SMALL, r, label, &th.text_secondary, LEFT);
        p.end_scroll();
        if way::floats(&p, snap) {
            way::float(&mut p);
        }
        return;
    }
    let row_h = p.px((snap.layout.row_height as i32).clamp(40, 64));
    // Results of a search go on below the last row.
    let found = snap.active_playlist_id.starts_with("search:");
    let v = &snap.search;
    let tail = found && (v.more || v.loading_more || !v.error.is_empty());
    let count = snap.tracks.len() as i32;
    p.st.picked.follow(snap);
    let picking = p.st.picked.active();
    let floats = !picking && way::floats(&p, snap);
    // The last song can be scrolled clear of the button.
    let end = if tail { p.px(44) } else { p.px(8) } + if picking { p.px(picked::BAR) } else if floats { p.px(way::FLOAT + 10) } else { 0 };
    if std::mem::take(&mut p.st.locate) {
        if let Some(at) = snap.playback.current_track.as_ref().and_then(|now| snap.tracks.iter().position(|t| t.id == now.id)) {
            (p.st.scroll_y, p.st.glide) = (head + at as i32 * row_h - (p.area.bottom - p.area.top - row_h) / 2, None);
        }
    }
    let start = p.scroll(head + count * row_h + end + foot);
    draw(&mut p, start, false);
    let top = start + head;
    let hidden = ((p.area.top - top) / row_h).max(0);
    let bar = if picking { p.px(picked::BAR) } else { 0 };
    reorder::begin(&mut p, snap, bar);
    let removable = accounts::editable(snap).is_some() || picked::own_list(snap);
    for (i, t) in snap.tracks.iter().enumerate().skip(hidden as usize) {
        let r = rc(p.area.left, top + i as i32 * row_h, p.width(), row_h);
        if r.top >= p.area.bottom {
            break;
        }
        row(&mut p, snap, t, i, r, removable);
        reorder::row(&mut p, r, &t.id);
    }
    reorder::finish(&mut p, snap, top, row_h);
    if tail {
        let r = rc(p.area.left, top + count * row_h, p.width(), p.px(40));
        let more = more(&mut p, snap, &r);
        p.text(CAPTION, r, more, &th.text_muted, CENTER);
    }
    if foot > 0 {
        let end = top + count * row_h + p.px(if tail { 44 } else { 8 });
        draw(&mut p, end, true);
    }
    p.end_scroll();
    if picking {
        picked::bar(&mut p, snap);
    } else if floats {
        way::float(&mut p);
    }
}

/// The line below search results. Asks for the next page before it comes into view.
pub(super) unsafe fn more(p: &mut Pane, snap: &KernelSnapshot, r: &RECT) -> &'static str {
    let v = &snap.search;
    let next = KernelCommand::Search { action: lx_contract::SearchAction::More };
    if v.loading_more {
        return "正在加载更多…";
    }
    if !v.error.is_empty() {
        p.hit(*r, HitAction::Run(next));
        return "加载失败，点这里重试";
    }
    // Playlists in an order of their own would jump about while they are read.
    if p.st.search_lists && !v.order.is_empty() {
        p.hit(*r, HitAction::Run(next));
        return "加载更多并重新排列";
    }
    if r.top < p.area.bottom + p.px(400) && !p.st.is_screenshot {
        let _ = p.st.kernel.lock().unwrap().execute(next);
    }
    "正在加载更多…"
}

unsafe fn row(p: &mut Pane, snap: &KernelSnapshot, t: &Track, i: usize, r: RECT, removable: bool) {
    let th = p.th;
    let height = r.bottom - r.top;
    let current = snap.playback.current_track.as_ref().is_some_and(|c| c.id == t.id);
    // Half visible rows count only where they can be seen.
    let hover = !p.st.reorder.moving() && p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y) && pt_in(&p.area, x, y));
    let chosen = p.st.picked.has(&t.id);
    if chosen {
        p.fill(r, 12, Some(argb(&th.accent_soft, 255)), None);
    } else if current || hover {
        let fill = p.tint(false);
        p.fill(r, 12, Some(fill), None);
    }
    p.hit(r, HitAction::PlayTrack(t.id.clone()));

    let side = (height - p.px(12)).clamp(p.px(28), p.px(44));
    let thumb = rc(r.left + p.px(8), r.top + (height - side) / 2, side, side);
    if !(current && t.cover.is_empty() && !p.g.is_null() && album_image(p.g, snap, thumb, p.px(8) as f32)) {
        p.art(thumb, &t.cover, i, 8);
    }
    if current && snap.playback.playing && !p.g.is_null() {
        // Three bars over the cover mark the song that plays.
        p.fill(thumb, 8, Some(argb_rgb(0, 0, 0, 120)), None);
        let (w, gap) = (p.px(3), p.px(3));
        let base = thumb.bottom - side * 3 / 10;
        let mut x = thumb.left + (side - w * 3 - gap * 2) / 2;
        for part in [6, 10, 4] {
            let tall = side * part / 24;
            p.fill(rc(x, base - tall, w, tall), 1, Some(argb_rgb(255, 255, 255, 255)), None);
            x += w + gap;
        }
    }

    let button = p.px(ACTION);
    let clock = rc(r.right - p.px(56), r.top, p.px(46), height);
    let says = |part: &str| snap.layout.row_parts.iter().any(|p| p == part);
    let time = if !says("time") { String::new() } else if t.duration_sec > 0 { format!("{}:{:02}", t.duration_sec / 60, t.duration_sec % 60) } else { "–".into() };
    if hover && p.st.reorder.takes() && !p.g.is_null() {
        // It can be taken anywhere, this says so.
        queue::grip(p, rc(clock.right - p.px(32), r.top, p.px(38), height), &th.text_muted);
    } else {
        p.text(CAPTION, clock, &time, &th.text_muted, RIGHT);
    }

    // What can be done with the song appears where its quality stood.
    let actions = 3 + i32::from(removable);
    let tools = clock.left - button * actions;
    let place = |p: &Pane, n: i32| rc(tools + n * button, r.top + (height - p.px(28)) / 2, button, p.px(28));
    if hover && !p.st.picked.active() {
        let at = place(p, 0);
        p.icon(at, if t.liked { AppleIcon::HeartFull } else { AppleIcon::Heart }, t.liked, HitAction::ToggleLike(t.id.clone()));
        let at = place(p, 1);
        p.icon(at, AppleIcon::AddTo, false, HitAction::Later(PostAction::AddSongs(vec![t.id.clone()])));
        if removable {
            let at = place(p, 2);
            let action = HitAction::Later(PostAction::RemoveSongs(snap.active_playlist_id.clone(), vec![t.id.clone()]));
            p.icon(at, AppleIcon::Remove, false, action);
        }
        let at = place(p, actions - 1);
        p.icon(at, AppleIcon::More, false, HitAction::Later(PostAction::TrackMenu));
    } else {
        let w = language::width(p.dc, p.st.fonts[CAPTION], &t.quality) + p.px(12);
        let tag = rc(clock.left - p.px(6) - w, r.top + (height - p.px(20)) / 2, w, p.px(20));
        if says("quality") && !t.quality.is_empty() && !own::hidden(&t.quality) {
            let fill = p.tint(false);
            p.fill(tag, 6, Some(fill), None);
            p.text(CAPTION, tag, &t.quality, &th.text_muted, CENTER);
        }
        if says("like") && t.liked {
            let at = rc(clock.left - p.px(96), r.top, p.px(20), height);
            if !p.g.is_null() {
                draw_apple_icon(p.g, (at.left + at.right) as f32 / 2., (at.top + at.bottom) as f32 / 2., p.px(11) as f32, AppleIcon::HeartFull, argb(tone::ink(snap), 255));
            }
        }
    }

    // The columns stay where they are when the pointer comes.
    let right = clock.left - button * (3 + i32::from(removable));
    let left = thumb.right + p.px(12);
    let middle = if says("album") { left + (right - left) * 6 / 10 } else { right };
    let line = p.px(20);
    let y = r.top + (height - line * 2) / 2;
    let badge = language::width(p.dc, p.st.fonts[CAPTION], &t.platform_badge) + p.px(10);
    let title = typography::width(p.dc, p.st.fonts[BOLD], &t.title).min(middle - left - badge - p.px(18)).max(0);
    let title_ink: &str = if t.missing {
        if th.dark { "#FF929B" } else { "#AE1730" }
    } else if current {
        &th.accent
    } else {
        &th.text_primary
    };
    p.plain(BOLD, rc(left, y, title + p.px(2), line), &t.title, title_ink, LEFT);
    if !t.platform_badge.is_empty() && !own::hidden(&t.platform_badge) {
        let tag = rc(left + title + p.px(8), y + p.px(2), badge, p.px(16));
        let fill = p.tint(false);
        p.fill(tag, 5, Some(fill), None);
        p.text(CAPTION, tag, &t.platform_badge, &th.text_muted, CENTER);
    }
    let mut words = rc(left, y + line, middle - left - p.px(12), line);
    if t.missing {
        // What helps stands right there.
        let w = language::width(p.dc, p.st.fonts[SMALL], "重新定位");
        let b = RECT { left: words.right - w, ..words };
        if w * 2 < words.right - words.left {
            words.right = (words.left + language::width(p.dc, p.st.fonts[SMALL], &note(t)) + p.px(4)).min(b.left - p.px(10));
            let b = rc(words.right + p.px(10), b.top, w, line);
            p.text(SMALL, b, "重新定位", &th.accent, LEFT);
            p.hit(b, HitAction::Later(PostAction::Relocate(t.id.clone())));
        }
    }
    p.text(SMALL, words, &note(t), &th.text_muted, LEFT);
    // A single is called like its song, which stands there already.
    if says("album") && t.album != t.title {
        p.plain(SMALL, rc(middle, r.top, right - middle - p.px(12), height), &t.album, &th.text_secondary, LEFT);
    }
}
