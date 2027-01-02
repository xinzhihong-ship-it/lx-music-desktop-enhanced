//! The parts of the player: how wide each is and how it looks, wherever the layout puts it.
use super::*;
use arrange::Grip;
use kit::{Pane, CAPTION, CENTER, LEFT};
use lx_contract::LAYOUT_PARTS;

const BOLD: usize = 2;
const GAP: i32 = 4;
/// A button that is a picture.
const PICTURE: i32 = 34;

pub(super) fn name(id: &str) -> &'static str {
    LAYOUT_PARTS.iter().find(|p| p.0 == id).map_or("", |p| p.1)
}
/// Round buttons that open the sound menus: label, in use, whether it is the one for rooms.
pub(super) fn pills(snap: &KernelSnapshot) -> Vec<(String, bool, bool)> {
    let (eq, rooms) = (&snap.sound.equalizer, &snap.sound.rooms);
    let mut out = vec![];
    if eq.enabled {
        let name = eq.curves.iter().find(|c| c.id == eq.curve).map_or("自定义", |c| &c.name);
        out.push((format!("均衡器  {name}"), eq.curve != "flat", false));
    }
    if rooms.enabled {
        let name = rooms.list.iter().find(|r| r.id == rooms.active).map_or("关", |r| &r.name);
        out.push((format!("混响  {name}"), !rooms.active.is_empty(), true));
    }
    out
}
fn speed(snap: &KernelSnapshot) -> String {
    format!("{:.2}x", snap.playback.speed_percent as f32 / 100.).replace(".00x", ".0x")
}
/// Minutes until the music stops. Nothing when it stops after this song.
fn sleep(snap: &KernelSnapshot) -> String {
    snap.playback.sleep_timer_rem_sec.filter(|&rem| rem > 0).map_or(String::new(), |rem| (rem / 60).max(1).to_string())
}
fn queue(snap: &KernelSnapshot) -> String {
    match snap.playback.queue_count {
        0 => String::new(),
        n => n.to_string(),
    }
}

/// A button of a plugin: `own:` and its number.
fn own_part(id: &str) -> Option<(String, HitAction)> {
    own::buttons("bar").into_iter().nth(id.strip_prefix("own:")?.parse().ok()?)
}
/// The default entry and one physical device are a single destination.
pub(super) fn visible(id: &str, snap: &KernelSnapshot, editing: bool) -> bool {
    id != "output" || editing || snap.playback.browser.is_some() || snap.audio_devices.len() > 2
}
/// Nothing for the song that plays, which takes what is left.
unsafe fn width(p: &Pane, snap: &KernelSnapshot, id: &str) -> i32 {
    let text = |t: &str, more: i32, least: i32| (language::width(p.dc, p.st.fonts[CAPTION], t) + p.px(more)).max(p.px(least));
    if let Some((label, _)) = own_part(id) {
        return p.chip_width(&label);
    }
    match id {
        "controls" => p.px(92),
        _ if !visible(id, snap, p.st.arrange.on) => 0,
        "mode" | "lyrics" | "layout" | "output" | "more" => p.px(PICTURE),
        "speed" => text(&speed(snap), 18, 46),
        "quality" => text(quality_short_label(&snap.playback.preferred_quality), 18, 50),
        "volume" => p.px(104),
        "queue" => pictured(p, &queue(snap)),
        "sleep" => pictured(p, &sleep(snap)),
        "sound" => {
            let all = pills(snap);
            let wide: i32 = all.iter().map(|(label, ..)| p.chip_width(label) + p.px(8)).sum();
            if all.is_empty() && p.st.arrange.on { text(name(id), 24, 40) } else { (wide - p.px(8)).max(0) }
        }
        "mcp" => text("MCP", 32, 40),
        _ => 0,
    }
}

/// How wide a picture with a few letters beside it is.
unsafe fn pictured(p: &Pane, words: &str) -> i32 {
    if words.is_empty() { p.px(PICTURE) } else { language::width(p.dc, p.st.fonts[CAPTION], words) + p.px(PICTURE + 8) }
}
/// Nothing around a button until the mouse is over it or what it stands for is in use.
unsafe fn plate(p: &mut Pane, r: RECT, on: bool) {
    let over = p.over(&r);
    if on || over {
        let fill = if on { argb(&p.th.accent_soft, 255) } else { p.tint(false) };
        p.fill(r, 99, Some(fill), None);
    }
}
/// A button with a text that opens a menu below or above it.
unsafe fn opener(p: &mut Pane, r: RECT, label: &str, on: bool, menu: ActivePopover) {
    let th = p.th;
    let on = on || p.st.popover == menu;
    plate(p, r, on);
    p.text(CAPTION, r, label, if on { &th.accent } else { &th.text_primary }, CENTER);
    opens(p, r, menu);
}
unsafe fn opens(p: &mut Pane, r: RECT, menu: ActivePopover) {
    if p.st.popover == menu && p.st.popover_anchor.right <= p.st.popover_anchor.left {
        p.st.popover_anchor = r;
    }
    p.hit(r, HitAction::OpenDropdown(menu, r));
}
/// A button that is a picture, maybe with a few letters. Plugins know it by its name, the mouse shows what it does.
unsafe fn picture(p: &mut Pane, r: RECT, icon: AppleIcon, words: &str, on: bool, name: &str, hint: &str) -> bool {
    if !own::drawn(&r, name) {
        return false;
    }
    let th = p.th;
    plate(p, r, on);
    let color = if on { &th.accent } else if p.over(&r) { &th.text_primary } else { &th.text_secondary };
    // Where there is little room the picture has to do.
    let small = words.is_empty() || r.right - r.left < pictured(p, words);
    let x = if small { (r.left + r.right) / 2 } else { (r.left + r.right - pictured(p, words)) / 2 + p.px(17) };
    if !p.g.is_null() {
        draw_apple_icon(p.g, x as f32, (r.top + r.bottom) as f32 / 2., p.px(13) as f32, icon, argb(color, 255));
    }
    if !small {
        p.plain(CAPTION, RECT { left: x + p.px(12), ..r }, words, color, LEFT);
    }
    p.hint(r, hint);
    true
}

/// Draws one part into `all`, which is at least as large as it needs.
unsafe fn draw(p: &mut Pane, snap: &KernelSnapshot, id: &str, all: RECT) {
    let th = p.th;
    let mid = (all.top + all.bottom) / 2;
    let line = |h: i32| RECT { top: mid - h / 2, bottom: mid - h / 2 + h, ..all };
    let r = line(p.px(PICTURE));
    let pb = &snap.playback;
    if let Some((label, action)) = own_part(id) {
        return p.button(line(p.px(28)), &label, kit::Tone::Plain, Some(action));
    }
    match id {
        "controls" => {
            // In a wide place the three stand in its middle.
            let x = (all.left + all.right) / 2 - p.px(46);
            let color = [argb(&th.text_secondary, 225), argb(&th.text_primary, 240)];
            for (at, size, icon, tint, action) in [(14, 11, 2, 0, HitAction::PrevTrack), (46, 15, if pb.playing { 1 } else { 0 }, 1, HitAction::TogglePlay), (78, 11, 3, 0, HitAction::NextTrack)] {
                let side = p.px(if at == 46 { 34 } else { 28 });
                let spot = rc(x + p.px(at) - side / 2, mid - side / 2, side, side);
                plate(p, spot, false);
                if !p.g.is_null() {
                    draw_transport_icon(p.g, (x + p.px(at)) as f32, mid as f32, p.px(size) as f32, icon, color[tint]);
                }
                p.hit(spot, action);
            }
        }
        "mode" => {
            let at = pb.active_mode_idx;
            // One click is the next way, as in other players. The right button shows all of them.
            if picture(p, r, mode_icon(at), "", matches!(at, 2 | 3), mode_label(snap), mode_label(snap)) {
                if p.st.popover == ActivePopover::Mode && p.st.popover_anchor.right <= p.st.popover_anchor.left {
                    p.st.popover_anchor = r;
                }
                p.hit(r, HitAction::NextMode(r));
            }
        }
        "more" => {
            let on = pb.speed_percent != 100 || pb.sleep_timer_rem_sec.is_some() || p.st.popover == ActivePopover::More;
            if picture(p, r, AppleIcon::Sliders, "", on, name(id), "播放速度、定时停止、音效") {
                opens(p, r, ActivePopover::More);
            }
        }
        "speed" => opener(p, r, &speed(snap), pb.speed_percent != 100, ActivePopover::Speed),
        "quality" => opener(p, r, quality_short_label(&pb.preferred_quality), false, ActivePopover::Quality),
        "sleep" => {
            let on = pb.sleep_timer_rem_sec.is_some() || p.st.popover == ActivePopover::SleepTimer;
            if picture(p, r, AppleIcon::Clock, &sleep(snap), on, name(id), "定时停止") {
                opens(p, r, ActivePopover::SleepTimer);
            }
        }
        "output" => {
            let on = p.st.popover == ActivePopover::SettingsDevice;
            if picture(p, r, AppleIcon::Speaker, "", on || pb.browser.is_some(), name(id), "声音从哪里放出来") {
                opens(p, r, ActivePopover::SettingsDevice);
            }
        }
        "lyrics" => {
            if picture(p, r, AppleIcon::Words, "", pb.desktop_lyrics_open, name(id), "桌面歌词") {
                p.hit(r, HitAction::ToggleDesktopLyrics);
            }
        }
        "volume" => {
            let speaker = rc(all.left, mid - p.px(14), p.px(28), p.px(28));
            if !p.g.is_null() {
                let kind = if pb.muted || pb.volume == 0 { AppleIcon::Mute } else { AppleIcon::Loud };
                draw_apple_icon(p.g, (speaker.left + p.px(14)) as f32, mid as f32, p.px(13) as f32, kind, argb(if pb.muted { &th.accent } else { &th.text_secondary }, 235));
            }
            p.hit(speaker, HitAction::Run(KernelCommand::SetMuted { muted: !pb.muted }));
            let volume = if pb.muted { 0 } else { pb.volume };
            let all = RECT { left: speaker.right, ..all };
            let track = rc(all.left + p.px(6), mid - 2, all.right - all.left - p.px(12), 4);
            let hair = p.hairline();
            p.fill(track, 2, Some(hair), None);
            let full = (((track.right - track.left) as f32 * volume as f32 / 100.) as i32).max(4);
            p.fill(RECT { right: track.left + full, ..track }, 2, Some(argb(&th.text_secondary, 220)), None);
            if !p.g.is_null() {
                gp_circle(p.g, (track.left + full) as f32, mid as f32, 5., argb(&th.text_primary, 240));
            }
            p.hit(RECT { top: speaker.top, bottom: speaker.bottom, ..all }, HitAction::Slide(track, slide::Slide::Volume));
        }
        "queue" => {
            let open = p.st.queue.open;
            if picture(p, r, AppleIcon::Queue, &queue(snap), open, name(id), "播放列表") {
                p.hit(r, HitAction::QueuePanel(!open));
            }
        }
        "layout" => {
            if picture(p, r, AppleIcon::Parts, "", false, name(id), "布局") {
                p.hit(r, HitAction::Arrange(true));
            }
        }
        "sound" => {
            let (mut x, h) = (all.left, p.px(28));
            let all_pills = pills(snap);
            if all_pills.is_empty() && p.st.arrange.on {
                let fill = p.tint(false);
                p.fill(r, 99, Some(fill), None);
                p.text(CAPTION, r, name(id), &th.text_muted, CENTER);
            }
            for (label, on, room) in all_pills {
                let w = p.chip_width(&label).min(all.right - x);
                if w < h {
                    break;
                }
                let r = rc(x, mid - h / 2, w, h);
                let fill = if on { argb(&th.accent_soft, 255) } else { p.tint(p.over(&r)) };
                p.fill(r, 99, Some(fill), None);
                p.text(CAPTION, r, &label, if on { &th.accent } else { &th.text_primary }, CENTER);
                p.hit(r, HitAction::Later(PostAction::SoundMenu(room)));
                x += w + p.px(8);
            }
        }
        "mcp" => {
            plate(p, r, false);
            if !p.g.is_null() {
                gp_circle(p.g, (r.left + p.px(13)) as f32, mid as f32, p.px(3) as f32, if snap.mcp_enabled { argb_rgb(52, 199, 89, 255) } else { argb(&th.text_muted, 160) });
            }
            p.plain(CAPTION, RECT { left: r.left + p.px(22), ..r }, "MCP", &th.text_muted, LEFT);
            p.hint(r, if snap.mcp_enabled { "MCP 就绪" } else { "MCP 停用" });
            p.hit(r, HitAction::SwitchPage("settings".into()));
        }
        "now" => now(p, snap, line(p.px(40))),
        _ => {}
    }
}

/// The song that plays, how far it is, and the way to its lyrics.
unsafe fn now(p: &mut Pane, snap: &KernelSnapshot, r: RECT) {
    let th = p.th;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let pb = &snap.playback;
    let seed = pb.current_track.as_ref().and_then(|c| snap.tracks.iter().position(|t| t.id == c.id)).unwrap_or(0);
    let dur = pb.duration_sec.max(1);
    let hair = p.hairline();
    let fill = p.tint(false);
    p.fill(r, 12, Some(fill), None);
    let inset = p.px(4);
    let cover = rc(r.left + inset, r.top + inset, h - inset * 2, h - inset * 2);
    if !p.g.is_null() {
        if !album_image(p.g, snap, cover, p.px(8) as f32) {
            draw_apple_art(p.g, p.dc, p.st.fonts[CAPTION], cover, seed, "", p.px(8) as f32);
        }
        if p.st.page == "lyrics" {
            p.fill(cover, 8, None, Some(argb(&th.accent, 230)));
        }
    }
    let held = p.st.drag.filter(|d| matches!(d.kind, slide::Slide::Seek(_)));
    let ratio = held.map_or((pb.position_ms as f32 / 1000. / dur as f32).clamp(0., 1.), |d| d.ratio);
    let track = rc(cover.right + p.px(10), r.bottom - p.px(5), w - h - p.px(18), p.px(3).max(2));
    p.fill(track, 2, Some(hair), None);
    let done = ((track.right - track.left) as f32 * ratio) as i32;
    if done > 0 {
        p.fill(RECT { right: track.left + done, ..track }, 2, Some(argb(&th.accent, 255)), None);
    }
    let seek = RECT { top: r.bottom - p.px(12), bottom: r.bottom, ..track };
    p.hit(cover, HitAction::ToggleLyricsStage);
    p.hit(rc(cover.right, r.top, w - h, h - p.px(12)), HitAction::ToggleLyricsStage);
    p.hit(seek, HitAction::Slide(seek, slide::Slide::Seek(dur)));

    let more = key::in_bar(p, snap, rc(cover.right, r.top, w - h, h - p.px(4)));
    let (x, w) = (cover.right + p.px(8), w - h - p.px(16) - more);
    let (title, sub) = if pb.loading {
        let title = pb.current_track.as_ref().map_or_else(|| "LX Music".into(), |t| t.title.clone());
        (title, language::say(snap.status_message.as_deref().filter(|m| !m.is_empty()).unwrap_or("正在加载…")).into_owned())
    } else if let Some(t) = &pb.current_track {
        let artist = if t.artist == "未知歌手" { language::say("未知歌手").into_owned() } else { t.artist.clone() };
        let quality = match (pb.quality.as_str(), pb.quality_lowered) {
            ("", _) => String::new(),
            (q, false) => format!("  {q}"),
            (q, true) => format!("  {q}{}", language::say("（低于请求）")),
        };
        let at = format!("{artist}  {:02}:{:02}", pb.position_sec / 60, pb.position_sec % 60);
        let long = format!("{at} / {:02}:{:02}{quality}", dur / 60, dur % 60);
        // The length goes before the time does.
        let fits = typography::width(p.dc, p.st.fonts[CAPTION], &long) <= w;
        (t.title.clone(), if fits { long } else { at })
    } else {
        ("LX Music".into(), language::say("还没有播放歌曲").into_owned())
    };
    p.plain(BOLD, rc(x, r.top, w, p.px(18)), &title, &th.text_primary, DT_CENTER | DT_SINGLELINE);
    p.plain(CAPTION, rc(x, r.top + p.px(19), w, p.px(15)), &sub, &th.text_muted, DT_CENTER | DT_SINGLELINE);
}

unsafe fn put(p: &mut Pane, snap: &KernelSnapshot, id: &str, r: RECT) {
    let _in = own::inside(&["播放栏", name(id)]);
    draw(p, snap, id, r);
    if id.starts_with("own:") {
        return;
    }
    if id == "now" {
        p.st.now = r;
    }
    p.st.arrange.spot(Grip::Part(id.into()), r);
}

/// Parts side by side: the first zone from the left, the last from the right, one between them in the middle of what is left.
pub(super) unsafe fn row(p: &mut Pane, snap: &KernelSnapshot, r: RECT, zones: &[&'static str]) {
    let gap = p.px(GAP);
    let ids: Vec<Vec<String>> = zones.iter().map(|z| {
        let _in = own::inside(&["播放栏"]);
        let mut all = snap.layout.zone(z).to_vec();
        own::arrange(&mut all, |id| name(id).to_owned());
        if *z == "right" {
            all.extend((0..own::buttons("bar").len()).map(|i| format!("own:{i}")));
        }
        all
    }).collect();
    let parts: Vec<Vec<(&str, i32)>> = ids.iter().map(|z| z.iter().map(|id| (id.as_str(), width(p, snap, id))).filter(|(id, w)| *w > 0 || *id == "now").collect()).collect();
    let all = || parts.iter().flatten();
    let gaps: i32 = parts.iter().map(|z| (z.len() as i32 - 1).max(0) * gap).sum::<i32>() + p.px(10) * (zones.len() as i32 - 1);
    let mut free = r.right - r.left - gaps - all().map(|x| x.1).sum::<i32>();
    // The list button does without its name before the song gets too little room.
    let least = if all().any(|x| x.0 == "now") { p.px(200) } else { 0 };
    let mut small = 0;
    if let Some((_, w)) = all().find(|x| x.0 == "queue").filter(|_| free < least) {
        small = p.px(PICTURE);
        free += w - small;
    }
    let song = free.clamp(p.px(120), p.px(410));
    let wide = |(id, w): &(&str, i32)| match *id {
        "now" => song,
        "queue" if small > 0 => small,
        _ => *w,
    };
    let sums: Vec<i32> = parts.iter().map(|z| z.iter().map(wide).sum::<i32>() + (z.len() as i32 - 1).max(0) * gap).collect();
    for (i, zone) in zones.iter().enumerate() {
        let mut x = if i == 0 {
            r.left
        } else if i + 1 == zones.len() {
            r.right - sums[i]
        } else {
            let (from, to) = (r.left + sums[0] + p.px(10), r.right - sums[zones.len() - 1] - p.px(10));
            from + (to - from - sums[i]) / 2
        };
        let least = p.px(if sums[i] == 0 { 46 } else { 0 });
        let from = if i > 0 && i + 1 == zones.len() { x - least } else { x };
        p.st.arrange.zone(zone, rc(from - p.px(4), r.top + p.px(4), sums[i].max(least) + p.px(8), r.bottom - r.top - p.px(8)));
        for part in &parts[i] {
            let w = wide(part);
            put(p, snap, part.0, rc(x, r.top, w, r.bottom - r.top));
            x += w + gap;
        }
    }
}

const LINE: i32 = 38;
/// Puts things side by side, and in a new row where there is no room left: left end and width of each, in rows.
/// What has no width of its own takes a whole row.
fn rows<T>(all: impl IntoIterator<Item = (T, Option<i32>)>, room: i32, gap: i32) -> Vec<Vec<(T, i32, i32)>> {
    let mut rows: Vec<Vec<(T, i32, i32)>> = vec![];
    let mut x = room + 1;
    for (thing, wide) in all {
        let w = wide.map_or(room, |w| w.min(room));
        if x + w > room {
            rows.push(vec![]);
            x = 0;
        }
        rows.last_mut().unwrap().push((thing, x, w));
        x += w + gap;
    }
    rows
}
unsafe fn side_rows<'a>(p: &Pane, snap: &'a KernelSnapshot, room: i32) -> Vec<(i32, Vec<(&'a str, i32, i32)>)> {
    let all = snap.layout.zone("side").iter()
        .filter(|id| visible(id, snap, p.st.arrange.on))
        .map(|id| (id.as_str(), (id != "now").then(|| width(p, snap, id))))
        .filter(|(_, w)| *w != Some(0));
    rows(all, room, p.px(GAP)).into_iter().map(|row| (p.px(if row[0].0 == "now" { 48 } else { LINE }), row)).collect()
}
/// Room the parts in the sidebar need.
pub(super) unsafe fn side_height(p: &mut Pane, snap: &KernelSnapshot, room: i32) -> i32 {
    let used: i32 = side_rows(p, snap, room).iter().map(|row| row.0).sum();
    if p.st.arrange.on { used.max(p.px(LINE)) + p.px(8) } else { used }
}
pub(super) unsafe fn side(p: &mut Pane, snap: &KernelSnapshot, r: RECT) {
    p.st.arrange.zone("side", RECT { bottom: r.bottom - p.px(6), ..r });
    let mut y = r.top;
    for (h, row) in side_rows(p, snap, r.right - r.left) {
        for (id, x, w) in row {
            put(p, snap, id, rc(r.left + x, y, w, h - p.px(4)));
        }
        y += h;
    }
}
#[test]
fn parts_in_the_sidebar_lie_side_by_side() {
    let all = [("a", Some(34)), ("b", Some(50)), ("now", None), ("c", Some(100)), ("d", Some(60)), ("e", Some(900))];
    assert_eq!(rows(all, 162, 4), [vec![("a", 0, 34), ("b", 38, 50)], vec![("now", 0, 162)], vec![("c", 0, 100)], vec![("d", 0, 60)], vec![("e", 0, 162)]]);
    assert_eq!(rows([("c", Some(100)), ("d", Some(58))], 162, 4), [vec![("c", 0, 100), ("d", 104, 58)]], "just fits");
}

/// Parts above everything else, each on a card of its own.
pub(super) unsafe fn floating(p: &mut Pane, snap: &KernelSnapshot, w: i32, h: i32) {
    let th = p.th;
    for (id, at) in &snap.layout.free {
        let wide = if id == "now" { p.px(330) } else { width(p, snap, id) };
        if wide == 0 {
            continue;
        }
        let (cw, ch) = (wide + p.px(20), p.px(if id == "now" { 54 } else { 42 }));
        let mut r = rc(((w - cw).max(0) as f32 * at[0]) as i32, ((h - ch).max(0) as f32 * at[1]) as i32, cw, ch);
        let window = frame::buttons();
        if r.right > window.left && r.top < window.bottom {
            r = rc(r.left, window.bottom, cw, ch);
        }
        p.st.screen.holes.push(r);
        if !p.g.is_null() {
            gp_soft_shadow(p.g, r, p.px(16) as f32, th.dark);
        }
        let line = p.hairline();
        p.fill(r, 16, Some(argb(&th.bg_surface, 250)), Some(line));
        p.hit(r, HitAction::Nothing);
        put(p, snap, id, rc(r.left + p.px(9), r.top, wide, ch));
        p.st.arrange.spot(Grip::Part(id.clone()), r);
    }
}

#[test]
fn output_appears_only_when_there_is_a_choice_or_the_layout_is_being_edited() {
    let mut snap = KernelSnapshot::default();
    for n in 0..=3 {
        snap.audio_devices = vec![String::new(); n].into();
        assert_eq!(visible("output", &snap, false), n > 2);
        assert!(visible("output", &snap, true));
        assert!(visible("volume", &snap, false));
    }
    snap.audio_devices = Default::default();
    snap.playback.browser = Some(Default::default());
    assert!(visible("output", &snap, false));
}
