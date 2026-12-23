//! The parts of the player: how wide each is and how it looks, wherever the layout puts it.
use super::*;
use arrange::Grip;
use kit::{Pane, CAPTION, CENTER, LEFT};
use lx_contract::LAYOUT_PARTS;

const BOLD: usize = 2;
const GAP: i32 = 6;

pub(super) fn name(id: &str) -> &'static str {
    LAYOUT_PARTS.iter().find(|p| p.0 == id).map_or("", |p| p.1)
}
/// Round buttons that open the sound menus: label, in use, whether it is the one for rooms.
fn pills(snap: &KernelSnapshot) -> Vec<(String, bool, bool)> {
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
    format!("{} ▾", format!("{:.2}x", snap.playback.speed_percent as f32 / 100.).replace(".00x", ".0x"))
}
fn sleep(snap: &KernelSnapshot) -> String {
    snap.playback.sleep_timer_rem_sec.map_or("定时停 ▾".into(), |rem| format!("⏱{}分 ▾", (rem / 60).max(1)))
}
fn queue(snap: &KernelSnapshot) -> String {
    match snap.playback.queue_count {
        0 => "播放列表".into(),
        n => format!("播放列表 {n}"),
    }
}
fn mcp(snap: &KernelSnapshot) -> &'static str {
    if snap.mcp_enabled { "● MCP 就绪" } else { "MCP 停用" }
}

/// Nothing for the song that plays, which takes what is left.
unsafe fn width(p: &Pane, snap: &KernelSnapshot, id: &str) -> i32 {
    let text = |t: &str, more: i32, least: i32| (language::width(p.dc, p.st.fonts[CAPTION], t) + p.px(more)).max(p.px(least));
    match id {
        "controls" => p.px(92),
        "mode" => text(mode_short_label(snap.playback.active_mode_idx), 14, 74),
        "speed" => text(&speed(snap), 14, 52),
        "quality" => text(quality_short_label(&snap.playback.preferred_quality), 14, 56),
        "lyrics" => text("桌面词", 14, 50),
        "volume" => p.px(98),
        "queue" => text(&queue(snap), 34, 60),
        "layout" => text("布局", 32, 52),
        "sound" => {
            let all = pills(snap);
            let wide: i32 = all.iter().map(|(label, ..)| p.chip_width(label) + p.px(8)).sum();
            if all.is_empty() && p.st.arrange.on { text(name(id), 24, 40) } else { (wide - p.px(8)).max(0) }
        }
        "sleep" => text(&sleep(snap), 14, 64),
        "output" => text("输出设备 ▾", 16, 64),
        "mcp" => text(mcp(snap), 16, 78),
        _ => 0,
    }
}

unsafe fn plate(p: &mut Pane, r: RECT, radius: i32, fill: &str, line: bool) {
    let hair = p.hairline();
    p.fill(r, radius, Some(argb(fill, 255)), line.then_some(hair));
}
/// A button with a text that opens a menu below or above it.
unsafe fn opener(p: &mut Pane, r: RECT, label: &str, on: bool, color: &str, radius: i32, menu: ActivePopover) {
    let th = p.th;
    let open = p.st.popover == menu;
    plate(p, r, radius, if on || open { &th.accent_soft } else { &th.bg_surface }, true);
    p.text(CAPTION, r, label, if on || open { &th.accent } else { color }, CENTER);
    if open && p.st.popover_anchor.right <= p.st.popover_anchor.left {
        p.st.popover_anchor = r;
    }
    p.hit(r, HitAction::OpenDropdown(menu, r));
}

/// Draws one part into `all`, which is at least as large as it needs.
unsafe fn draw(p: &mut Pane, snap: &KernelSnapshot, id: &str, all: RECT) {
    let th = p.th;
    let mid = (all.top + all.bottom) / 2;
    let line = |h: i32| RECT { top: mid - h / 2, bottom: mid - h / 2 + h, ..all };
    let r = line(p.px(26));
    let pb = &snap.playback;
    match id {
        "controls" => {
            // In a wide place the three stand in its middle.
            let x = (all.left + all.right) / 2 - p.px(46);
            let color = [argb(&th.text_secondary, 225), argb(&th.text_primary, 240)];
            for (at, size, icon, tint, action) in [(14, 11, 2, 0, HitAction::PrevTrack), (46, 15, if pb.playing { 1 } else { 0 }, 1, HitAction::TogglePlay), (78, 11, 3, 0, HitAction::NextTrack)] {
                if !p.g.is_null() {
                    draw_transport_icon(p.g, (x + p.px(at)) as f32, mid as f32, p.px(size) as f32, icon, color[tint]);
                }
                p.hit(rc(x + p.px(at - 15), mid - p.px(15), p.px(30), p.px(30)), action);
            }
        }
        "mode" => opener(p, r, mode_short_label(pb.active_mode_idx), false, &th.text_primary, 7, ActivePopover::Mode),
        "speed" => opener(p, r, &speed(snap), pb.speed_percent != 100, &th.text_secondary, 7, ActivePopover::Speed),
        "quality" => opener(p, r, quality_short_label(&pb.preferred_quality), false, &th.accent, 7, ActivePopover::Quality),
        "sleep" => opener(p, r, &sleep(snap), pb.sleep_timer_rem_sec.is_some(), &th.text_secondary, 11, ActivePopover::SleepTimer),
        "output" => opener(p, r, "输出设备 ▾", false, &th.text_secondary, 11, ActivePopover::SettingsDevice),
        "lyrics" => {
            let on = pb.desktop_lyrics_open;
            plate(p, r, 7, if on { &th.accent } else { &th.bg_surface }, !on);
            p.text(CAPTION, r, "桌面词", if on { &th.accent_text } else { &th.text_secondary }, CENTER);
            p.hit(r, HitAction::ToggleDesktopLyrics);
        }
        "volume" => {
            let speaker = rc(all.left, mid - p.px(11), p.px(22), p.px(22));
            if !p.g.is_null() {
                let kind = if pb.muted || pb.volume == 0 { AppleIcon::Mute } else { AppleIcon::Loud };
                draw_apple_icon(p.g, (speaker.left + p.px(10)) as f32, mid as f32, p.px(13) as f32, kind, argb(if pb.muted { &th.accent } else { &th.text_secondary }, 235));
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
            p.hit(RECT { top: mid - p.px(10), bottom: mid + p.px(10), ..all }, HitAction::Slide(track, slide::Slide::Volume));
        }
        "queue" => {
            let open = p.st.queue.open;
            plate(p, r, 7, if open { &th.accent_soft } else { &th.bg_surface }, true);
            let color = if open { &th.accent } else { &th.text_secondary };
            let label = queue(snap);
            // Where there is little room the picture has to do.
            let wide = language::width(p.dc, p.st.fonts[CAPTION], &label);
            let small = r.right - r.left < wide + p.px(28);
            let x = if small { (r.left + r.right) / 2 } else { (r.left + r.right - wide - p.px(18)) / 2 + p.px(6) };
            if !p.g.is_null() {
                draw_apple_icon(p.g, x as f32, mid as f32, p.px(12) as f32, AppleIcon::Queue, argb(color, 240));
            }
            if !small {
                p.text(CAPTION, RECT { left: x + p.px(12), ..r }, &label, color, LEFT);
            }
            p.hit(r, HitAction::QueuePanel(!open));
        }
        "layout" => {
            plate(p, r, 7, &th.bg_surface, true);
            let wide = language::width(p.dc, p.st.fonts[CAPTION], "布局");
            let x = (r.left + r.right - wide - p.px(18)) / 2 + p.px(6);
            if !p.g.is_null() {
                draw_apple_icon(p.g, x as f32, mid as f32, p.px(11) as f32, AppleIcon::Sliders, argb(&th.text_secondary, 230));
            }
            p.text(CAPTION, RECT { left: x + p.px(12), ..r }, "布局", &th.text_secondary, LEFT);
            p.hit(r, HitAction::Arrange(true));
        }
        "sound" => {
            let (mut x, h) = (all.left, p.px(24));
            let all_pills = pills(snap);
            if all_pills.is_empty() && p.st.arrange.on {
                plate(p, r, 11, &th.bg_surface, true);
                p.text(CAPTION, r, name(id), &th.text_muted, CENTER);
            }
            for (label, on, room) in all_pills {
                let w = p.chip_width(&label).min(all.right - x);
                let r = rc(x, mid - h / 2, w, h);
                plate(p, r, 11, if on { &th.accent_soft } else { &th.bg_surface }, !on);
                p.text(CAPTION, r, &label, if on { &th.accent } else { &th.text_secondary }, CENTER);
                p.hit(r, HitAction::Later(PostAction::SoundMenu(room)));
                x += w + p.px(8);
            }
        }
        "mcp" => {
            let on = snap.mcp_enabled;
            plate(p, r, 11, if on { &th.accent_soft } else { &th.bg_surface }, false);
            p.text(CAPTION, r, mcp(snap), if on { &th.accent } else { &th.text_muted }, CENTER);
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
    p.fill(r, 8, Some(if th.dark { argb_rgb(50, 50, 54, 255) } else { argb_rgb(242, 242, 245, 255) }), Some(hair));
    let cover = rc(r.left, r.top, h, h);
    if !p.g.is_null() {
        if !album_image(p.g, snap, cover, p.px(7) as f32) {
            draw_apple_art(p.g, p.dc, p.st.fonts[CAPTION], cover, seed, "", p.px(7) as f32);
        }
        if p.st.page == "lyrics" {
            p.fill(cover, 7, None, Some(argb(&th.accent, 230)));
        }
    }
    let held = p.st.drag.filter(|d| matches!(d.kind, slide::Slide::Seek(_)));
    let ratio = held.map_or((pb.position_ms as f32 / 1000. / dur as f32).clamp(0., 1.), |d| d.ratio);
    let track = rc(cover.right, r.bottom - 3, w - h, 3);
    p.fill(track, 1, Some(hair), None);
    let done = ((w - h) as f32 * ratio) as i32;
    if done > 0 {
        p.fill(RECT { right: track.left + done, ..track }, 1, Some(argb(&th.accent, 255)), None);
    }
    let seek = rc(cover.right, r.bottom - p.px(12), w - h, p.px(12));
    p.hit(cover, HitAction::ToggleLyricsStage);
    p.hit(rc(cover.right, r.top, w - h, h - p.px(12)), HitAction::ToggleLyricsStage);
    p.hit(seek, HitAction::Slide(seek, slide::Slide::Seek(dur)));

    let (title, sub) = if pb.loading {
        (language::say("正在加载...").into_owned(), language::say(snap.status_message.as_deref().unwrap_or_default()).into_owned())
    } else if let Some(t) = &pb.current_track {
        let artist = if t.artist == "未知歌手" { language::say("未知歌手").into_owned() } else { t.artist.clone() };
        let quality = match (pb.quality.as_str(), pb.quality_lowered) {
            ("", _) => String::new(),
            (q, false) => format!("  {q}"),
            (q, true) => format!("  {q}{}", language::say("（低于请求）")),
        };
        (t.title.clone(), format!("{artist}  {:02}:{:02} / {:02}:{:02}{quality}", pb.position_sec / 60, pb.position_sec % 60, dur / 60, dur % 60))
    } else {
        ("LX Music".into(), language::say("点击左侧封面展开歌词舞台").into_owned())
    };
    let more = key::in_bar(p, snap, rc(cover.right, r.top, w - h, h - p.px(4)));
    let (x, w) = (cover.right + p.px(8), w - h - p.px(16) - more);
    p.plain(BOLD, rc(x, r.top + p.px(3), w, p.px(16)), &title, &th.text_primary, DT_CENTER | DT_SINGLELINE);
    p.plain(CAPTION, rc(x, r.top + p.px(20), w, p.px(14)), &sub, &th.text_muted, DT_CENTER | DT_SINGLELINE);
}

unsafe fn put(p: &mut Pane, snap: &KernelSnapshot, id: &str, r: RECT) {
    draw(p, snap, id, r);
    if id == "now" {
        p.st.now = r;
    }
    p.st.arrange.spot(Grip::Part(id.into()), r);
}

/// Parts side by side: the first zone from the left, the last from the right, one between them in the middle of what is left.
pub(super) unsafe fn row(p: &mut Pane, snap: &KernelSnapshot, r: RECT, zones: &[&'static str]) {
    let gap = p.px(GAP);
    let parts: Vec<Vec<(&str, i32)>> = zones.iter().map(|z| snap.layout.zone(z).iter().map(|id| (id.as_str(), width(p, snap, id))).filter(|(id, w)| *w > 0 || *id == "now").collect()).collect();
    let all = || parts.iter().flatten();
    let gaps: i32 = parts.iter().map(|z| (z.len() as i32 - 1).max(0) * gap).sum::<i32>() + p.px(10) * (zones.len() as i32 - 1);
    let mut free = r.right - r.left - gaps - all().map(|x| x.1).sum::<i32>();
    // The list button does without its name before the song gets too little room.
    let least = if all().any(|x| x.0 == "now") { p.px(200) } else { 0 };
    let mut small = 0;
    if let Some((_, w)) = all().find(|x| x.0 == "queue").filter(|_| free < least) {
        small = p.px(32);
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

const LINE: i32 = 36;
/// Room the parts in the sidebar need.
pub(super) fn side_height(st: &UiState, snap: &KernelSnapshot) -> i32 {
    let tall = |id: &String| s(if id == "now" { 48 } else { LINE }, st.dpi);
    let used: i32 = snap.layout.zone("side").iter().map(tall).sum();
    if st.arrange.on { used.max(s(LINE, st.dpi)) + s(8, st.dpi) } else { used }
}
pub(super) unsafe fn side(p: &mut Pane, snap: &KernelSnapshot, r: RECT) {
    p.st.arrange.zone("side", RECT { bottom: r.bottom - p.px(6), ..r });
    let mut y = r.top;
    for id in snap.layout.zone("side") {
        let h = p.px(if id == "now" { 48 } else { LINE });
        put(p, snap, id, rc(r.left, y, r.right - r.left, h - p.px(4)));
        y += h;
    }
}

/// Parts above everything else, each on a card of its own.
pub(super) unsafe fn floating(p: &mut Pane, snap: &KernelSnapshot, w: i32, h: i32) {
    let th = p.th;
    for (id, at) in &snap.layout.free {
        let wide = if id == "now" { p.px(330) } else { width(p, snap, id) };
        if wide == 0 {
            continue;
        }
        let (cw, ch) = (wide + p.px(18), p.px(if id == "now" { 54 } else { 42 }));
        let r = rc(((w - cw).max(0) as f32 * at[0]) as i32, ((h - ch).max(0) as f32 * at[1]) as i32, cw, ch);
        p.st.screen.holes.push(r);
        if !p.g.is_null() {
            gp_soft_shadow(p.g, r, p.px(12) as f32, th.dark);
        }
        let line = p.hairline();
        p.fill(r, 12, Some(argb(&th.bg_surface, 250)), Some(line));
        p.hit(r, HitAction::Nothing);
        put(p, snap, id, rc(r.left + p.px(9), r.top, wide, ch));
        p.st.arrange.spot(Grip::Part(id.clone()), r);
    }
}
