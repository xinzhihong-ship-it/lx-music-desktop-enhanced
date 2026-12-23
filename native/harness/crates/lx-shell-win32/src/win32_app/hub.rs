//! The plugin centre: groups on the left, their plugins as cards.
use super::*;
use kit::{Confirm, Pane, Tone, BODY, CAPTION, CENTER, HEADING, LEFT, RIGHT, SMALL, TITLE};
use lx_contract::{PluginRecord, ScriptAction, ScriptDto};

const SIDE: i32 = 196;
const CARD: i32 = 150;
const GAP: i32 = 12;
const BOLD: usize = 2;

/// What stands between the description and the buttons.
fn state(rec: &PluginRecord, script: Option<&ScriptDto>) -> (String, bool) {
    if let SecurityLevel::Blocked(why) = &rec.security {
        return (format!("已拦截：{why}"), true);
    }
    let m = &rec.manifest;
    if m.runtime == PluginRuntime::SandboxedScript && m.group.id() != "source" {
        return match script {
            _ if m.config["script_file"].as_str().is_none() => ("没有脚本，启用后不起作用".into(), true),
            None => ("脚本插件 · 未启用".into(), false),
            Some(s) if s.state == "failed" => (format!("已停止：{}", s.error), true),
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

unsafe fn card(p: &mut Pane, snap: &KernelSnapshot, rec: &PluginRecord, r: RECT, exclusive: bool) {
    if !p.visible(&r) {
        return;
    }
    let th = p.th;
    let m = &rec.manifest;
    let on = rec.active || rec.enabled;
    p.card(r);
    if rec.active && exclusive {
        let line = argb(&th.accent, 200);
        p.fill(r, 12, None, Some(line));
    }
    let (x, w) = (r.left + p.px(14), r.right - r.left - p.px(28));
    let badge = match &rec.security {
        _ if rec.is_overridden => "已修改",
        SecurityLevel::Blocked(_) => "已拦截",
        _ if rec.built_in => "",
        _ => "自定义",
    };
    let side = if badge.is_empty() { 0 } else { p.chip_width(badge) - p.px(8) };
    p.text(BOLD, rc(x, r.top + p.px(11), w - side - p.px(6), p.px(22)), &m.name, &th.text_primary, LEFT);
    if side > 0 {
        let tag = rc(r.right - p.px(12) - side, r.top + p.px(12), side, p.px(20));
        p.fill(tag, 6, Some(argb(&th.accent_soft, 255)), None);
        p.text(CAPTION, tag, badge, &th.accent, CENTER);
    }
    // An engine that cannot play says why in place of its description, which has room for it.
    let why = Some(&snap.playback.engine_note).filter(|why| rec.active && m.group == lx_contract::PluginGroup::AudioEngine && !why.is_empty());
    let (about, colour) = why.map_or((&m.description, &th.text_secondary), |why| (why, &th.accent));
    p.text(SMALL, rc(x, r.top + p.px(36), w, p.px(42)), about, colour, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    let script = snap.scripts.iter().find(|s| s.id == m.id);
    let (note, bad) = if m.id == lx_contract::MPV_ENGINE && !snap.mpv.note.is_empty() { (snap.mpv.note.clone(), snap.mpv.failed) } else { state(rec, script) };
    p.text(CAPTION, rc(x, r.top + p.px(82), w, p.px(18)), &note, if bad { &th.accent } else { &th.text_muted }, LEFT);

    let row = |p: &Pane, x: i32, w: i32| rc(x, r.bottom - p.px(38), w, p.px(26));
    let (label, action) = if exclusive {
        (if rec.active { "使用中" } else { "使用" }, HitAction::ActivatePlugin(m.id.clone()))
    } else {
        (if on { "已启用" } else { "启用" }, HitAction::TogglePlugin(m.id.clone()))
    };
    let first = row(p, x, p.px(74));
    p.button(first, label, if on { Tone::Primary } else { Tone::Plain }, Some(action));
    let edit = row(p, first.right + p.px(8), p.px(74));
    p.button(edit, if script.is_some() || m.config["script_file"].is_string() { "编辑脚本" } else { "编辑" }, Tone::Plain, Some(HitAction::EditAnyPlugin(m.id.clone())));
    let mut left = edit.right + p.px(8);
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
    let own = rec.is_overridden || !rec.built_in;
    if own && left < r.right - p.px(42) {
        let more = rc(r.right - p.px(42), r.bottom - p.px(39), p.px(30), p.px(28));
        p.icon(more, AppleIcon::More, false, HitAction::Later(PostAction::PluginMenu(m.id.clone())));
    }
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let th = p.th;
    let all = p.area;
    let line = p.hairline();
    p.fill(rc(all.left + p.px(SIDE) - 1, all.top, 1, all.bottom - all.top), 0, Some(line), None);
    p.text(HEADING, rc(all.left + p.px(20), all.top + p.px(18), p.px(SIDE - 30), p.px(26)), "插件中心", &th.text_primary, LEFT);
    let mut y = all.top + p.px(56);
    for group in snap.sidebar_groups.iter() {
        let r = rc(all.left + p.px(10), y, p.px(SIDE - 20), p.px(32));
        let on = p.st.plugin_group == group.id && p.st.plugin_query.is_empty();
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
        if on || hover {
            p.fill(r, 8, Some(argb(if on { &th.accent_soft } else { &th.bg_surface_hover }, if on { 255 } else { 150 })), None);
        }
        let color = if on { &th.accent } else { &th.text_secondary };
        p.text(if on { BOLD } else { BODY }, rc(r.left + p.px(12), y, p.px(SIDE - 76), p.px(32)), &group.label, color, LEFT);
        p.text(CAPTION, rc(r.right - p.px(48), y, p.px(38), p.px(32)), &format!("{}/{}", group.enabled_count, group.total_count), &th.text_muted, RIGHT);
        p.hit(r, HitAction::SwitchPluginGroup(group.id.clone()));
        y += p.px(35);
    }

    y += p.px(8);
    for (label, action) in [("查找插件…", PostAction::FindPlugin), ("开发说明", PostAction::PluginGuide)] {
        let r = rc(all.left + p.px(10), y, p.px(SIDE - 20), p.px(32));
        if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
            p.fill(r, 8, Some(argb(&th.bg_surface_hover, 150)), None);
        }
        p.text(BODY, rc(r.left + p.px(12), y, p.px(SIDE - 40), p.px(32)), label, &th.accent, LEFT);
        p.hit(r, HitAction::Later(action));
        y += p.px(35);
    }

    let query = p.st.plugin_query.clone();
    let group = p.st.plugin_group.clone();
    let info = snap.sidebar_groups.iter().find(|g| g.id == group);
    p.area = RECT { left: all.left + p.px(SIDE + 22), top: all.top + p.px(14), right: all.right - p.px(22), bottom: all.bottom };
    let (left, top, right) = (p.area.left, p.area.top, p.area.right);
    let mut x = right;
    let mut buttons = vec![("刷新", Tone::Plain, HitAction::ReloadPlugins), ("打开目录", Tone::Plain, HitAction::OpenPluginsFolder)];
    match group.as_str() {
        "source" => buttons.push(("管理音源", Tone::Primary, HitAction::SwitchPage("sources".into()))),
        "audio-engine" => {}
        _ => buttons.push(("新建插件", Tone::Primary, HitAction::Later(PostAction::NewPlugin(group.clone())))),
    }
    for (label, tone, action) in buttons {
        let w = p.chip_width(label);
        x -= w;
        p.button(rc(x, top + p.px(3), w, p.px(28)), label, tone, Some(action));
        x -= p.px(8);
    }
    let title = if query.is_empty() { info.map_or("插件", |g| &g.label).to_string() } else { format!("“{query}”") };
    p.text(TITLE, rc(left, top, x - left, p.px(34)), &title, &th.text_primary, LEFT);
    let note = match group.as_str() {
        _ if !query.is_empty() => "全部插件里名称或说明符合的",
        "source" => "各平台可以逐个开关，音源脚本在「管理音源」里排序和测试",
        "language" => "同一时间使用其中一个。编辑后保存，立即生效；没有译文的内容保持原样",
        "theme" | "layout" | "audio-engine" => "同一时间使用其中一个。编辑后保存，立即生效",
        _ => "可以用 JavaScript 开发自己的插件。编辑后保存，立即生效",
    };
    p.text(CAPTION, rc(left, top + p.px(36), right - left, p.px(18)), note, &th.text_muted, LEFT);
    p.area.top = top + p.px(66);

    let mut members = snap.plugins.iter().filter(|r| if query.is_empty() { r.manifest.group.id() == group } else { found(r, &query) }).collect::<Vec<_>>();
    // Those of the user first.
    members.sort_by_key(|r| r.built_in);
    let columns = if p.width() >= p.px(540) { 2 } else { 1 };
    let wide = (p.width() - p.px(GAP) * (columns - 1)) / columns;
    let step = p.px(CARD + GAP);
    let from = p.scroll((members.len() as i32 + columns - 1) / columns * step + p.px(4));
    if members.is_empty() {
        p.text(SMALL, rc(left, from, right - left, p.px(28)), "没有找到插件", &th.text_secondary, LEFT);
    }
    for (i, rec) in members.into_iter().enumerate() {
        let i = i as i32;
        let r = rc(left + i % columns * (wide + p.px(GAP)), from + i / columns * step, wide, p.px(CARD));
        card(&mut p, snap, rec, r, rec.manifest.group.is_exclusive());
    }
    p.end_scroll();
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
/// The guide lies beside the plugins as a text.
pub(super) unsafe fn guide(h: HWND) {
    if let Some(snap) = picked::state() {
        run_post_action(h, PostAction::OpenInEditor(Path::new(&snap.plugins_dir).join(lx_kernel::GUIDE_FILE)));
    }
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
    if let Some(rel) = rec.manifest.source_path.as_ref().filter(|_| rec.manifest.config["script_file"].is_string()) {
        items.push(Do("编辑清单…".into(), HitAction::Later(PostAction::OpenInEditor(Path::new(&snap.plugins_dir).join(rel)))));
    }
    items.push(Line);
    if rec.is_overridden {
        items.push(Do("恢复默认".into(), HitAction::Run(KernelCommand::ResetPluginOverride { plugin_id: id.into() })));
    } else {
        items.push(Do("删除插件…".into(), HitAction::Later(PostAction::Confirm(Box::new(Confirm {
            title: "删除插件",
            text: format!("删除「{}」？文件会移到插件目录的 .removed 文件夹。", rec.manifest.name),
            button: "删除",
            command: KernelCommand::RemoveUserPlugin { plugin_id: id.into() },
        })))));
    }
    tray::choose(h, items);
}
pub(super) unsafe fn log(h: HWND, id: &str) {
    let Some(snap) = picked::state() else { return };
    let Some(script) = snap.scripts.iter().find(|s| s.id == id) else { return };
    let last = &script.log[script.log.len().saturating_sub(12)..];
    let text = if last.is_empty() { "还没有输出。脚本里用 console.log 输出内容。".into() } else { last.join("\n") };
    form::show(h, "插件日志", &text, "关闭", vec![], &|_| Result::Ok(()));
}
/// Asks for a name and makes a plugin that already does something.
pub(super) unsafe fn create(h: HWND, group: &str) {
    let Some(snap) = picked::state() else { return };
    let field = form::Field::new("名称", "我的插件", form::Kind::Text);
    let note = "会生成一个可以直接运行的模板，点「编辑」修改";
    let check = |v: &[String]| if v[0].trim().is_empty() { Err("请填写名称".to_string()) } else { Result::Ok(()) };
    let Some(name) = form::show(h, "新建插件", note, "新建", vec![field], &check).and_then(|mut v| v.pop()) else { return };
    let free = |n: &u32| {
        let end = format!(".my-{n}");
        !snap.plugins.iter().any(|r| r.manifest.id.ends_with(&end))
    };
    let slug = format!("my-{}", (1..).find(free).unwrap_or(1));
    tray::run(h, KernelCommand::CreateUserPlugin { group_id: group.into(), slug, name: name.trim().into() });
}
