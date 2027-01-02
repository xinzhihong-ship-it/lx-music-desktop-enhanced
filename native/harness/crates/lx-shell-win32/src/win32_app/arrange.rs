//! Moving the parts of the window with the mouse. While something is held the whole window is drawn as it
//! would be, and letting go keeps it. What was drawn where is remembered from the last picture.
use super::*;
use kit::{Pane, Tone, CAPTION, CENTER, LEFT};
use lx_contract::{LayoutAction, LayoutTokens};
use serde_json::{json, Value};
use tray::Item;

const BOLD: usize = 2;

/// What the mouse can take hold of.
#[derive(Clone, PartialEq)]
pub(super) enum Grip {
    Part(String),
    /// A section of the first page.
    Home(String),
    Nav(String),
    Side,
    /// The border of the sidebar.
    Edge,
    Bar,
    /// Keeps what lies below from being taken.
    Wall,
}
struct Held {
    grip: Grip,
    from: (i32, i32),
    at: (i32, i32),
    moved: bool,
    target: Option<LayoutAction>,
}
#[derive(Default)]
pub(super) struct Arrange {
    pub on: bool,
    held: Option<Held>,
    spots: Vec<(Grip, RECT)>,
    zones: Vec<(&'static str, RECT)>,
    window: (i32, i32),
    /// As it is kept, without what is being moved.
    layout: LayoutTokens,
    plugin: String,
    before: Vec<Value>,
    undoing: bool,
    /// The page to go back to.
    from: String,
}
fn value(layout: &LayoutTokens) -> Value {
    serde_json::to_value(layout).unwrap_or_default()
}
pub(super) fn command(action: LayoutAction) -> KernelCommand {
    KernelCommand::Layout { action }
}
fn set(layout: Value) -> LayoutAction {
    LayoutAction::Set { layout }
}
fn active(snap: &KernelSnapshot) -> Option<&lx_contract::PluginRecord> {
    snap.plugins.iter().find(|p| p.active && p.manifest.group.id() == "layout")
}

impl Arrange {
    pub fn spot(&mut self, grip: Grip, r: RECT) {
        if self.on {
            self.spots.push((grip, r));
        }
    }
    pub fn zone(&mut self, name: &'static str, r: RECT) {
        if self.on {
            self.zones.push((name, r));
        }
    }
    pub fn cancel(&mut self) -> bool {
        self.held.take().is_some()
    }
    fn under(&self, x: i32, y: i32) -> Option<&Grip> {
        self.spots.iter().rev().find(|s| pt_in(&s.1, x, y)).map(|s| &s.0).filter(|g| **g != Grip::Wall)
    }
    pub fn cursor(&self, x: i32, y: i32) -> Option<windows_sys::core::PCWSTR> {
        match self.under(x, y).filter(|_| self.on)? {
            Grip::Edge => Some(IDC_SIZEWE),
            _ => Some(IDC_SIZEALL),
        }
    }
}

pub(super) fn turn(st: &mut UiState, on: bool) {
    if st.arrange.on == on {
        return;
    }
    st.popover = ActivePopover::None;
    st.scroll_y = 0;
    if on {
        st.queue.toggle(false);
        st.arrange = Arrange { on, from: std::mem::replace(&mut st.page, "home".into()), ..Default::default() };
        st.prev_page = "home".into();
    } else {
        let from = std::mem::take(&mut st.arrange).from;
        if st.page == "home" && !from.is_empty() {
            st.page = from;
        }
    }
}
pub(super) fn undo(st: &mut UiState) {
    if let Some(layout) = st.arrange.before.pop() {
        st.arrange.undoing = true;
        let _ = st.kernel.lock().unwrap().execute(command(set(layout)));
    }
}

/// Before anything is drawn: notes what changed, and shows what is being moved where it would go.
pub(super) fn begin(st: &mut UiState, snap: &mut KernelSnapshot, window: (i32, i32)) {
    let a = &mut st.arrange;
    if !a.on {
        return;
    }
    (a.window, a.spots, a.zones) = (window, vec![], vec![]);
    let plugin = active(snap).map(|p| p.manifest.id.clone()).unwrap_or_default();
    if a.plugin != plugin {
        (a.plugin, a.before) = (plugin, vec![]);
    } else if !std::mem::take(&mut a.undoing) {
        let (old, new) = (value(&a.layout), value(&snap.layout));
        if old != new {
            a.before.push(old);
            let extra = a.before.len().saturating_sub(30);
            a.before.drain(..extra);
        }
    }
    a.layout = snap.layout.clone();
    match a.held.as_ref().and_then(|h| h.target.as_ref()) {
        Some(LayoutAction::Move { part, zone, place, x, y }) => drop(snap.layout.put_part(part, zone, *place, [*x, *y])),
        Some(LayoutAction::Set { layout }) => {
            if let Result::Ok(new) = snap.layout.with(layout) {
                snap.layout = new;
            }
        }
        _ => {}
    }
}

fn apart(r: &RECT, x: i32, y: i32) -> i32 {
    let (dx, dy) = ((r.left - x).max(x - r.right).max(0), (r.top - y).max(y - r.bottom).max(0));
    dx * dx + dy * dy
}
fn aim(st: &UiState, grip: &Grip, from: (i32, i32), (x, y): (i32, i32)) -> Option<LayoutAction> {
    let a = &st.arrange;
    let (w, h) = a.window;
    let zone = |name: &str| a.zones.iter().find(|z| z.0 == name).map(|z| z.1);
    let own = |r: &RECT| ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let go = |part: &str, zone: &str, place: Option<usize>, x: f32, y: f32| Some(LayoutAction::Move { part: part.into(), zone: zone.into(), place, x, y });
    // Before the first of the others whose middle was not passed.
    let place = |others: &[RECT], down: bool| others.iter().filter(|r| if down { y >= own(r).1 } else { x >= own(r).0 }).count();
    let inside = |id: &str| {
        let others: Vec<_> = a.layout.zone(id).iter().filter(|p| *grip != Grip::Part((*p).clone())).filter_map(|p| a.spots.iter().find(|s| s.0 == Grip::Part(p.clone())).map(|s| s.1)).collect();
        // Those in the sidebar may be in several rows.
        Some(if id == "side" { others.iter().filter(|r| y >= r.bottom || y >= r.top && x >= own(r).0).count() } else { place(&others, false) })
    };
    match grip {
        Grip::Wall => None,
        Grip::Side => Some(set(json!({ "sidebar_position": if x > w / 2 { "right" } else { "left" } }))),
        Grip::Bar => Some(set(json!({ "transport_position": if y > h / 2 { "bottom" } else { "top" } }))),
        Grip::Edge => {
            let wide = if a.layout.sidebar_position == "right" { w - x } else { x };
            Some(set(json!({ "sidebar_width": (wide * 96 / st.dpi.max(1)).clamp(186, 310) })))
        }
        Grip::Nav(id) => {
            let others: Vec<_> = a.layout.sidebar_items.iter().filter(|i| i.id != *id).collect();
            let spots: Vec<_> = others.iter().filter_map(|i| a.spots.iter().find(|s| s.0 == Grip::Nav(i.id.clone())).map(|s| s.1)).collect();
            let mut items: Vec<_> = others.into_iter().cloned().collect();
            items.insert(place(&spots, true).min(items.len()), a.layout.sidebar_items.iter().find(|i| i.id == *id)?.clone());
            Some(set(json!({ "sidebar_items": items })))
        }
        Grip::Home(id) => {
            if zone("hidden").is_some_and(|r| pt_in(&r, x, y)) {
                return go(id, "hidden", None, 0., 0.);
            }
            // Sections are tall: going past the near edge of one is enough.
            let order = a.layout.zone("home");
            let at = order.iter().position(|p| p == id);
            let edge = s(60, st.dpi);
            let passed = order.iter().enumerate().filter(|(_, p)| *p != id).filter_map(|(i, p)| Some((i, a.spots.iter().find(|s| s.0 == Grip::Home(p.clone()))?.1))).filter(|(i, r)| {
                let near = edge.min((r.bottom - r.top) / 3);
                y >= if at.is_some_and(|at| *i < at) && y < from.1 { r.bottom - near } else { r.top + near }
            });
            go(id, "home", Some(passed.count()), 0., 0.)
        }
        Grip::Part(id) => {
            if zone("hidden").is_some_and(|r| pt_in(&r, x, y)) {
                return go(id, "hidden", None, 0., 0.);
            }
            let side = s((a.layout.sidebar_width as i32).clamp(186, 310), st.dpi);
            let in_bar = pt_in(&st.transport, x, y);
            if !in_bar && if a.layout.sidebar_position == "right" { x >= w - side } else { x < side } {
                return go(id, "side", inside("side"), 0., 0.);
            }
            let rows: [&[&str]; 2] = [&["left", "center", "right"], &["quick-left", "quick-right"]];
            for (i, names) in rows.into_iter().enumerate() {
                let near = names.iter().filter_map(|n| Some((zone(n)?, *n))).min_by_key(|(r, _)| apart(r, x, y));
                let Some((r, name)) = near else { continue };
                if if i == 0 { in_bar } else { y >= r.top - s(6, st.dpi) && y < r.bottom + s(6, st.dpi) } {
                    return go(id, name, inside(name), 0., 0.);
                }
            }
            // A card is moved by its middle.
            let spot = a.spots.iter().rev().find(|s| s.0 == *grip)?.1;
            let (cw, ch) = (spot.right - spot.left, spot.bottom - spot.top);
            let share = |at: i32, size: i32, all: i32| ((at - size / 2) as f32 / (all - size).max(1) as f32).clamp(0., 1.);
            go(id, "free", None, share(x, cw, w), share(y, ch, h))
        }
    }
}

/// The button went down. True when something was taken hold of.
pub(super) unsafe fn press(h: HWND, st: &mut UiState, x: i32, y: i32) -> bool {
    if !st.arrange.on || st.popover != ActivePopover::None || st.hits.iter().any(|hit| pt_in(&hit.rect, x, y)) {
        return false;
    }
    let Some(grip) = st.arrange.under(x, y).cloned() else { return false };
    st.arrange.held = Some(Held { grip, from: (x, y), at: (x, y), moved: false, target: None });
    SetCapture(h);
    true
}
pub(super) fn moved(st: &mut UiState, x: i32, y: i32) -> bool {
    let Some(held) = &mut st.arrange.held else { return false };
    held.at = (x, y);
    held.moved |= (x - held.from.0).abs().max((y - held.from.1).abs()) > s(5, st.dpi);
    if held.moved {
        let (grip, from) = (held.grip.clone(), held.from);
        let target = aim(st, &grip, from, (x, y));
        if let Some(held) = &mut st.arrange.held {
            held.target = target;
        }
    }
    true
}
/// The button came up. A click without moving opens a menu with the same places.
pub(super) unsafe fn release(st: &mut UiState) -> Option<Option<PostAction>> {
    let held = st.arrange.held.take()?;
    ReleaseCapture();
    if !held.moved {
        return Some(match held.grip {
            Grip::Side | Grip::Edge | Grip::Bar | Grip::Wall => None,
            grip => Some(PostAction::PartMenu(grip)),
        });
    }
    if let Some(action) = held.target {
        let mut k = st.kernel.lock().unwrap();
        if let Err(e) = k.execute(command(action)) {
            k.set_notice(e);
        }
    }
    Some(None)
}

unsafe fn outline(p: &mut Pane, r: RECT, alpha: u8) {
    let line = argb(&p.th.accent, alpha);
    p.fill(r, 8, None, Some(line));
}
/// After everything else: where things can go, what is held, and the bar with the buttons.
pub(super) unsafe fn finish(mut p: Pane, snap: &KernelSnapshot, stage: RECT) {
    let th = p.th;
    // Nothing else reacts now.
    p.st.hits.clear();
    for i in 0..p.st.arrange.zones.len() {
        let r = p.st.arrange.zones[i].1;
        outline(&mut p, r, 90);
    }

    let w = p.px(700).min(stage.right - stage.left - p.px(32));
    let r = rc((stage.left + stage.right - w) / 2, stage.bottom - p.px(118), w, p.px(104));
    p.st.screen.holes.push(r);
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, p.px(14) as f32, th.dark);
    }
    let line = p.hairline();
    p.fill(r, 16, Some(argb(&th.bg_surface, 252)), Some(line));
    p.st.arrange.spot(Grip::Wall, r);
    let mut x = r.right - p.px(14);
    let preset = active(snap).map_or("", |p| &p.manifest.name);
    let more = |r: RECT| HitAction::OpenDropdown(ActivePopover::Layout, r);
    let ready = !p.st.arrange.before.is_empty();
    for (i, label) in ["完成", "更多", "预设", "撤销"].into_iter().enumerate() {
        let bw = p.chip_width(label);
        x -= bw;
        let b = rc(x, r.top + p.px(12), bw, p.px(28));
        let (tone, action) = match i {
            0 => (Tone::Primary, Some(HitAction::Arrange(false))),
            1 => (Tone::Plain, Some(more(b))),
            2 => (Tone::Plain, Some(HitAction::Later(PostAction::LayoutPresets))),
            _ => (Tone::Plain, ready.then_some(HitAction::ArrangeUndo)),
        };
        p.button(b, label, tone, action);
        x -= p.px(8);
    }
    let title = rc(r.left + p.px(16), r.top + p.px(8), x - r.left - p.px(24), p.px(20));
    let name = format!("{} · {}", language::say("调整布局"), language::say(preset));
    p.plain(BOLD, title, &name, &th.text_primary, LEFT);
    p.text(CAPTION, RECT { top: title.bottom, bottom: title.bottom + p.px(18), ..title }, "拖动任意部件，松开就保存。点一下可以从菜单里选位置", &th.text_muted, LEFT);

    let tray = rc(r.left + p.px(12), r.top + p.px(54), w - p.px(24), p.px(40));
    p.st.arrange.zone("hidden", r);
    p.fill(tray, 8, Some(argb(&th.bg_canvas, 160)), Some(line));
    let away = snap.layout.zone("hidden");
    let mut x = tray.left + p.px(8);
    if away.is_empty() {
        p.text(CAPTION, RECT { left: x + p.px(4), ..tray }, "把用不着的部件拖到这里", &th.text_muted, LEFT);
    }
    let home = |id: &str| lx_contract::LAYOUT_PARTS.iter().any(|p| p.0 == id && p.2 == "home");
    for id in away {
        let cw = p.chip_width(parts::name(id));
        let c = rc(x, tray.top + p.px(7), cw, p.px(26));
        p.fill(c, 8, Some(argb(&th.bg_surface_hover, 255)), Some(line));
        p.text(CAPTION, c, parts::name(id), &th.text_primary, CENTER);
        p.st.arrange.spot(if home(id) { Grip::Home(id.clone()) } else { Grip::Part(id.clone()) }, c);
        x += cw + p.px(8);
    }

    let held = p.st.arrange.held.as_ref().map(|h| (h.grip.clone(), h.at, h.moved));
    let mark = held.as_ref().map(|h| h.0.clone()).or_else(|| p.st.hover_pt.filter(|(x, y)| !p.st.hits.iter().any(|h| pt_in(&h.rect, *x, *y))).and_then(|(x, y)| p.st.arrange.under(x, y).cloned()));
    if let Some(spot) = mark.and_then(|m| p.st.arrange.spots.iter().rev().find(|s| s.0 == m).map(|s| s.1)) {
        outline(&mut p, spot, 255);
    }
    if let Some((grip, (x, y), true)) = held {
        let label = match &grip {
            Grip::Part(id) | Grip::Home(id) => parts::name(id),
            Grip::Nav(id) => snap.layout.sidebar_items.iter().find(|i| i.id == *id).map_or("", |i| &i.label),
            Grip::Side => "侧边栏",
            Grip::Bar => "播放栏",
            Grip::Edge | Grip::Wall => return,
        };
        let w = p.chip_width(label);
        let r = rc(x + p.px(10), y + p.px(12), w, p.px(28));
        if !p.g.is_null() {
            gp_soft_shadow(p.g, r, p.px(9) as f32, th.dark);
        }
        p.fill(r, 8, Some(argb(&th.accent, 240)), None);
        p.text(CAPTION, r, label, &th.accent_text, CENTER);
    }
}

/// The places of a part, for those who do not drag.
pub(super) unsafe fn menu(h: HWND, grip: Grip) {
    use Item::*;
    let Some(snap) = picked::state() else { return };
    let l = &snap.layout;
    let to = |part: &str, zone: &str, place: Option<usize>| HitAction::Run(command(LayoutAction::Move { part: part.into(), zone: zone.into(), place, x: 0.5, y: 0.5 }));
    let mut items = Vec::new();
    match &grip {
        Grip::Home(id) => {
            let home = l.zone("home");
            match home.iter().position(|p| p == id) {
                Some(at) => {
                    if at > 0 {
                        items.push(Do("上移".into(), to(id, "home", Some(at - 1))));
                    }
                    if at + 1 < home.len() {
                        items.push(Do("下移".into(), to(id, "home", Some(at + 1))));
                    }
                    items.push(Do("收起来".into(), to(id, "hidden", None)));
                }
                None => items.push(Do("放回主页".into(), to(id, "home", None))),
            }
        }
        Grip::Part(id) => {
            for (zone, name) in [("left", "播放栏左侧"), ("center", "播放栏中间"), ("right", "播放栏右侧"), ("quick-left", "快捷栏左侧"), ("quick-right", "快捷栏右侧"), ("side", "侧边栏底部"), ("hidden", "收起来")] {
                items.push(Mark(name.into(), l.zone(zone).contains(id), to(id, zone, None)));
            }
            items.push(Mark("窗口中间（可以再拖）".into(), l.free.contains_key(id), to(id, "free", None)));
        }
        Grip::Nav(id) => {
            let Some(at) = l.sidebar_items.iter().position(|i| i.id == *id) else { return };
            let mut all = l.sidebar_items.clone();
            all[at].visible = !all[at].visible;
            items.push(Do(if all[at].visible { "显示" } else { "隐藏" }.into(), HitAction::Run(command(set(json!({ "sidebar_items": all }))))));
            items.push(Do("重命名…".into(), HitAction::Later(PostAction::RenameNav(id.clone()))));
        }
        _ => return,
    }
    tray::choose(h, items);
}
pub(super) unsafe fn rename(h: HWND, id: &str) {
    let Some(mut items) = picked::state().map(|s| s.layout.sidebar_items.clone()) else { return };
    let Some(item) = items.iter_mut().find(|i| i.id == id) else { return };
    let Some(name) = form::ask(h, "菜单名称", &item.label).filter(|n| !n.trim().is_empty()) else { return };
    item.label = name.trim().into();
    tray::run(h, command(set(json!({ "sidebar_items": items }))));
}
pub(super) unsafe fn presets(h: HWND) {
    use Item::*;
    let Some(snap) = picked::state() else { return };
    let all: Vec<_> = snap.plugins.iter().filter(|p| p.manifest.group.id() == "layout").collect();
    let mut items: Vec<_> = all.iter().map(|p| Mark(p.manifest.name.clone(), p.active, HitAction::Run(KernelCommand::ActivatePlugin { plugin_id: p.manifest.id.clone() }))).collect();
    items.extend([Line, Do("保存为新预设…".into(), HitAction::Later(PostAction::SaveLayout)), Do("当前预设恢复默认".into(), HitAction::Later(PostAction::Confirm(Box::new(kit::Confirm {
        title: "恢复默认",
        text: "把当前预设恢复成最初的样子？".into(),
        button: "恢复",
        command: command(LayoutAction::Reset),
    }))))]);
    let own: Vec<_> = all.iter().filter(|p| !p.built_in).map(|p| Do(p.manifest.name.clone(), HitAction::Later(PostAction::Confirm(Box::new(kit::Confirm {
        title: "删除预设",
        text: format!("删除布局预设「{}」？", p.manifest.name),
        button: "删除",
        command: KernelCommand::RemoveUserPlugin { plugin_id: p.manifest.id.clone() },
    }))))).collect();
    if !own.is_empty() {
        items.push(Sub("删除预设".into(), own));
    }
    tray::choose(h, items);
}
pub(super) unsafe fn save(h: HWND) {
    if let Some(name) = form::ask(h, "预设名称", "我的布局").filter(|n| !n.trim().is_empty()) {
        tray::run(h, command(LayoutAction::Save { name }));
    }
}
