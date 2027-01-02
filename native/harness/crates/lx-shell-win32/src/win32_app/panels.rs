//! Light cards at the button that opened them: the time of the lyrics, how the lyrics look, and what the player bar does
//! not show all the time. The page behind stays clear, so every change is seen at once.
use super::*;
use kit::{Pane, CAPTION, CENTER, LEFT};
use serde_json::json;
use tray::options;

const WIDE: i32 = 396;
/// Room for the names on the left.
const NAME: i32 = 78;
const CHIP: i32 = 28;
const DOT: i32 = 28;

type Chip = (String, bool, HitAction);
enum Row {
    Chips(String, Vec<Chip>),
    Switch(&'static str, bool, HitAction),
    /// Codes of colours, nothing for the usual one, then one of the user's own.
    Colours(&'static str, &'static str, String, &'static [&'static str]),
    Note(&'static str),
    Link(&'static str, HitAction),
}

pub(super) fn is(what: &ActivePopover) -> bool {
    matches!(what, ActivePopover::LyricTime | ActivePopover::LyricLooks | ActivePopover::More)
}
fn run(command: KernelCommand) -> HitAction {
    HitAction::Run(command)
}
fn one_of(key: &str, now: &str, all: &[(&str, &str)]) -> Vec<Chip> {
    all.iter().map(|(id, name)| (name.to_string(), *id == now, run(options(json!({ key: id }))))).collect()
}

fn time(snap: &KernelSnapshot) -> Vec<Row> {
    if snap.lyrics_lines.is_empty() {
        let text = if snap.playback.current_track.is_some() { "这首歌暂时没有歌词" } else { "播放歌曲后在这里显示歌词" };
        let mut rows = vec![Row::Note(text)];
        if snap.playback.current_track.is_some() && snap.lyric_finder.enabled {
            rows.push(Row::Link("搜索歌词", run(finder::command(lx_contract::LyricFinderAction::Open))));
        }
        return rows;
    }
    let (at, step) = (snap.playback.lyric_offset_ms, snap.options.lyric_step as i32);
    let by = |ms: i32| (lx_contract::seconds(ms, true).replace('-', "−"), false, run(KernelCommand::AdjustLyricOffset { delta_ms: ms, reset: false, to_ms: None }));
    let mut steps: Vec<Chip> = lx_contract::LYRIC_STEPS
        .into_iter()
        .filter(|ms| *ms <= 2000)
        .map(|ms| (lx_contract::seconds(ms.into(), false), i32::from(ms) == step, run(options(json!({ "lyric_step": ms })))))
        .collect();
    if !steps.iter().any(|s| s.1) {
        steps.push((lx_contract::seconds(step, false), true, HitAction::Nothing));
    }
    steps.push(("其他…".into(), false, HitAction::Later(PostAction::LyricStep)));
    vec![
        Row::Chips("歌词提前".into(), vec![by(-2 * step), by(-step), ("复原".into(), false, run(KernelCommand::AdjustLyricOffset { delta_ms: 0, reset: true, to_ms: None })), by(step), by(2 * step)]),
        Row::Chips("现在".into(), vec![(format!("{} 秒", lx_contract::seconds(at, true)), at != 0, HitAction::Later(PostAction::LyricTime)), ("填写秒数…".into(), false, HitAction::Later(PostAction::LyricTime))]),
        Row::Chips("每次移动".into(), steps),
        Row::Note("歌词出现得太晚点 +，太早点 −。只改这首歌"),
    ]
}
fn looks(snap: &KernelSnapshot) -> Vec<Row> {
    let (o, l, p) = (&snap.options, &snap.layout, &snap.playback);
    let size = |by: i32| run(options(json!({ "lyric_size": (o.lyric_size as i32 + by).clamp(70, 200) })));
    let sing = tray::enabled(snap, sing::ID);
    let mut styles = vec![("scroll", "滚动")];
    styles.extend(lx_contract::scene::STYLES);
    if sing {
        styles.push(("sing", "K 歌"));
    }
    let view = if o.lyric_view == "sing" && !sing { "scroll" } else { &o.lyric_view };
    let mut rows = vec![
        Row::Chips("对齐".into(), one_of("lyric_align", &o.lyric_align, &[("left", "靠左"), ("center", "居中"), ("right", "靠右")])),
        Row::Chips("字号".into(), vec![("小一点".into(), false, size(-10)), (format!("{}%", o.lyric_size), o.lyric_size != 100, run(options(json!({ "lyric_size": 100 })))), ("大一点".into(), false, size(10))]),
        Row::Chips("显示样式".into(), one_of("lyric_view", view, &styles)),
        Row::Switch("译文", p.show_translation, run(KernelCommand::ToggleLyricTranslation)),
        Row::Switch("罗马音", p.show_roman, run(KernelCommand::ToggleLyricRoman)),
        Row::Colours("背景", "lyric_back", l.lyric_back.clone(), &["", "#15151A", "#26304A", "#3A2430", "#20382F", "#FFF4D9", "#FFFFFF"]),
        Row::Colours("文字颜色", "lyric_ink", l.lyric_ink.clone(), &["", "#FFFFFF", "#1B1B1F", "#FFD479", "#8EE3C8", "#FF9EB5"]),
        Row::Switch("逐字点亮", o.lyric_words, run(options(json!({ "lyric_words": !o.lyric_words })))),
        Row::Switch("频谱", tray::enabled(snap, bars::ID), run(KernelCommand::TogglePlugin { plugin_id: bars::ID.into() })),
    ];
    if lx_contract::scene::is(view) {
        rows.insert(3, Row::Switch("火花", o.lyric_sparks, run(options(json!({ "lyric_sparks": !o.lyric_sparks })))));
    }
    rows.push(Row::Link("全部歌词设置 ›", HitAction::Later(PostAction::Settings("lyrics"))));
    rows
}
fn more(snap: &KernelSnapshot) -> Vec<Row> {
    let p = &snap.playback;
    let speed = |percent: u16| (format!("{}x", f32::from(percent) / 100.), p.speed_percent == percent, run(KernelCommand::SetSpeed { speed_percent: percent }));
    let speeds = [50, 75, 100, 110, 125, 150, 175, 200];
    let mut fast: Vec<Chip> = speeds.map(speed).into();
    if !speeds.contains(&p.speed_percent) {
        fast.push(speed(p.speed_percent));
    }
    let sleep = |minutes| run(KernelCommand::SetSleepTimer { minutes });
    let mut stops: Vec<Chip> = [15, 30, 60, 90].map(|n| (format!("{n} 分钟"), false, sleep(n))).into();
    stops.push(("其他…".into(), false, HitAction::Later(PostAction::SleepTime)));
    if let Some(rest) = p.sleep_timer_rem_sec {
        let left = if rest == 0 { "播完这首就停，点这里取消".into() } else { format!("还有 {} 分钟，点这里取消", rest.div_ceil(60)) };
        stops.push((left, true, sleep(0)));
    }
    let mut rows = vec![Row::Chips("播放速度".into(), fast), Row::Chips("定时停止".into(), stops)];
    let sound: Vec<Chip> = parts::pills(snap).into_iter().map(|(label, on, room)| (label, on, HitAction::Later(PostAction::SoundMenu(room)))).collect();
    if !sound.is_empty() {
        rows.push(Row::Chips("音效".into(), sound));
    }
    if p.current_track.is_some() {
        rows.push(Row::Link("添加到歌单…", HitAction::Later(PostAction::Collect)));
    }
    rows.push(Row::Switch("桌面歌词", p.desktop_lyrics_open, run(KernelCommand::ToggleDesktopLyrics)));
    rows.push(Row::Link("全部音效 ›", HitAction::SwitchPage("effects".into())));
    rows
}

/// Where chips stand beside the names, from the top of their row. They go on below when the line is full.
unsafe fn flow(p: &Pane, width: i32, chips: &[Chip]) -> Vec<RECT> {
    let (from, gap) = (p.px(NAME), p.px(6));
    let (mut x, mut y) = (from, 0);
    chips
        .iter()
        .map(|c| {
            let w = (p.chip_width(&c.0) - p.px(4)).min(width - from);
            if x > from && x + w > width {
                (x, y) = (from, y + p.px(CHIP) + gap);
            }
            x += w + gap;
            rc(x - w - gap, y, w, p.px(CHIP))
        })
        .collect()
}
unsafe fn height(p: &Pane, width: i32, row: &Row) -> i32 {
    match row {
        Row::Chips(_, chips) => flow(p, width, chips).last().map_or(0, |r| r.bottom) + p.px(12),
        Row::Switch(..) => p.px(34),
        Row::Colours(..) => p.px(DOT + 14),
        Row::Note(_) => p.px(24),
        Row::Link(..) => p.px(34),
    }
}
unsafe fn draw(p: &mut Pane, r: RECT, row: &Row) {
    let th = p.th;
    let name = |p: &mut Pane, text: &str, high: i32| p.text(CAPTION, rc(r.left, r.top, p.px(NAME - 6), high), text, &th.text_secondary, LEFT);
    match row {
        Row::Chips(text, chips) => {
            let high = p.px(CHIP);
            name(p, text, high);
            for ((label, on, action), at) in chips.iter().zip(flow(p, r.right - r.left, chips)) {
                let b = rc(r.left + at.left, r.top + at.top, at.right - at.left, high);
                if own::hidden(label) {
                    continue;
                }
                let fill = if *on { argb(&th.accent_soft, 255) } else { p.tint(p.over(&b)) };
                p.fill(b, 99, Some(fill), None);
                p.text(CAPTION, b, label, if *on { &th.accent } else { &th.text_primary }, CENTER);
                p.hit(b, action.clone());
            }
        }
        Row::Switch(text, on, action) => {
            let high = p.px(22);
            p.text(CAPTION, rc(r.left, r.top, r.right - r.left - p.px(50), high), text, &th.text_secondary, LEFT);
            p.switch(r.right - p.px(38), r.top, *on, action.clone());
        }
        Row::Colours(text, key, now, all) => {
            let side = p.px(DOT);
            name(p, text, side);
            let mut x = r.left + p.px(NAME);
            let gap = ((r.right - x - side) / all.len() as i32 - side).clamp(0, p.px(8));
            let own = !now.is_empty() && !all.iter().any(|c| c.eq_ignore_ascii_case(now));
            for code in all.iter().copied().chain([if own { now } else { "+" }]) {
                let b = rc(x, r.top, side, side);
                let last = code == "+" || own && code == now.as_str();
                let on = code.eq_ignore_ascii_case(now);
                let line = p.hairline();
                let fill = if code.starts_with('#') { argb(code, 255) } else { p.tint(p.over(&b)) };
                p.fill(b, 99, Some(fill), Some(line));
                if on {
                    let out = p.px(3);
                    p.fill(RECT { left: b.left - out, top: b.top - out, right: b.right + out, bottom: b.bottom + out }, 99, None, Some(argb(&th.accent, 255)));
                }
                if code.is_empty() {
                    p.plain(CAPTION, b, "A", &th.text_primary, CENTER);
                    p.hint(b, if *key == "lyric_ink" { "自动" } else { "跟随封面" });
                } else if code == "+" && !p.g.is_null() {
                    draw_apple_icon(p.g, (b.left + b.right) as f32 / 2., (b.top + b.bottom) as f32 / 2., p.px(11) as f32, AppleIcon::Plus, argb(&th.text_secondary, 255));
                }
                let action = if last { HitAction::Later(PostAction::LyricColor(if *key == "lyric_ink" { "page.lyric_ink" } else { "page.lyric_back" })) } else { run(settings::layout(json!({ *key: code }))) };
                p.hit(b, action);
                x += side + gap;
            }
        }
        Row::Note(text) => p.text(CAPTION, RECT { bottom: r.top + p.px(18), ..r }, text, &th.text_muted, LEFT),
        Row::Link(text, action) => {
            let w = language::width(p.dc, p.st.fonts[CAPTION], text) + p.px(8);
            let b = rc(r.left, r.top, w, p.px(CHIP));
            p.text(CAPTION, b, text, &th.accent, LEFT);
            p.hit(b, action.clone());
        }
    }
}

/// Keep the card beside the live words. When only part of it fits there, leave as many words visible as possible.
fn card_left(all: RECT, from: RECT, preview: Option<RECT>, wide: i32, gap: i32) -> i32 {
    let right = preview.map_or(from.right, |r| from.right.min(r.left - gap));
    (right - wide).clamp(all.left + gap, (all.right - wide - gap).max(all.left + gap))
}

pub(super) unsafe fn card(p: &mut Pane, snap: &KernelSnapshot, above: bool) {
    let rows = match p.st.popover {
        ActivePopover::LyricTime if p.st.page == "lyrics" => time(snap),
        ActivePopover::LyricLooks if p.st.page == "lyrics" => looks(snap),
        ActivePopover::More => more(snap),
        _ => return p.st.popover = ActivePopover::None,
    };
    let above = above && p.st.popover == ActivePopover::More;
    let (th, all, from) = (p.th, p.area, p.st.popover_anchor);
    // A click beside it puts it away and does nothing else.
    p.hit(all, HitAction::ClosePopover);
    let (gap, pad, wide) = (p.px(8), p.px(18), p.px(WIDE));
    let room = if above { from.top - all.top } else { all.bottom - from.bottom } - gap * 2;
    let inner = wide - pad * 2;
    let content: i32 = rows.iter().map(|r| height(p, inner, r)).sum();
    let high = (content + p.px(28)).min(room);
    let preview = if p.st.popover == ActivePopover::LyricLooks { p.st.stage.preview() } else { None };
    let left = card_left(all, from, preview, wide, gap);
    let r = rc(left, if above { from.top - gap - high } else { from.bottom + gap }, wide, high);
    p.st.screen.holes.push(r);
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, p.px(16) as f32, th.dark);
        let rim = p.hairline();
        gp_round_rect(p.g, r, p.px(16) as f32, Some(argb(&th.bg_surface, 250)), Some(rim));
    }
    p.hit(r, HitAction::Nothing);
    let inside = RECT { left: r.left + pad, top: r.top + p.px(16), right: r.right - pad, bottom: r.bottom - p.px(8) };
    let outer = std::mem::replace(&mut p.area, inside);
    let page = std::mem::replace(&mut p.st.scroll_y, p.st.key_scroll);
    let mut y = p.scroll(content);
    for row in &rows {
        let h = height(p, inner, row);
        let at = rc(p.area.left, y, inner, h);
        if p.visible(&at) {
            draw(p, at, row);
        }
        y += h;
    }
    p.end_scroll();
    p.st.key_scroll = std::mem::replace(&mut p.st.scroll_y, page);
    p.area = outer;
}
/// Opens one of them from a menu, at its button.
pub(super) unsafe fn open(h: HWND, what: ActivePopover) {
    STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
        let button = st.hits.iter().find_map(|hit| match &hit.action {
            HitAction::OpenDropdown(w, r) if *w == what => Some(*r),
            _ => None,
        });
        if let Some(r) = button {
            (st.popover, st.popover_anchor, st.key_scroll) = (what, r, 0);
        }
    });
    InvalidateRect(h, null(), 0);
}

#[test]
fn style_card_moves_off_the_lyrics_without_leaving_the_window() {
    for dpi in [96, 144, 192] {
        let px = |v| s(v, dpi);
        let all = rc(0, 0, px(1060), px(700));
        let from = rc(px(850), px(16), px(44), px(34));
        let place = |left| card_left(all, from, Some(rc(px(left), px(64), px(420), px(530))), px(WIDE), px(8));
        assert_eq!(place(580) + px(WIDE), px(580) - px(8));
        assert_eq!(place(310), px(8));
        assert_eq!(card_left(all, from, None, px(WIDE), px(8)), from.right - px(WIDE));
    }
}
