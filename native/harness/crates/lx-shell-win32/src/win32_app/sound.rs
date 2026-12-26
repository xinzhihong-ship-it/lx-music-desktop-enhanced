//! Sound effects page: equalizer, rooms, surround and pitch.
use super::kit::*;
use super::slide::Slide;
use super::*;
use lx_contract::{SoundAction};

fn act(action: SoundAction) -> HitAction {
    HitAction::Run(KernelCommand::Sound { action })
}

/// Round buttons that wrap. Returns the height they take; draws nothing before `y` is known.
unsafe fn chips(p: &mut Pane, r: RECT, items: &[(String, bool, HitAction)], draw: bool) -> i32 {
    let (gap, row) = (p.px(8), p.px(34));
    let (mut x, mut y) = (r.left, r.top);
    for (label, on, action) in items {
        let w = p.chip_width(label);
        if x > r.left && x + w > r.right {
            (x, y) = (r.left, y + row);
        }
        if draw {
            p.chip(x, y, label, *on, action.clone());
        }
        x += w + gap;
    }
    y + p.px(26) - r.top
}

pub(super) fn hertz(hz: u16) -> String {
    if hz < 1000 { hz.to_string() } else { format!("{}k", hz / 1000) }
}

/// Name, slider and value in one row.
unsafe fn row(p: &mut Pane, r: RECT, name: &str, value: &str, at: f32, middle: f32, kind: Slide) {
    if own::hidden(name) {
        return;
    }
    let th = p.th;
    let mid = |p: &Pane, x: i32, w: i32| rc(x, r.top, p.px(w), r.bottom - r.top);
    let label = mid(p, r.left, 72);
    p.text(SMALL, label, name, &th.text_secondary, LEFT);
    let number = mid(p, r.right - p.px(64), 64);
    p.text(SMALL, number, value, &th.text_primary, RIGHT);
    let track = RECT { left: r.left + p.px(84), right: r.right - p.px(76), ..r };
    p.slider(track, at, middle, kind);
}

unsafe fn title(p: &mut Pane, r: RECT, text: &str, note: &str) {
    let th = p.th;
    let x = r.left + p.px(18);
    let head = rc(x, r.top + p.px(14), p.px(160), p.px(26));
    p.text(HEADING, head, text, &th.text_primary, LEFT);
    let w = language::width(p.dc, p.st.fonts[HEADING], text) + p.px(12);
    let sub = RECT { left: x + w, top: head.top + p.px(2), right: r.right - p.px(200), bottom: head.bottom };
    p.text(CAPTION, sub, note, &th.text_muted, LEFT);
}

/// Small buttons at the right of a title, the last one first.
unsafe fn corner(p: &mut Pane, r: RECT, items: Vec<(&str, HitAction)>) {
    let mut x = r.right - p.px(14);
    for (label, action) in items {
        let w = p.chip_width(label);
        x -= w;
        p.button(rc(x, r.top + p.px(14), w, p.px(26)), label, Tone::Quiet, Some(action));
    }
}

unsafe fn off(p: &mut Pane, r: RECT, name: &str, id: &str) {
    p.card(r);
    title(p, r, name, "插件已停用");
    let b = rc(r.right - p.px(108), r.top + p.px(14), p.px(92), p.px(28));
    p.button(b, "启用插件", Tone::Soft, Some(HitAction::TogglePlugin(id.into())));
}

pub(super) unsafe fn render(p: &mut Pane, snap: &KernelSnapshot) {
    let sound = &snap.sound;
    let (eq, rooms) = (&sound.equalizer, &sound.rooms);
    let (pad, gap) = (p.px(18), p.px(14));
    let inner = |p: &Pane, top: i32| rc(p.area.left + pad, top, p.width() - pad * 2, 0);

    let curves: Vec<_> = eq.curves.iter().map(|c| (c.name.clone(), c.id == eq.curve, act(SoundAction::Curve { id: c.id.clone() }))).collect();
    let mut places = vec![("关".to_string(), rooms.active.is_empty(), act(SoundAction::Room { id: String::new() }))];
    places.extend(rooms.list.iter().map(|r| (r.name.clone(), r.id == rooms.active, act(SoundAction::Room { id: r.id.clone() }))));

    let closed = p.px(54);
    let at = inner(p, 0);
    let curves_h = chips(p, at, &curves, false);
    let places_h = chips(p, at, &places, false);
    let eq_h = if eq.enabled { p.px(52 + 14 + 208) + curves_h } else { closed };
    let levels = !rooms.active.is_empty();
    let rooms_h = if rooms.enabled { p.px(52 + 18) + places_h + if levels { p.px(74) } else { 0 } } else { closed };
    let wide = p.width() >= p.px(720);
    let pair_h = p.px(134);
    let half = if wide { (p.width() - gap) / 2 } else { p.width() };
    let notice = if sound.engine == "all" { 0 } else { p.px(36) };
    let total = notice + eq_h + gap + rooms_h + gap + if wide { pair_h } else { pair_h * 2 + gap } + if snap.song_key.enabled { p.px(66) + gap } else { 0 } + p.px(20);
    let mut y = p.scroll(total);
    let th = p.th;
    let (left, w) = (p.area.left, p.width());

    if notice > 0 {
        let r = rc(left, y, w, p.px(26));
        let text = if sound.engine == "equalizer" { "当前是 MPV 引擎，只有均衡器和保持原调生效。其余音效需要 Rust 原生引擎。" } else { "当前引擎不经过这些音效，请切换到 Rust 原生引擎。" };
        p.text(CAPTION, r, text, &th.accent, LEFT);
        y += notice;
    }

    let card = rc(left, y, w, eq_h);
    if own::hidden("均衡器") {
        // Neither its controls nor the card.
    } else if eq.enabled {
        p.card(card);
        title(p, card, "均衡器", "");
        let mut buttons = vec![];
        if eq.curve != "flat" {
            buttons.push(("重置", act(SoundAction::Curve { id: "flat".into() })));
        }
        if eq.curve.is_empty() {
            buttons.push(("存为预设", HitAction::Later(PostAction::SaveSound(false))));
        } else if let Some(own) = eq.curve.strip_prefix("own:") {
            let ask = kit::Confirm { title: "删除预设", text: format!("删除均衡器预设「{own}」？"), button: "删除", command: KernelCommand::Sound { action: SoundAction::RemoveCurve { id: eq.curve.clone() } } };
            buttons.push(("删除预设", HitAction::Later(PostAction::Confirm(Box::new(ask)))));
        }
        corner(p, card, buttons);
        let r = inner(p, y + p.px(52));
        chips(p, r, &curves, true);
        let top = r.top + curves_h + p.px(14);
        let cell = (w - pad * 2) / 10;
        for (i, (hz, gain)) in eq.hz.iter().zip(eq.bands).enumerate() {
            let x = left + pad + i as i32 * cell;
            let value = if gain > 0 { format!("+{gain}") } else { gain.to_string() };
            let r = rc(x, top, cell, p.px(20));
            p.text(CAPTION, r, &value, if gain == 0 { &th.text_muted } else { &th.accent }, CENTER);
            let track = rc(x + cell / 2 - p.px(14), top + p.px(30), p.px(28), p.px(126));
            p.slider(track, (gain as f32 + 15.) / 30., 0.5, Slide::Band(i));
            let r = rc(x, top + p.px(166), cell, p.px(20));
            p.text(CAPTION, r, &hertz(*hz), &th.text_muted, CENTER);
        }
    } else {
        off(p, card, "均衡器", "dsp.equalizer");
    }
    y += eq_h + gap;

    let card = rc(left, y, w, rooms_h);
    if own::hidden("环境混响") {
        // Neither its controls nor the card.
    } else if rooms.enabled {
        p.card(card);
        title(p, card, "环境混响", "");
        let mut buttons = vec![];
        if levels && rooms.changed {
            buttons.push(("还原", act(SoundAction::Room { id: rooms.active.clone() })));
            buttons.push(("存为预设", HitAction::Later(PostAction::SaveSound(true))));
        } else if let Some(own) = rooms.active.strip_prefix("own:") {
            let ask = kit::Confirm { title: "删除预设", text: format!("删除混响预设「{own}」？"), button: "删除", command: KernelCommand::Sound { action: SoundAction::RemoveRoom { id: rooms.active.clone() } } };
            buttons.push(("删除预设", HitAction::Later(PostAction::Confirm(Box::new(ask)))));
        }
        corner(p, card, buttons);
        let r = inner(p, y + p.px(52));
        chips(p, r, &places, true);
        if levels {
            let top = r.top + places_h + p.px(16);
            let r = rc(left + pad, top, w - pad * 2, p.px(26));
            row(p, r, "原声音量", &format!("{}%", rooms.dry), rooms.dry as f32 / 500., 0., Slide::Dry);
            let r = rc(left + pad, top + p.px(32), w - pad * 2, p.px(26));
            row(p, r, "环境音量", &format!("{}%", rooms.wet), rooms.wet as f32 / 500., 0., Slide::Wet);
        }
    } else {
        off(p, card, "环境混响", "dsp.rooms");
    }
    y += rooms_h + gap;

    let around = &sound.surround;
    let card = rc(left, y, half, pair_h);
    if own::hidden("3D 环绕") {
        // Neither its controls nor the card.
    } else if around.enabled {
        p.card(card);
        title(p, card, "3D 环绕", "建议佩戴耳机");
        p.switch(card.right - p.px(56), card.top + p.px(16), around.on, act(SoundAction::Surround { on: Some(!around.on), distance: None, turn: None }));
        let r = rc(left + pad, y + p.px(54), half - pad * 2, p.px(28));
        row(p, r, "环绕一圈", &format!("{} 秒", around.turn), (around.turn as f32 - 1.) / 35., 0., Slide::Turn);
        let r = rc(left + pad, y + p.px(88), half - pad * 2, p.px(28));
        row(p, r, "声音距离", &format!("{:.1} 米", around.distance as f32 / 10.), (around.distance as f32 - 1.) / 29., 0., Slide::Distance);
    } else {
        off(p, card, "3D 环绕", "dsp.surround");
    }
    let pitch = &sound.pitch;
    let card = if wide { rc(left + half + gap, y, half, pair_h) } else { rc(left, y + pair_h + gap, half, pair_h) };
    if own::hidden("升降调") {
        // Neither its controls nor the card.
    } else if pitch.enabled {
        p.card(card);
        title(p, card, "升降调", "");
        if pitch.percent != 100 {
            corner(p, card, vec![("重置", act(SoundAction::Pitch { percent: Some(100), keep: None }))]);
        }
        let r = rc(card.left + pad, card.top + p.px(54), half - pad * 2, p.px(28));
        let half_tones = 12. * (pitch.percent as f32 / 100.).log2();
        let value = if pitch.percent == 100 { "原调".into() } else { format!("{half_tones:+.1} 半音") };
        row(p, r, "音调", &value, (pitch.percent as f32 - 50.) / 100., 0.5, Slide::Pitch);
        let r = rc(card.left + pad, card.top + p.px(88), half - pad * 2 - p.px(50), p.px(28));
        p.text(SMALL, r, "倍速播放时保持原调", &th.text_secondary, LEFT);
        if !own::hidden("倍速播放时保持原调") {
            p.switch(card.right - p.px(56), r.top + p.px(3), pitch.keep, act(SoundAction::Pitch { percent: None, keep: Some(!pitch.keep) }));
        }
    } else {
        off(p, card, "升降调", "dsp.pitch");
    }
    if snap.song_key.enabled && !own::hidden("歌曲调性") {
        let (d, playing) = (&snap.song_key, snap.playback.current_track.is_some());
        let r = rc(left, card.bottom + gap, w, p.px(66));
        p.card(r);
        let name = d.at(snap.playback.position_ms).map_or(if d.busy { "正在识别…" } else { "" }, |i| &d.segments[i].name);
        title(p, r, "歌曲调性", name);
        let note = if !playing { "播放歌曲后自动识别，也可以手动设置" } else if d.own && !d.auto { "手动设置" } else { "自动识别。不准的话可以手动改，改过的会记住" };
        p.text(CAPTION, rc(r.left + pad, r.top + p.px(38), w - p.px(150), p.px(20)), note, &th.text_muted, LEFT);
        if playing {
            let (label, high) = ("手动设置…", p.px(28));
            let wide = p.chip_width(label);
            let x = r.right - pad - wide;
            p.button(rc(x, r.top + (r.bottom - r.top - high) / 2, wide, high), label, Tone::Soft, Some(HitAction::Later(PostAction::Key)));
        }
    }
    p.end_scroll();
}

/// Asks for the name of a new preset of the equalizer or of a room.
pub(super) unsafe fn save(h: HWND, room: bool) {
    if let Some(name) = form::ask(h, "新预设的名称", "") {
        let action = if room { SoundAction::SaveRoom { name } } else { SoundAction::SaveCurve { name } };
        tray::run(h, KernelCommand::Sound { action });
    }
}

/// Quick choice from the bar above the pages.
pub(super) unsafe fn menu(h: HWND, room: bool) {
    let Some(kernel) = tray::kernel() else { return };
    let sound = kernel.lock().unwrap().snapshot("Win32").sound;
    let mark = |on: bool, name: &str| if on { format!("✓  {name}") } else { format!("     {name}") };
    let (mut labels, mut actions) = (vec![], vec![]);
    if room {
        labels.push(mark(sound.rooms.active.is_empty(), "关"));
        actions.push(SoundAction::Room { id: String::new() });
        for r in sound.rooms.list.iter() {
            labels.push(mark(r.id == sound.rooms.active, &r.name));
            actions.push(SoundAction::Room { id: r.id.clone() });
        }
    } else {
        for c in sound.equalizer.curves.iter() {
            labels.push(mark(c.id == sound.equalizer.curve, &c.name));
            actions.push(SoundAction::Curve { id: c.id.clone() });
        }
    }
    if let Some(action) = tray::menu(h, &labels).checked_sub(1).and_then(|i| actions.into_iter().nth(i)) {
        tray::run(h, KernelCommand::Sound { action });
    }
}
