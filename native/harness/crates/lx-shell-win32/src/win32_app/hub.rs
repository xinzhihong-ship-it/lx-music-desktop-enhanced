//! The plugin centre: groups on the left, their plugins as cards.
use super::*;
use kit::{Confirm, Pane, Tone, BODY, CAPTION, CENTER, HEADING, LEFT, RIGHT, SMALL, TITLE};
use lx_contract::{CategoryAction, PluginRecord, ScriptAction, ScriptDto};

const SIDE: i32 = 196;
const CARD: i32 = 150;
const GAP: i32 = 12;
const BOLD: usize = 2;

/// What stands between the description and the buttons.
fn state(rec: &PluginRecord, script: Option<&ScriptDto>) -> (String, bool) {
    if let SecurityLevel::Blocked(why) = &rec.security {
        return (format!("已拦截：{why}"), true);
    }
    if !rec.problem.is_empty() {
        return (format!("文件有错：{}", rec.problem), true);
    }
    if !rec.asks.is_empty() {
        return (format!("要运行 {}，还没有允许", rec.asks.join("、")), rec.active || rec.enabled);
    }
    let m = &rec.manifest;
    if m.runtime == PluginRuntime::SandboxedScript && m.group.id() != "source" {
        return match script {
            _ if m.config["script_file"].as_str().is_none() => ("没有脚本，启用后不起作用".into(), true),
            None => ("脚本插件 · 未启用".into(), false),
            Some(s) if s.state == "failed" => (format!("已停止：{}", s.error), true),
            Some(s) if !s.does.is_empty() => (s.does.clone(), false),
            Some(s) => (s.log.last().cloned().unwrap_or_else(|| "正在运行".into()), false),
        };
    }
    let kind = match m.runtime {
        PluginRuntime::NativeBuiltin => "内置原生",
        PluginRuntime::DeclarativeFile => "配置文件",
        PluginRuntime::SandboxedScript => "沙箱脚本",
        PluginRuntime::ExternalProcess => "独立进程",
    };
    let right = m.permissions.iter().map(|p| p.badge()).collect::<Vec<_>>().join("、");
    (if right.is_empty() { kind.into() } else { format!("{kind} · {right}") }, false)
}

/// A word in the corner of a card. Returns how wide it is.
pub(super) unsafe fn badge(p: &mut Pane, r: RECT, label: &str, bright: bool) -> i32 {
    let th = p.th;
    let side = p.chip_width(label) - p.px(8);
    let tag = rc(r.right - p.px(12) - side, r.top + p.px(12), side, p.px(20));
    let fill = if bright { argb(&th.accent_soft, 255) } else { p.tint(false) };
    p.fill(tag, 99, Some(fill), None);
    p.text(CAPTION, tag, label, if bright { &th.accent } else { &th.text_secondary }, CENTER);
    side
}
/// What switches a plugin on or off.
pub(super) fn use_button(snap: &KernelSnapshot, rec: &PluginRecord) -> (&'static str, Tone, Option<HitAction>) {
    let m = &rec.manifest;
    let on = rec.active || rec.enabled;
    let exclusive = snap.sidebar_groups.iter().any(|g| g.id == m.group.id() && g.exclusive);
    let (label, action) = if on && !rec.asks.is_empty() {
        ("允许…", HitAction::Later(PostAction::AllowProgram(m.id.clone())))
    } else if exclusive {
        (if rec.active { "使用中" } else { "使用" }, HitAction::ActivatePlugin(m.id.clone()))
    } else {
        (if on { "已启用" } else { "启用" }, HitAction::TogglePlugin(m.id.clone()))
    };
    (label, if on { Tone::Primary } else { Tone::Plain }, Some(action))
}

/// `here`: says that it is installed, among others that are not.
pub(super) unsafe fn card(p: &mut Pane, snap: &KernelSnapshot, rec: &PluginRecord, r: RECT, exclusive: bool, here: bool) {
    if !p.visible(&r) {
        return;
    }
    let th = p.th;
    let m = &rec.manifest;
    p.card(r);
    if rec.active && exclusive {
        let line = argb(&th.accent, 200);
        p.fill(r, 16, None, Some(line));
    }
    let (x, w) = (r.left + p.px(14), r.right - r.left - p.px(28));
    let badge = match &rec.security {
        _ if rec.is_overridden => "已修改",
        SecurityLevel::Blocked(_) => "已拦截",
        _ if rec.built_in => "",
        _ => "自定义",
    };
    let mut side = if here { self::badge(p, r, "已安装", true) + p.px(6) } else { 0 };
    if !badge.is_empty() {
        side += self::badge(p, RECT { right: r.right - side, ..r }, badge, false);
    }
    p.text(BOLD, rc(x, r.top + p.px(11), w - side - p.px(6), p.px(22)), &m.name, &th.text_primary, LEFT);
    // An engine that cannot play says why in place of its description, which has room for it.
    let why = Some(&snap.playback.engine_note).filter(|why| rec.active && m.group == lx_contract::PluginGroup::AudioEngine && !why.is_empty());
    let (about, colour) = why.map_or((&m.description, &th.text_secondary), |why| (why, &th.accent));
    p.text(SMALL, rc(x, r.top + p.px(36), w, p.px(42)), about, colour, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    let script = snap.scripts.iter().find(|s| s.id == m.id);
    let (note, bad) = if rec.problem.is_empty() && [lx_contract::MPV_ENGINE, lx_contract::MPV_VIDEO].contains(&m.id.as_str()) && !snap.mpv.note.is_empty() { (snap.mpv.note.clone(), snap.mpv.failed) } else if m.id == lx_contract::MPV_VIDEO && !snap.mpv.found { ("还没有安装 MPV，先用系统解码".into(), false) } else { state(rec, script) };
    let note = if here && !bad && !m.author.is_empty() { format!("{}{}  ·  {}", language::say("作者："), m.author, language::say(&note)) } else { note };
    p.text(CAPTION, rc(x, r.top + p.px(82), w, p.px(18)), &note, if bad { &th.accent } else { &th.text_muted }, LEFT);

    let row = |p: &Pane, x: i32, w: i32| rc(x, r.bottom - p.px(38), w, p.px(26));
    let (label, tone, action) = use_button(snap, rec);
    let first = row(p, x, p.px(74));
    p.button(first, label, tone, action);
    let edit = row(p, first.right + p.px(8), p.px(74));
    p.button(edit, if script.is_some() || m.config["script_file"].is_string() { "编辑脚本" } else { "编辑" }, Tone::Plain, Some(HitAction::EditAnyPlugin(m.id.clone())));
    let mut left = edit.right + p.px(8);
    if let Some(new) = snap.market.items.iter().find(|i| i.item.id == m.id && i.update && !i.too_old) {
        let busy = snap.market.busy == m.id;
        let at = row(p, left, p.chip_width(if busy { "取消" } else { "更新" }));
        let action = if busy { HitAction::Run(KernelCommand::Market { action: lx_contract::MarketAction::Cancel }) } else { market::later(market::Do::Install(new.item.id.clone())) };
        p.button(at, if busy { "取消" } else { "更新" }, Tone::Primary, Some(action));
        left = at.right + p.px(8);
    }
    // One thing the script offers fits here, all of them are in the menu.
    if let Some(name) = script.and_then(|s| s.actions.first()) {
        let room = r.right - p.px(50) - left;
        let w = p.chip_width(name).min(room);
        if w > p.px(40) {
            let at = row(p, left, w);
            let act = ScriptAction::Act { id: m.id.clone(), name: name.clone() };
            p.button(at, name, Tone::Soft, Some(HitAction::Run(KernelCommand::Script { action: act })));
            left = at.right;
        }
    }
    if left < r.right - p.px(42) {
        let more = rc(r.right - p.px(42), r.bottom - p.px(39), p.px(30), p.px(28));
        p.icon(more, AppleIcon::More, false, HitAction::Later(PostAction::PluginMenu(m.id.clone())));
    }
}

/// An official plugin that was uninstalled, in the market.
pub(super) unsafe fn away(p: &mut Pane, rec: &PluginRecord, kind: &str, r: RECT) {
    if !p.visible(&r) {
        return;
    }
    let (th, m) = (p.th, &rec.manifest);
    p.card(r);
    let (x, w) = (r.left + p.px(14), r.right - r.left - p.px(28));
    let mut side = badge(p, r, "未安装", false) + p.px(6);
    if !kind.is_empty() {
        side += badge(p, RECT { right: r.right - side, ..r }, kind, false);
    }
    p.text(BOLD, rc(x, r.top + p.px(11), w - side - p.px(6), p.px(22)), &m.name, &th.text_primary, LEFT);
    p.text(SMALL, rc(x, r.top + p.px(36), w, p.px(42)), &m.description, &th.text_secondary, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    p.text(CAPTION, rc(x, r.top + p.px(82), w, p.px(18)), &format!("{}{}", language::say("作者："), m.author), &th.text_muted, LEFT);
    let action = HitAction::Run(KernelCommand::Market { action: lx_contract::MarketAction::Install { id: m.id.clone() } });
    p.button(rc(x, r.bottom - p.px(38), p.px(74), p.px(26)), "安装", Tone::Primary, Some(action));
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let th = p.th;
    let all = p.area;
    p.st.hub_cards.clear();
    let line = p.hairline();
    p.fill(rc(all.left + p.px(SIDE) - 1, all.top - frame::lead(), 1, all.bottom - all.top + frame::lead()), 0, Some(line), None);
    p.text(HEADING, rc(all.left + p.px(20), all.top + p.px(18), p.px(SIDE - 30), p.px(26)), "插件中心", &th.text_primary, LEFT);
    // The groups the user makes may be more than fit: this side is moved by the wheel on its own.
    let side = rc(all.left, all.top + p.px(52), p.px(SIDE) - 1, all.bottom - all.top - p.px(52));
    let content = p.px(35) * (snap.sidebar_groups.len() as i32 + 4) + p.px(20);
    p.st.hub_side = p.st.hub_side.clamp(0, (content - (side.bottom - side.top)).max(0));
    p.st.hub_region = side;
    let whole = std::mem::replace(&mut p.area, side);
    let mut y = p.clip_to(side) + p.px(4) - p.st.hub_side;
    {
        let r = rc(all.left + p.px(10), y, p.px(SIDE - 20), p.px(32));
        let on = p.st.plugin_group == market::GROUP;
        if on || p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
            let fill = if on { argb(&th.accent_soft, 255) } else { p.tint(false) };
            p.fill(r, 12, Some(fill), None);
        }
        p.text(if on { BOLD } else { BODY }, rc(r.left + p.px(12), y, p.px(SIDE - 76), p.px(32)), "插件市场", if on { &th.accent } else { &th.text_secondary }, LEFT);
        if snap.market.updates > 0 {
            p.text(CAPTION, rc(r.right - p.px(48), y, p.px(38), p.px(32)), &snap.market.updates.to_string(), &th.accent, RIGHT);
        }
        p.hit(r, market::later(market::Do::Open));
        y += p.px(35);
    }
    for group in snap.sidebar_groups.iter() {
        let r = rc(all.left + p.px(10), y, p.px(SIDE - 20), p.px(32));
        let on = p.st.plugin_group == group.id && p.st.plugin_query.is_empty();
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
        if on || hover {
            let fill = if on { argb(&th.accent_soft, 255) } else { p.tint(false) };
            p.fill(r, 12, Some(fill), None);
        }
        let color = if on { &th.accent } else { &th.text_secondary };
        let (font, at) = (if on { BOLD } else { BODY }, rc(r.left + p.px(12), y, p.px(SIDE - 76), p.px(32)));
        // The names the user gave are not translated.
        if group.own { p.plain(font, at, &group.label, color, LEFT) } else { p.text(font, at, &group.label, color, LEFT) }
        p.text(CAPTION, rc(r.right - p.px(48), y, p.px(38), p.px(32)), &format!("{}/{}", group.enabled_count, group.total_count), &th.text_muted, RIGHT);
        p.hit(r, HitAction::SwitchPluginGroup(group.id.clone()));
        y += p.px(35);
    }

    y += p.px(8);
    for (label, action) in [("+ 新建分类", PostAction::NewCategory(None)), ("查找插件…", PostAction::FindPlugin), ("开发插件…", PostAction::PluginGuide)] {
        let r = rc(all.left + p.px(10), y, p.px(SIDE - 20), p.px(32));
        if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
            let fill = p.tint(false);
            p.fill(r, 12, Some(fill), None);
        }
        p.text(BODY, rc(r.left + p.px(12), y, p.px(SIDE - 40), p.px(32)), label, &th.accent, LEFT);
        p.hit(r, HitAction::Later(action));
        y += p.px(35);
    }
    p.end_scroll();
    p.area = whole;

    let query = p.st.plugin_query.clone();
    let group = p.st.plugin_group.clone();
    let info = snap.sidebar_groups.iter().find(|g| g.id == group);
    let own = info.filter(|g| g.own);
    let picking = own.filter(|_| p.st.hub_pick);
    p.area = RECT { left: all.left + p.px(SIDE + 22), top: all.top + p.px(14), right: all.right - p.px(22), bottom: all.bottom };
    if group == market::GROUP {
        return market::render(p, snap, &query);
    }
    let (left, top, right) = (p.area.left, p.area.top, p.area.right);
    let mut x = right;
    let mut buttons = vec![("刷新", Tone::Plain, HitAction::ReloadPlugins), ("打开目录", Tone::Plain, HitAction::OpenPluginsFolder)];
    match group.as_str() {
        _ if picking.is_some() => buttons = vec![("完成", Tone::Primary, HitAction::Later(PostAction::PickPlugins(String::new()))), ("本地导入", Tone::Plain, market::later(market::Do::File(group.clone())))],
        _ if own.is_some() => buttons = vec![
            ("更多", Tone::Plain, HitAction::Later(PostAction::CategoryMenu(group.clone()))),
            ("本地导入", Tone::Plain, market::later(market::Do::File(group.clone()))),
            ("新建插件", Tone::Plain, HitAction::Later(PostAction::NewPlugin(group.clone()))),
            ("添加插件…", Tone::Primary, HitAction::Later(PostAction::PickPlugins(group.clone()))),
        ],
        "source" => buttons.extend([("本地导入", Tone::Plain, market::later(market::Do::File(String::new()))), ("管理音源", Tone::Primary, HitAction::SwitchPage("sources".into()))]),
        _ => buttons.extend([("本地导入", Tone::Plain, market::later(market::Do::File(String::new()))), ("新建插件", Tone::Primary, HitAction::Later(PostAction::NewPlugin(group.clone())))]),
    }
    for (label, tone, action) in buttons {
        let w = p.chip_width(label);
        x -= w;
        p.button(rc(x, top + p.px(3), w, p.px(28)), label, tone, Some(action));
        x -= p.px(8);
    }
    let title = if query.is_empty() { info.map_or("插件", |g| &g.label).to_string() } else { format!("“{query}”") };
    let at = rc(left, top, x - left, p.px(34));
    if own.is_some() && query.is_empty() { p.plain(TITLE, at, &title, &th.text_primary, LEFT) } else { p.text(TITLE, at, &title, &th.text_primary, LEFT) }
    let note = match group.as_str() {
        _ if picking.is_some() => "选择要放进这个分类的插件，可以在左边查找。插件仍在原来的分组，用法不变",
        _ if own.is_some() && query.is_empty() => "自己建的分类。插件同时也在原来的分组里，用法不变",
        _ if !query.is_empty() => "全部插件里名称或说明符合的",
        "source" => "各平台可以逐个开关，音源脚本在「管理音源」里排序和测试",
        "language" => "同一时间使用其中一个。编辑后保存，立即生效；没有译文的内容保持原样",
        "video-engine" => "由谁解码插件里的视频，同一时间使用其中一个。浏览器里打开的网页始终由浏览器自己解码",
        "video-player" => "视频下方的控制条，同一时间使用其中一个。编辑后保存，正在放的视频立即换上",
        "theme" | "layout" | "audio-engine" => "同一时间使用其中一个。编辑后保存，立即生效",
        _ => "可以用 JavaScript 开发自己的插件。编辑后保存，立即生效",
    };
    p.text(CAPTION, rc(left, top + p.px(36), right - left, p.px(18)), note, &th.text_muted, LEFT);
    p.area.top = top + p.px(66);

    let mut members = snap.plugins.iter().filter(|r| match own {
        _ if !query.is_empty() => found(r, &query),
        Some(g) => picking.is_some() || g.plugins.contains(&r.manifest.id),
        None => info.is_some_and(|g| g.plugins.contains(&r.manifest.id)),
    }).collect::<Vec<_>>();
    if let Some(g) = picking {
        members.sort_by_key(|r| snap.sidebar_groups.iter().position(|g| g.id == r.manifest.group.id()));
        return pick(p, snap, g, members);
    }
    // Those of the user first.
    members.sort_by_key(|r| r.built_in);
    let columns = if p.width() >= p.px(540) { 2 } else { 1 };
    let wide = (p.width() - p.px(GAP) * (columns - 1)) / columns;
    let step = p.px(CARD + GAP);
    let from = p.scroll((members.len() as i32 + columns - 1) / columns * step + p.px(4));
    if members.is_empty() {
        p.text(SMALL, rc(left, from, right - left, p.px(28)), if own.is_some() && query.is_empty() { "这个分类里还没有插件" } else { "没有找到插件" }, &th.text_secondary, LEFT);
    }
    for (i, rec) in members.into_iter().enumerate() {
        let i = i as i32;
        let r = rc(left + i % columns * (wide + p.px(GAP)), from + i / columns * step, wide, p.px(CARD));
        if p.visible(&r) {
            p.st.hub_cards.push((r, rec.manifest.id.clone()));
        }
        card(&mut p, snap, rec, r, rec.manifest.group.is_exclusive(), false);
    }
    p.end_scroll();
}

/// All plugins in rows, with a mark where they are in the group.
unsafe fn pick(mut p: Pane, snap: &KernelSnapshot, group: &lx_contract::SidebarGroupSummary, all: Vec<&PluginRecord>) {
    let th = p.th;
    let columns = if p.width() >= p.px(540) { 2 } else { 1 };
    let (step, wide) = (p.px(44), (p.width() - p.px(GAP) * (columns - 1)) / columns);
    let from = p.scroll((all.len() as i32 + columns - 1) / columns * step);
    for (i, rec) in all.into_iter().enumerate() {
        let i = i as i32;
        let r = rc(p.area.left + i % columns * (wide + p.px(GAP)), from + i / columns * step, wide, p.px(40));
        if !p.visible(&r) {
            continue;
        }
        let m = &rec.manifest;
        let on = group.plugins.contains(&m.id);
        if on || p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
            let fill = if on { argb(&th.accent_soft, 255) } else { p.tint(false) };
            p.fill(r, 12, Some(fill), None);
        }
        if on {
            p.text(BOLD, rc(r.left + p.px(10), r.top, p.px(22), p.px(40)), "✓", &th.accent, LEFT);
        }
        let side = p.px(96);
        p.text(BODY, rc(r.left + p.px(36), r.top, wide - p.px(50) - side, p.px(40)), &m.name, &th.text_primary, LEFT);
        let kind = places(snap, &m.id).next().map_or("", |g| &g.label);
        p.text(CAPTION, rc(r.right - side - p.px(10), r.top, side, p.px(40)), kind, &th.text_muted, RIGHT);
        let action = CategoryAction::Put { id: group.id.clone(), plugin_id: m.id.clone(), on: !on };
        p.hit(r, HitAction::Run(KernelCommand::Category { action }));
    }
    p.end_scroll();
}
/// Shows a group of the user, or with nothing goes back to its cards. With a group all plugins to choose from.
pub(super) unsafe fn picking(h: HWND, group: &str) {
    STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
        if !group.is_empty() {
            (st.page, st.plugin_group) = ("plugins".into(), group.into());
        }
        st.hub_pick = !group.is_empty();
        st.plugin_query.clear();
        st.scroll_y = 0;
    });
    InvalidateRect(h, null(), 0);
}
/// Asks for the name of a new group. With a plugin it is put into it, without the group is shown to be filled.
pub(super) unsafe fn new_category(h: HWND, plugin: Option<String>) {
    let Some(name) = category_name(h, "新建分类", "") else { return };
    let fill = plugin.is_none();
    tray::run(h, KernelCommand::Category { action: CategoryAction::New { name: name.clone(), plugins: plugin.into_iter().collect() } });
    if let Some(id) = picked::state().filter(|_| fill).and_then(|s| Some(s.sidebar_groups.iter().rfind(|g| g.own && g.label == name)?.id.clone())) {
        picking(h, &id);
    }
}
unsafe fn category_name(h: HWND, title: &str, now: &str) -> Option<String> {
    let snap = picked::state()?;
    let check = |v: &[String]| match v[0].trim() {
        "" => Err("请填写分类名称".to_string()),
        name if name != now && snap.sidebar_groups.iter().any(|g| g.label == name) => Err("已经有这个分类了".into()),
        name if name.chars().count() > 24 => Err("分类名称最多 24 个字".into()),
        _ => Result::Ok(()),
    };
    let name = form::show(h, title, "", "确定", vec![form::Field::new("名称", now, form::Kind::Text)], &check)?.pop()?;
    Some(name.trim().to_owned())
}
pub(super) unsafe fn category_menu(h: HWND, id: &str) {
    use tray::Item::*;
    let Some(name) = picked::state().and_then(|s| Some(s.sidebar_groups.iter().find(|g| g.id == id)?.label.clone())) else { return };
    tray::choose(h, vec![
        Do("添加插件…".into(), HitAction::Later(PostAction::PickPlugins(id.into()))),
        Do("重命名…".into(), HitAction::Later(PostAction::RenameCategory(id.into()))),
        Line,
        Do("删除分类…".into(), HitAction::Later(PostAction::Confirm(Box::new(Confirm {
            title: "删除分类",
            text: format!("删除分类「{name}」？里面的插件不会删除，仍在原来的分组。"),
            button: "删除",
            command: KernelCommand::Category { action: CategoryAction::Remove { id: id.into() } },
        })))),
    ]);
}
pub(super) unsafe fn rename_category(h: HWND, id: String) {
    let Some(now) = picked::state().and_then(|s| Some(s.sidebar_groups.iter().find(|g| g.id == id)?.label.clone())) else { return };
    if let Some(name) = category_name(h, "重命名分类", &now).filter(|n| *n != now) {
        tray::run(h, KernelCommand::Category { action: CategoryAction::Rename { id, name } });
    }
}
/// The plugin or the group under the mouse. Whether there was one.
pub(super) unsafe fn right_click(h: HWND, x: i32, y: i32) -> bool {
    let over = STATE.with(|c| {
        let st = c.try_borrow().ok()?;
        let st = st.as_ref().filter(|st| st.page == "plugins")?;
        st.hits.iter().rev().filter(|hit| pt_in(&hit.rect, x, y)).find_map(|hit| match &hit.action {
            HitAction::Later(PostAction::PluginMenu(id)) => Some((id.clone(), false)),
            HitAction::SwitchPluginGroup(id) if id.starts_with("my:") => Some((id.clone(), true)),
            _ => None,
        }).or_else(|| st.hub_cards.iter().find(|(r, _)| pt_in(r, x, y)).map(|(_, id)| (id.clone(), false)))
    });
    match over {
        Some((id, true)) => category_menu(h, &id),
        Some((id, false)) => menu(h, &id),
        None => return false,
    }
    true
}

fn found(rec: &PluginRecord, query: &str) -> bool {
    let m = &rec.manifest;
    let query = query.to_lowercase();
    [&m.name, &m.description, &m.id].iter().any(|t| t.to_lowercase().contains(&query))
}
pub(super) unsafe fn find(h: HWND) {
    let old = STATE.with(|c| c.borrow().as_ref().map(|st| st.plugin_query.clone())).unwrap_or_default();
    let Some(query) = form::ask(h, "查找插件，留空显示全部", &old) else { return };
    STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { (st.plugin_query, st.scroll_y) = (query.trim().into(), 0) });
    InvalidateRect(h, null(), 0);
}
/// Everything for making a plugin, for whoever has only the player. The guide lies beside the plugins as a text.
pub(super) unsafe fn guide(h: HWND) {
    use tray::Item::*;
    let Some(snap) = picked::state() else { return };
    let group = STATE.with(|c| c.borrow().as_ref().map(|st| st.plugin_group.clone())).unwrap_or_default();
    let own: Vec<_> = snap.plugins.iter().filter(|r| market::can_pack(r)).collect();
    let each = |what: fn(String) -> market::Do| own.iter().map(|r| Do(r.manifest.name.clone(), market::later(what(r.manifest.id.clone())))).collect::<Vec<_>>();
    let mut items = vec![
        Do("新建插件…".into(), HitAction::Later(PostAction::NewPlugin(if group == market::GROUP || group == "source" { "integration".into() } else { group }))),
        Do("打开开发说明".into(), HitAction::Later(PostAction::OpenInEditor(Path::new(&snap.plugins_dir).join(lx_kernel::GUIDE_FILE)))),
        Line,
        Do("复制给 AI 的话".into(), market::later(market::Do::ForAi)),
        Do("复制 AI 连接地址（MCP）".into(), market::later(market::Do::McpAddress)),
        Do("复制说明全文".into(), market::later(market::Do::WholeGuide)),
    ];
    if !own.is_empty() {
        items.extend([Line, Sub("检查插件".into(), each(market::Do::Check)), Sub("打包成文件".into(), each(market::Do::Pack)), Sub("提交到插件市场".into(), each(market::Do::HandIn))]);
    }
    tray::choose(h, items);
}

/// The groups a plugin is shown in: one of the player, then those of the user.
pub(super) fn places<'a>(snap: &'a KernelSnapshot, id: &str) -> impl Iterator<Item = &'a lx_contract::SidebarGroupSummary> {
    let id = id.to_owned();
    snap.sidebar_groups.iter().filter(move |g| g.plugins.contains(&id))
}
/// Where it can go: into one group of the player at a time, and into any number of those of the user.
pub(super) fn place_items(snap: &KernelSnapshot, id: &str) -> Vec<tray::Item> {
    use tray::Item::*;
    let mut items = Vec::new();
    let run = |action| HitAction::Run(KernelCommand::Category { action });
    let inside = |g: &lx_contract::SidebarGroupSummary| g.plugins.iter().any(|p| p == id);
    if snap.plugins.iter().any(|r| r.manifest.id == id && movable(r)) {
        items.extend(snap.sidebar_groups.iter().filter(|g| !g.own && g.id != "source").map(|g| Mark(g.label.clone(), inside(g), run(CategoryAction::Move { plugin_id: id.into(), to: g.id.clone() }))));
        items.push(Line);
    }
    items.extend(snap.sidebar_groups.iter().filter(|g| g.own).map(|g| Mark(g.label.clone(), inside(g), run(CategoryAction::Put { id: g.id.clone(), plugin_id: id.into(), on: !inside(g) }))));
    items.push(Line);
    items.push(Do("新建分类…".into(), HitAction::Later(PostAction::NewCategory(Some(id.into())))));
    items
}

/// Sources have a page of their own.
fn movable(r: &lx_contract::PluginRecord) -> bool {
    !r.built_in && r.manifest.group != lx_contract::PluginGroup::Source
}
pub(super) unsafe fn menu(h: HWND, id: &str) {
    use tray::Item::*;
    let Some(snap) = picked::state() else { return };
    let Some(rec) = snap.plugins.iter().find(|r| r.manifest.id == id) else { return };
    let mut items = Vec::new();
    if let Some(script) = snap.scripts.iter().find(|s| s.id == id) {
        for name in &script.actions {
            items.push(Do(name.clone(), HitAction::Run(KernelCommand::Script { action: ScriptAction::Act { id: id.into(), name: name.clone() } })));
        }
        items.push(Line);
        items.push(Do("查看日志…".into(), HitAction::Later(PostAction::PluginLog(id.into()))));
    }
    items.push(Line);
    items.push(Do("打开所在位置".into(), HitAction::Run(KernelCommand::RevealPlugin { plugin_id: id.into() })));
    if rec.asks.is_empty() && rec.manifest.permissions.iter().any(|p| matches!(p, lx_contract::Permission::Programs(_))) {
        items.push(Do("不再允许运行程序".into(), HitAction::Run(KernelCommand::AllowProgram { plugin_id: id.into(), allow: false })));
    }
    items.push(Sub(if movable(rec) { "移动到分类" } else { "放进分类" }.into(), place_items(&snap, id)));
    items.push(Line);
    if market::can_pack(rec) {
        items.push(Do("检查插件…".into(), market::later(market::Do::Check(id.into()))));
        if rec.manifest.group != lx_contract::PluginGroup::Source {
            items.push(Do("插件资料…".into(), market::later(market::Do::Facts(id.into()))));
        }
        items.push(Do("打包成文件…".into(), market::later(market::Do::Pack(id.into()))));
        items.push(Do("提交到插件市场…".into(), market::later(market::Do::HandIn(id.into()))));
    }
    if let Some(rel) = rec.manifest.source_path.as_ref().filter(|_| rec.manifest.config["script_file"].is_string()) {
        items.push(Do("编辑清单…".into(), HitAction::Later(PostAction::OpenInEditor(Path::new(&snap.plugins_dir).join(rel)))));
    }
    items.push(Line);
    if rec.is_overridden || rec.built_in && !rec.problem.is_empty() {
        items.push(Do("恢复默认…".into(), HitAction::Later(PostAction::Confirm(Box::new(Confirm {
            title: "恢复默认",
            text: format!("把「{}」恢复成默认？名称、说明和它的设置都会还原。", rec.manifest.name),
            button: "恢复",
            command: KernelCommand::ResetPluginOverride { plugin_id: id.into() },
        })))));
    } else if !rec.built_in {
        items.push(Do("删除插件…".into(), HitAction::Later(PostAction::Confirm(Box::new(Confirm {
            title: "删除插件",
            text: format!("删除「{}」？文件会移到插件目录的 .removed 文件夹。", rec.manifest.name),
            button: "删除",
            command: KernelCommand::RemoveUserPlugin { plugin_id: id.into() },
        })))));
    }
    if rec.built_in {
        items.push(Do("卸载插件…".into(), HitAction::Later(PostAction::Confirm(Box::new(Confirm {
            title: "卸载插件",
            text: format!("卸载「{}」？它的功能会停用，设置会保留，在插件市场里可以随时装回来。", rec.manifest.name),
            button: "卸载",
            command: KernelCommand::RemoveUserPlugin { plugin_id: id.into() },
        })))));
    }
    tray::choose(h, items);
}
/// The user decides whether a plugin runs programs of this computer. What was asked for goes on after a yes.
pub(super) unsafe fn allow(h: HWND, id: &str) {
    let Some(snap) = picked::state() else { return };
    let Some(rec) = snap.plugins.iter().find(|r| r.manifest.id == id) else { return };
    let text = format!("{}\n\n{}", rec.asks.join("\n"), language::say("程序能读写你的文件，也能上网。只允许你信任的插件。脚本改过以后要重新允许。"));
    let title = format!("允许「{}」运行这台电脑上的程序？", rec.manifest.name);
    if form::show(h, &title, &text, "允许", vec![], &|_| Result::Ok(())).is_none() {
        return;
    }
    tray::run(h, KernelCommand::AllowProgram { plugin_id: id.into(), allow: true });
    if rec.active || rec.enabled {
        return;
    }
    let plugin_id = id.to_owned();
    tray::run(h, if rec.manifest.group.is_exclusive() { KernelCommand::ActivatePlugin { plugin_id } } else { KernelCommand::TogglePlugin { plugin_id } });
}
pub(super) unsafe fn log(h: HWND, id: &str) {
    let Some(snap) = picked::state() else { return };
    let Some(script) = snap.scripts.iter().find(|s| s.id == id) else { return };
    let last = &script.log[script.log.len().saturating_sub(12)..];
    let text = if last.is_empty() { "还没有输出。脚本里用 console.log 输出内容。".into() } else { last.join("\n") };
    form::show(h, "插件日志", &text, "关闭", vec![], &|_| Result::Ok(()));
}
/// What a new script begins with.
pub(super) unsafe fn starters(h: HWND, group: &str) {
    let all = lx_contract::STARTERS.lines().filter_map(|l| l.split('\t').next().zip(l.split('\t').nth(1)));
    tray::choose(h, all.map(|(id, name)| tray::Item::Do(name.into(), HitAction::Later(PostAction::NewPluginFrom(group.into(), id.into())))).collect());
}
/// Asks for a name and makes a plugin that already does something.
pub(super) unsafe fn create(h: HWND, group: &str, starter: &str) {
    let field = form::Field::new("名称", "我的插件", form::Kind::Text);
    let about = lx_contract::STARTERS.lines().find(|l| l.split('\t').next() == Some(starter)).and_then(|l| l.split('\t').nth(2)).filter(|_| lx_contract::has_starters(group));
    let note = &about.map_or_else(|| "会生成一个可以直接运行的模板，点「编辑」修改".to_owned(), |a| format!("{}\n\n{}", language::say(a), language::say("会生成一个可以直接运行的模板，点「编辑」修改")));
    let check = |v: &[String]| if v[0].trim().is_empty() { Err("请填写名称".to_string()) } else { Result::Ok(()) };
    let Some(name) = form::show(h, "新建插件", note, "新建", vec![field], &check).and_then(|mut v| v.pop()) else { return };
    // The kernel gives it a name nobody else has.
    tray::run(h, KernelCommand::CreateUserPlugin { group_id: group.into(), slug: String::new(), name: name.trim().into(), starter: starter.into() });
}
