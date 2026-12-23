//! Effects page. The VST3 rack is here, the built-in effects are in `sound.rs`.
use super::kit::*;
use super::*;
use lx_contract::{EffectAction, EffectsDto};
use windows_sys::Win32::UI::Input::{Ime::*, KeyboardAndMouse::{GetKeyState, SetFocus}};

fn act(action: EffectAction) -> HitAction {
    HitAction::Run(KernelCommand::Vst3 { action })
}

// The search field is part of the page, so it takes its letters from the window itself.
fn typing(h: HWND, change: impl FnOnce(&mut UiState) -> bool) -> bool {
    let done = STATE.with(|c| c.try_borrow_mut().ok().and_then(|mut st| {
        let st = st.as_mut().filter(|st| st.effect_typing && st.effects_vst && st.page == "effects")?;
        Some(change(st))
    }));
    if done == Some(true) {
        unsafe { InvalidateRect(h, null(), 0) };
    }
    done == Some(true)
}
pub(super) unsafe fn look_for(h: HWND, clear: bool) {
    SetFocus(h);
    STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
        st.effect_typing = true;
        if clear {
            st.effect_filter.clear();
        }
    });
    InvalidateRect(h, null(), 0);
}
pub(super) fn stop(h: HWND) {
    typing(h, |st| std::mem::take(&mut st.effect_typing));
}
/// Whether the key belongs to the field. Shortcuts with Ctrl and the function keys go on working.
pub(super) unsafe fn key(h: HWND, vk: u16) -> bool {
    let held = GetKeyState(0x11) < 0 || GetKeyState(0x12) < 0 || (0x70..0x88).contains(&vk);
    typing(h, |st| {
        if vk == VK_ESCAPE {
            st.effect_typing = !st.effect_filter.is_empty();
            st.effect_filter.clear();
        }
        !held
    })
}
pub(super) fn typed(h: HWND, unit: u32) -> bool {
    typing(h, |st| {
        match char::from_u32(unit) {
            Some('\u{8}') => _ = st.effect_filter.pop(),
            // Ctrl with the key that takes one letter away.
            Some('\u{7f}') => st.effect_filter.clear(),
            Some(c) if !c.is_control() && st.effect_filter.chars().count() < 60 => st.effect_filter.push(c),
            _ => {}
        }
        true
    })
}
/// Letters of an input method appear in the field, not in the corner of the window.
pub(super) unsafe fn compose(h: HWND) {
    typing(h, |st| {
        if let Some(hit) = st.hits.iter().rfind(|hit| matches!(hit.action, HitAction::FilterEffects(false))) {
            let ime = ImmGetContext(h);
            let at = POINT { x: hit.rect.left + s(10, st.dpi), y: hit.rect.top + s(5, st.dpi) };
            ImmSetCompositionWindow(ime, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: at, rcArea: hit.rect });
            ImmReleaseContext(h, ime);
        }
        false
    });
}

fn status(fx: &EffectsDto) -> String {
    if !fx.supported {
        "当前引擎不经过效果链，请切换到 Rust 原生引擎".into()
    } else if fx.loading {
        "正在加载效果链…".into()
    } else if fx.active {
        format!("运行中  ·  {:.1} kHz  ·  延迟 {:.1} ms，歌词已自动对齐", fx.sample_rate as f32 / 1000., fx.latency_ms)
    } else if fx.slots.iter().any(|s| s.enabled) {
        "播放歌曲后自动加载".into()
    } else {
        "效果链为空，音频直通".into()
    }
}

impl Pane<'_> {
    unsafe fn find(&mut self, r: RECT) {
        let (th, on) = (self.th, self.st.effect_typing);
        let line = if on { argb(&th.accent, 255) } else { self.hairline() };
        self.fill(r, 8, Some(argb(&th.bg_surface, 255)), Some(line));
        self.hit(r, HitAction::FilterEffects(false));
        let mut inner = rc(r.left + self.px(10), r.top, r.right - r.left - self.px(36), r.bottom - r.top);
        let mut shown = self.st.effect_filter.clone();
        if shown.is_empty() {
            if !on {
                return self.text(CAPTION, inner, "搜索名称、缩写、厂商或类型", &th.text_muted, LEFT);
            }
        } else {
            // The end stays in sight, that is where the letters come.
            while language::width(self.dc, self.st.fonts[CAPTION], &shown) > inner.right - inner.left {
                shown.remove(0);
            }
            self.plain(CAPTION, inner, &shown, &th.text_primary, LEFT);
            let close = rc(r.right - self.px(26), r.top, self.px(26), r.bottom - r.top);
            self.plain(CAPTION, close, "×", &th.text_muted, CENTER);
            self.hit(close, HitAction::FilterEffects(true));
        }
        if on {
            inner.left += language::width(self.dc, self.st.fonts[CAPTION], &shown) + self.px(1);
            self.fill(rc(inner.left, r.top + self.px(6), self.px(1).max(1), r.bottom - r.top - self.px(12)), 0, Some(argb(&th.accent, 255)), None);
        }
    }
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let fx = &snap.effects;
    let th = p.th;
    let head = p.header("音效", "");
    let tabs = [("内置音效".to_string(), !p.st.effects_vst, HitAction::EffectsTab(false)), ("VST3 效果链".to_string(), p.st.effects_vst, HitAction::EffectsTab(true))];
    let x = p.after(&head, "音效");
    p.segments(x, head.top + p.px(2), &tabs);
    let h = p.px(28);
    let mut x = head.right;
    if !p.st.effects_vst {
        let r = rc(x - p.px(92), head.top + p.px(3), p.px(92), h);
        p.button(r, "恢复原声", Tone::Plain, Some(HitAction::Run(KernelCommand::Sound { action: lx_contract::SoundAction::Reset })));
        sound::render(&mut p, &snap.sound);
        return;
    }
    if fx.enabled {
        let mut top = |p: &mut Pane, w: i32, label: &str, tone, action| {
            x -= p.px(w);
            let r = rc(x, head.top + p.px(3), p.px(w), h);
            p.button(r, label, tone, action);
            x -= p.px(8);
        };
        let busy = fx.scanning.is_some();
        top(&mut p, 92, if busy { "扫描中…" } else { "扫描插件" }, Tone::Primary, (!busy).then(|| act(EffectAction::Scan { full: false })));
        top(&mut p, 104, "添加文件夹", Tone::Plain, Some(HitAction::PickEffectFolder));
    }

    let filter = p.st.effect_filter.trim().to_owned();
    let mut listed: Vec<_> = fx.plugins.iter().filter(|e| e.error.is_empty()).filter_map(|e| Some((lx_contract::fuzzy(&filter, &e.name, &e.vendor, &e.category)?, e))).collect();
    // The best first, the others as they were.
    listed.sort_by_key(|(n, _)| *n);
    let listed: Vec<_> = listed.into_iter().map(|(_, e)| e).collect();
    let failed = fx.plugins.iter().filter(|e| !e.error.is_empty()).count();
    let columns = if p.width() >= p.px(760) { 3 } else { 2 };
    let rows = (listed.len() as i32 + columns - 1) / columns;
    let row_h = p.px(56);
    let chain_h = p.px(16) + fx.slots.len().max(1) as i32 * row_h;
    let content = p.px(28 + 30) + chain_h + p.px(26 + 40) + rows * p.px(64) + fx.folders.len() as i32 * p.px(32) + p.px(60);
    let mut y = p.scroll(content);
    let (left, w) = (p.area.left, p.width());

    if !fx.enabled {
        let r = rc(left, y, w, p.px(64));
        p.card(r);
        let text = rc(r.left + p.px(16), r.top, w - p.px(160), p.px(64));
        p.text(SMALL, text, "VST3 效果器机架已停用", &th.text_secondary, LEFT);
        let b = rc(r.right - p.px(108), r.top + p.px(18), p.px(92), h);
        p.button(b, "启用插件", Tone::Primary, Some(HitAction::TogglePlugin("dsp.vst3-bridge".into())));
        p.end_scroll();
        return;
    }

    let title = rc(left, y, p.px(120), p.px(24));
    p.text(HEADING, title, "效果链", &th.text_primary, LEFT);
    let (note, color) = match &fx.error {
        Some(e) => (e.clone(), &th.accent),
        None => (status(fx), &th.text_muted),
    };
    let r = rc(left + p.px(84), y + p.px(2), w - p.px(84), p.px(22));
    p.text(CAPTION, r, &note, color, LEFT);
    y += p.px(30);

    let card = rc(left, y, w, chain_h);
    p.card(card);
    if fx.slots.is_empty() {
        let hint = if fx.plugins.is_empty() {
            "先扫描本机的 VST3 插件，再从下方添加。音频按从上到下的顺序处理。"
        } else {
            "从下方列表添加效果器。音频按从上到下的顺序处理。"
        };
        p.text(SMALL, card, hint, &th.text_muted, CENTER);
    }
    for (i, slot) in fx.slots.iter().enumerate() {
        let r = rc(left, y + p.px(8) + i as i32 * row_h, w, row_h);
        if !p.visible(&r) {
            continue;
        }
        if i > 0 {
            let line = p.hairline();
            p.fill(rc(r.left + p.px(68), r.top, w - p.px(84), 1), 0, Some(line), None);
        }
        let toggle = act(EffectAction::Enable { id: slot.id.clone(), enabled: !slot.enabled });
        p.switch(r.left + p.px(16), r.top + p.px(17), slot.enabled, toggle);
        let name_w = w - p.px(68 + 330);
        let name = rc(r.left + p.px(68), r.top + p.px(8), name_w, p.px(22));
        p.text(BODY, name, &slot.name, if slot.enabled { &th.text_primary } else { &th.text_muted }, LEFT);
        let mut detail = slot.vendor.clone();
        if slot.latency_ms >= 0.5 {
            detail += &format!("  ·  延迟 {:.1} ms", slot.latency_ms);
        }
        let sub = rc(name.left, r.top + p.px(30), name_w, p.px(18));
        p.text(CAPTION, sub, detail.trim_start_matches("  ·  "), &th.text_muted, LEFT);
        let mut bx = r.right - p.px(12);
        let by = r.top + p.px(14);
        let mut place = |p: &mut Pane, width: i32, label: &str, tone, action| {
            bx -= p.px(width);
            p.button(rc(bx, by, p.px(width), h), label, tone, action);
            bx -= p.px(6);
        };
        let id = || slot.id.clone();
        place(&mut p, 54, "移除", Tone::Quiet, Some(act(EffectAction::Remove { id: id() })));
        place(&mut p, 54, "下移", Tone::Plain, (i + 1 < fx.slots.len()).then(|| act(EffectAction::Move { id: id(), delta: 1 })));
        place(&mut p, 54, "上移", Tone::Plain, (i > 0).then(|| act(EffectAction::Move { id: id(), delta: -1 })));
        place(&mut p, 86, "打开界面", Tone::Soft, slot.enabled.then(|| act(EffectAction::Editor { id: id(), open: true })));
    }
    y += chain_h + p.px(26);

    let title = rc(left, y, p.px(200), p.px(26));
    p.text(HEADING, title, "可用插件", &th.text_primary, LEFT);
    let note = match &fx.scanning {
        Some(text) => format!("正在扫描 {text}"),
        None if fx.plugins.is_empty() => "尚未扫描".into(),
        None if !filter.is_empty() && listed.is_empty() => "没有找到这样的插件".into(),
        None if !filter.is_empty() => format!("找到 {} 个插件", listed.len()),
        None if failed > 0 => format!("{} 个可用，{failed} 个无法加载", listed.len()),
        None => format!("{} 个可用", listed.len()),
    };
    let r = rc(left + p.px(100), y + p.px(2), (w - p.px(660)).max(p.px(90)), p.px(24));
    p.text(CAPTION, r, &note, &th.text_muted, LEFT);
    let find = rc(left + w - p.px(210), y, p.px(210), p.px(26));
    p.find(find);
    let mut bx = find.left - p.px(10);
    for frames in fx.buffer_options.iter().rev() {
        bx -= p.px(50);
        let r = rc(bx, y, p.px(46), p.px(26));
        let tone = if *frames == fx.buffer { Tone::Soft } else { Tone::Quiet };
        p.button(r, &frames.to_string(), tone, Some(act(EffectAction::Buffer { frames: *frames })));
    }
    let r = rc(bx - p.px(44), y, p.px(40), p.px(26));
    p.text(CAPTION, r, "缓冲", &th.text_muted, RIGHT);
    y += p.px(40);

    let gap = p.px(12);
    let cell = (w - gap * (columns - 1)) / columns;
    for (i, plugin) in listed.iter().enumerate() {
        let i = i as i32;
        let r = rc(left + i % columns * (cell + gap), y + i / columns * p.px(64), cell, p.px(54));
        if !p.visible(&r) {
            continue;
        }
        p.card(r);
        let tw = cell - p.px(86);
        let name = rc(r.left + p.px(14), r.top + p.px(7), tw, p.px(22));
        p.text(SMALL, name, &plugin.name, &th.text_primary, LEFT);
        let sub = rc(name.left, r.top + p.px(29), tw, p.px(18));
        p.text(CAPTION, sub, &plugin.vendor, &th.text_muted, LEFT);
        let b = rc(r.right - p.px(64), r.top + p.px(13), p.px(52), h);
        p.button(b, "添加", Tone::Soft, Some(act(EffectAction::Add { path: plugin.path.clone() })));
    }
    y += rows * p.px(64) + p.px(8);
    for folder in &fx.folders {
        let r = rc(left, y, w - p.px(70), h);
        p.text(CAPTION, r, folder, &th.text_secondary, LEFT);
        let b = rc(left + w - p.px(60), y, p.px(60), p.px(26));
        p.button(b, "移除", Tone::Quiet, Some(act(EffectAction::RemoveFolder { path: folder.clone() })));
        y += p.px(32);
    }
    p.end_scroll();
}
