//! The key of the playing song: a small label beside its name, and the panel to correct it.
use super::*;
use kit::{Pane, BODY, CAPTION, CENTER, HEADING, LEFT, RIGHT, TITLE};
use lx_contract::{SongKeyAction as Action, NOTES};

pub(super) fn command(action: Action) -> KernelCommand {
    KernelCommand::SongKey { action }
}
pub(super) fn set(action: Action) -> HitAction {
    HitAction::Run(command(action))
}
fn time(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// The label ends at the right of `r`. Returns how wide it is.
pub(super) unsafe fn label(p: &mut Pane, snap: &KernelSnapshot, r: RECT, shade: &dyn Fn(f32) -> String) -> i32 {
    let d = &snap.song_key;
    if !d.enabled || snap.playback.current_track.is_none() {
        return 0;
    }
    let text = match d.at(snap.playback.position_ms) {
        Some(i) => d.segments[i].name.clone(),
        None if d.busy => "识别调性…".into(),
        None => "歌曲调性".into(),
    };
    let w = language::width(p.dc, p.st.fonts[CAPTION], &text) + p.px(20);
    let r = RECT { left: r.right - w, ..r };
    let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
    p.fill(r, 11, Some(argb(&shade(1.), if d.open { 230 } else if hover { 56 } else { 30 })), None);
    p.text(CAPTION, r, &text, &if d.open { stage::over(&shade(1.)).to_string() } else { shade(0.9) }, CENTER);
    p.hit(r, set(if d.open { Action::Close } else { Action::Open }));
    w + p.px(10)
}

/// The key and the heart of the playing song in the bar, ending at the right of `r`. Returns how wide they are.
pub(super) unsafe fn in_bar(p: &mut Pane, snap: &KernelSnapshot, r: RECT) -> i32 {
    let Some(t) = &snap.playback.current_track else { return 0 };
    let (th, side) = (p.th, p.px(28));
    let top = (r.top + r.bottom - side) / 2;
    let mut left = r.right - p.px(6) - side;
    let kept = t.liked || snap.playback.kept_in.iter().any(|id| id != "native:default");
    p.icon(rc(left, top, side, side), if kept { AppleIcon::HeartFull } else { AppleIcon::Heart }, kept, HitAction::Later(PostAction::Collect));
    let d = &snap.song_key;
    if d.enabled && r.right - r.left > p.px(210) {
        let now = d.at(snap.playback.position_ms).map(|i| d.segments[i].name.split(' ').next().unwrap_or_default());
        let text = now.unwrap_or(if d.busy { "识别中" } else { "调性" });
        let w = language::width(p.dc, p.st.fonts[CAPTION], text) + p.px(16);
        let b = rc(left - w - p.px(3), top + p.px(4), w, p.px(20));
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&b, x, y));
        let quiet = p.hairline();
        p.fill(b, 10, Some(if now.is_some() { argb(&th.accent, if hover { 64 } else { 36 }) } else { quiet }), None);
        p.text(CAPTION, b, text, if now.is_some() { &th.accent } else { &th.text_muted }, CENTER);
        p.hit(b, HitAction::OpenDropdown(ActivePopover::Key, b));
        left = b.left;
    }
    if snap.video.ready && snap.video.available && r.right - r.left > p.px(270) {
        let w = language::width(p.dc, p.st.fonts[CAPTION], "视频") + p.px(16);
        let b = rc(left - w - p.px(5), top + p.px(4), w, p.px(20));
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&b, x, y));
        let quiet = p.hairline();
        p.fill(b, 10, Some(if snap.video.on { argb(&th.accent, if hover { 64 } else { 36 }) } else { quiet }), None);
        p.text(CAPTION, b, "视频", if snap.video.on { &th.accent } else { &th.text_muted }, CENTER);
        p.hit(b, HitAction::Later(PostAction::Film));
        left = b.left;
    }
    r.right - left
}

/// Colours of the panel: on the dark page of the lyrics, or in a card of the theme.
pub(super) struct Look<'a> {
    pub shade: &'a dyn Fn(f32) -> String,
    /// The card, with its accent and what is written on that.
    pub card: Option<(&'a str, &'a str, bool)>,
}
unsafe fn chip(p: &mut Pane, r: RECT, label: &str, on: bool, look: &Look, action: HitAction) {
    let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
    let (fill, ink) = match look.card {
        None => (argb(&(look.shade)(1.), if on { 230 } else if hover { 56 } else { 30 }), if on { stage::over(&(look.shade)(1.)).to_string() } else { (look.shade)(0.95) }),
        Some((accent, ink, _)) if on => (argb(accent, 255), ink.to_string()),
        Some((_, _, dark)) => {
            let base = if dark { 255 } else { 0 };
            (argb_rgb(base, base, base, if hover { 40 } else { 20 }), (look.shade)(0.95))
        }
    };
    p.fill(r, 13, Some(fill), None);
    p.text(CAPTION, r, label, &ink, CENTER);
    p.hit(r, action);
}
/// Chips one after another, on more lines if they need them. Returns the lower edge.
unsafe fn chips(p: &mut Pane, view: RECT, top: i32, look: &Look, all: Vec<(String, bool, HitAction)>) -> i32 {
    let (mut x, mut y) = (view.left, top);
    for (label, on, action) in all {
        let w = language::width(p.dc, p.st.fonts[CAPTION], &label) + p.px(24);
        if x > view.left && x + w > view.right {
            x = view.left;
            y += p.px(34);
        }
        chip(p, rc(x, y, w, p.px(26)), &label, on, look, action);
        x += w + p.px(8);
    }
    y + p.px(26)
}

pub(super) unsafe fn render(p: &mut Pane, snap: &KernelSnapshot, view: RECT, look: &Look) {
    let d = &snap.song_key;
    let (strong, soft) = ((look.shade)(0.95), (look.shade)(0.62));
    let outer = std::mem::replace(&mut p.area, view);
    let width = p.width();
    p.text(HEADING, rc(view.left, view.top, width, p.px(30)), "歌曲调性", &strong, LEFT);
    let shut = rc(view.right - p.px(52), view.top, p.px(52), p.px(30));
    p.text(CAPTION, shut, "完成", &soft, RIGHT);
    p.hit(shut, if look.card.is_some() { HitAction::ClosePopover } else { set(Action::Close) });

    p.area.top = view.top + p.px(42);
    let mut y = p.scroll(p.px(584) + d.segments.len() as i32 / 4 * p.px(34));
    let at = snap.playback.position_ms;
    let now = d.at(at);
    let (name, about) = match now.map(|i| &d.segments[i]) {
        Some(s) => {
            let origin = match d.origin.as_str() {
                "user" => "手动设置".into(),
                "library" => "来自内置曲库".into(),
                _ => format!("自动识别 · 可信度 {}%", s.sure),
            };
            let shift = if d.shift != 0 { format!(" · 变调 {:+}", d.shift) } else { String::new() };
            (s.name.clone(), format!("{} · {origin}{shift}", s.camelot))
        }
        None if d.busy => ("正在识别…".into(), "整首歌听完只要几秒".into()),
        None if !d.error.is_empty() => ("没有结果".into(), d.error.clone()),
        None => ("等待歌曲缓冲完".into(), "不等识别也可以在下面手动设置".into()),
    };
    p.text(TITLE, rc(view.left, y, width, p.px(40)), &name, &strong, LEFT);
    p.text(CAPTION, rc(view.left, y + p.px(42), width, p.px(22)), &about, &soft, LEFT);
    y += p.px(78);

    let hand = d.own && !d.auto;
    let which = [("自动识别", false), ("手动设置", true)].map(|(name, own)| (name.into(), own == hand, set(Action::Use { own })));
    y = chips(p, view, y, look, which.into()) + p.px(8);
    let kept = match (hand, d.own) {
        (true, _) if d.hand_over => "已记住，以后播放这首歌都用你设置的调，Auto-Tune 也用它",
        (true, _) => "已记住，以后播放这首歌都用你设置的调",
        (_, true) => "这首歌现在用自动识别的结果，你设置的调还留着",
        _ => "改过的调会记住，以后播放这首歌都用它",
    };
    p.text(CAPTION, rc(view.left, y, width, p.px(22)), kept, &soft, LEFT);
    y += p.px(34);
    let modes = [("整首统一", true), ("分段设置", false)].map(|(name, on)| (name.into(), d.whole == on, set(Action::Whole { on })));
    y = chips(p, view, y, look, modes.into()) + p.px(if d.whole { 8 } else { 14 });
    if d.whole {
        p.text(CAPTION, rc(view.left, y, width, p.px(22)), "整首歌用同一个调，Auto-Tune 中途不会换调", &soft, LEFT);
        y += p.px(38);
    }
    let mut parts: Vec<_> = d.segments.iter().enumerate().map(|(i, s)| (format!("{}  {}", time(s.at_ms), s.name.trim_end_matches([' ', '大', '小', '调'])), i == d.selected, set(Action::Select { index: i }))).collect();
    if d.whole {
        parts.clear();
    } else if now.is_none_or(|i| d.segments[i].at_ms / 1000 != at / 1000) {
        parts.push((format!("+ 从 {} 分段", time(at)), false, set(Action::Split { at_ms: None })));
    }
    if !parts.is_empty() {
        y = chips(p, view, y, look, parts) + p.px(20);
    }
    let picked = d.segments.get(d.selected);
    if d.segments.len() > 1 {
        let mut all = vec![("删除这一段".into(), false, set(Action::Remove { index: d.selected }))];
        if d.selected > 0 {
            for (name, by) in [("提前 1 秒", -1000i64), ("延后 1 秒", 1000)] {
                all.push((name.into(), false, set(Action::Move { at_ms: picked.map_or(0, |s| s.at_ms).saturating_add_signed(by) })));
            }
        }
        y = chips(p, view, y - p.px(10), look, all) + p.px(20);
    }

    p.text(CAPTION, rc(view.left, y, width, p.px(20)), if hand { "我的调：点一个音名，再选大调或小调" } else { "改成手动：点一个音名，再选大调或小调" }, &strong, LEFT);
    y += p.px(26);
    // The notes of the recording, six in a row, then major and minor.
    let (note, minor) = picked.map_or((None, false), |s| (Some(s.note), s.minor));
    let (gap, high) = (p.px(8), p.px(32));
    let cell = (width.min(p.px(460)) - gap * 5) / 6;
    for (i, name) in NOTES.iter().enumerate() {
        let r = rc(view.left + (cell + gap) * (i as i32 % 6), y + (high + gap) * (i as i32 / 6), cell, high);
        chip(p, r, name, note == Some(i as u8), look, set(Action::Note { note: i as u8, minor }));
    }
    y += (high + gap) * 2;
    let half = cell * 3 + gap * 2;
    for (i, name) in ["大调", "小调"].into_iter().enumerate() {
        let r = rc(view.left + (half + gap) * i as i32, y, half, high);
        chip(p, r, name, note.is_some() && minor == (i == 1), look, set(Action::Note { note: note.unwrap_or(0), minor: i == 1 }));
    }
    y += high + p.px(16);
    let mut all = Vec::new();
    if !hand {
        all.push(("重新识别".into(), false, set(Action::Listen)));
    }
    if d.own {
        all.push(("删除我设置的".into(), false, set(Action::Restore)));
    }
    y = chips(p, view, y, look, all) + p.px(24);

    let row = rc(view.left, y, width.min(p.px(460)), p.px(44));
    p.text(BODY, RECT { bottom: row.top + p.px(24), ..row }, "同步给 Auto-Tune", &strong, LEFT);
    p.text(CAPTION, RECT { top: row.top + p.px(24), ..row }, "播放时把调性告诉机架里的 Auto-Tune", &soft, LEFT);
    p.switch(row.right - p.px(38), row.top + p.px(4), d.hand_over, set(Action::Set { hand_over: Some(!d.hand_over), retune: None }));
    y = row.bottom + p.px(12);
    if d.hand_over {
        let note = if d.retune_to.is_empty() { "没有 MIDI 输出，修音速度要在 Auto-Tune 里调".into() } else { format!("修音速度 {}（0 最硬）· MIDI 控制器 14 · {}", d.retune, d.retune_to) };
        p.text(CAPTION, rc(view.left, y, width, p.px(22)), &note, &soft, LEFT);
        if !d.retune_to.is_empty() {
            p.slider(rc(view.left, y + p.px(26), row.right - row.left, p.px(28)), d.retune as f32 / 100., 0., slide::Slide::Retune);
        }
    }
    p.end_scroll();
    p.area = outer;
}

/// Opens it from anywhere, on the page of the lyrics.
pub(super) unsafe fn open(h: HWND) {
    STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
        if st.page != "lyrics" {
            st.prev_page = std::mem::replace(&mut st.page, "lyrics".into());
        }
        st.scroll_y = 0;
    });
    tray::run(h, command(Action::Open));
    InvalidateRect(h, null(), 0);
}

/// The panel as a card at the button in the bar.
pub(super) unsafe fn card(p: &mut Pane, snap: &KernelSnapshot, above: bool) {
    if !snap.song_key.enabled || snap.playback.current_track.is_none() {
        p.st.popover = ActivePopover::None;
        return;
    }
    let (th, all, from) = (p.th, p.area, p.st.popover_anchor);
    // A click beside it puts it away and does nothing else.
    p.hit(all, HitAction::ClosePopover);
    let (gap, wide) = (p.px(8), p.px(400));
    let room = if above { from.top - all.top } else { all.bottom - from.bottom } - gap * 2;
    let r = rc(((from.left + from.right - wide) / 2).clamp(all.left + gap, (all.right - wide - gap).max(all.left + gap)), 0, wide, room.min(p.px(if snap.song_key.whole { 520 } else { 600 })));
    let high = r.bottom;
    let r = RECT { top: if above { from.top - gap - high } else { from.bottom + gap }, bottom: if above { from.top - gap } else { from.bottom + gap + high }, ..r };
    p.st.screen.holes.push(r);
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, p.px(14) as f32, th.dark);
        let rim = p.hairline();
        gp_round_rect(p.g, r, p.px(14) as f32, Some(argb(&th.bg_surface, 255)), Some(rim));
    }
    p.hit(r, HitAction::Nothing);
    let view = RECT { left: r.left + p.px(20), top: r.top + p.px(12), right: r.right - p.px(20), bottom: r.bottom - p.px(10) };
    let page = std::mem::replace(&mut p.st.scroll_y, p.st.key_scroll);
    let shade = |level: f32| if level > 0.7 { th.text_primary.clone() } else { th.text_muted.clone() };
    p.st.scrolls = slide::Scrolled::Key;
    render(p, snap, view, &Look { shade: &shade, card: Some((&th.accent, &th.accent_text, th.dark)) });
    p.st.scrolls = slide::Scrolled::Page;
    p.st.key_scroll = std::mem::replace(&mut p.st.scroll_y, page);
}
