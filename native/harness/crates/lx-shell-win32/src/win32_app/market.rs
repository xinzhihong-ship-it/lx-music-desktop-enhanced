//! The market in the plugin centre, and plugins from files and addresses. What a package may do is shown
//! before it is installed.
use super::*;
use kit::{Pane, Tone, CAPTION, CENTER, LEFT, SMALL, TITLE};
use lx_contract::{ArrivedDto, MarketAction, MarketEntryDto, MARKET, PACKAGE_ENDING};
use std::cell::Cell;

pub(super) const GROUP: &str = "market";
const CARD: i32 = 150;
const GAP: i32 = 12;
const BOLD: usize = 2;
const FILTER: &str = "插件包 (*.lxplugin;*.zip;*.json)\0*.lxplugin;*.zip;*.json\0所有文件 (*.*)\0*.*\0\0";

#[derive(Clone)]
pub(super) enum Do {
    Open,
    More,
    Import,
    File,
    Address,
    Another,
    Usual,
    Install(String),
    About(String),
    Item(String),
    /// Asks about what waits.
    Ask,
    Submit,
    Pack(String),
    HandIn(String),
}
pub(super) fn later(what: Do) -> HitAction {
    HitAction::Later(PostAction::Market(what))
}
fn command(action: MarketAction) -> KernelCommand {
    KernelCommand::Market { action }
}

thread_local! {
    /// This window asked for a package and shows the question when it is there.
    static MINE: Cell<bool> = const { Cell::new(false) };
}

fn size(n: u64) -> String {
    if n < 1024 * 100 { format!("{} KB", (n / 1024).max(1)) } else { format!("{:.1} MB", n as f64 / 1_048_576.0) }
}
fn web(url: &str) -> bool {
    url.starts_with("https://")
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot, query: &str) {
    let th = p.th;
    let m = &snap.market;
    let on = tray::enabled(snap, MARKET);
    let (left, top, right) = (p.area.left, p.area.top, p.area.right);
    let mut x = right;
    let mut buttons = vec![("导入…", Tone::Primary, later(Do::Import))];
    if on {
        buttons.insert(0, ("刷新", Tone::Plain, HitAction::Run(command(MarketAction::Refresh { quiet: false }))));
        buttons.insert(0, ("更多", Tone::Plain, later(Do::More)));
    }
    for (label, tone, action) in buttons {
        let w = p.chip_width(label);
        x -= w;
        p.button(rc(x, top + p.px(3), w, p.px(28)), label, tone, Some(action));
        x -= p.px(8);
    }
    p.text(TITLE, rc(left, top, x - left, p.px(34)), if m.name.is_empty() { "插件市场" } else { &m.name }, &th.text_primary, LEFT);
    p.text(CAPTION, rc(left, top + p.px(36), right - left, p.px(18)), "安装前会写明插件访问哪些网站、要不要运行程序。插件运行在播放器的沙盒里，接触不到文件和系统", &th.text_muted, LEFT);
    p.area.top = top + p.px(66);
    let line = |p: &mut Pane, text: &str, label: &str, action: HitAction| {
        let r = rc(left, p.area.top, right - left, p.px(48));
        p.card(r);
        let w = p.chip_width(label);
        p.text(SMALL, rc(r.left + p.px(14), r.top, r.right - r.left - w - p.px(40), p.px(48)), text, &th.text_primary, LEFT);
        p.button(rc(r.right - w - p.px(12), r.top + p.px(11), w, p.px(26)), label, Tone::Primary, Some(action));
        p.area.top = r.bottom + p.px(GAP);
    };
    if !on {
        line(&mut p, "插件市场已停用", "启用插件", HitAction::TogglePlugin(MARKET.into()));
        return;
    }
    if let Some(w) = m.waiting.as_ref().filter(|_| !MINE.get()) {
        line(&mut p, &w.plugins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("、"), "查看并安装…", later(Do::Ask));
    }
    if !m.busy.is_empty() && !m.items.iter().any(|i| i.item.id == m.busy) {
        line(&mut p, "正在下载插件…", "取消", HitAction::Run(command(MarketAction::Cancel)));
    }
    let words = query.to_lowercase();
    let mut items: Vec<&MarketEntryDto> = m.items.iter().filter(|i| [&i.item.name, &i.item.description, &i.item.author, &i.item.id, &i.kind].iter().any(|t| t.to_lowercase().contains(&words))).collect();
    items.sort_by_key(|i| !i.update);
    if items.is_empty() {
        let text = match m.state.as_str() {
            "failed" if m.address.is_empty() => "插件市场还没有开放，或者暂时连不上",
            "failed" => "连不上这个插件市场",
            "ready" if !words.is_empty() => "没有找到这样的插件",
            "ready" => "这个市场里还没有插件",
            _ => "正在读取插件市场…",
        };
        p.text(SMALL, rc(left, p.area.top, right - left, p.px(24)), text, &th.text_secondary, LEFT);
        p.text(CAPTION, rc(left, p.area.top + p.px(24), right - left, p.px(20)), &m.error, &th.text_muted, LEFT);
        return;
    }
    let columns = if p.width() >= p.px(540) { 2 } else { 1 };
    let wide = (p.width() - p.px(GAP) * (columns - 1)) / columns;
    let step = p.px(CARD + GAP);
    let from = p.scroll((items.len() as i32 + columns - 1) / columns * step + p.px(4));
    for (i, item) in items.into_iter().enumerate() {
        let i = i as i32;
        let r = rc(left + i % columns * (wide + p.px(GAP)), from + i / columns * step, wide, p.px(CARD));
        card(&mut p, item, r, m.busy == item.item.id);
    }
    p.end_scroll();
}

unsafe fn card(p: &mut Pane, e: &MarketEntryDto, r: RECT, busy: bool) {
    if !p.visible(&r) {
        return;
    }
    let th = p.th;
    let i = &e.item;
    p.card(r);
    let (x, w) = (r.left + p.px(14), r.right - r.left - p.px(28));
    let side = p.chip_width(&e.kind) - p.px(8);
    p.plain(BOLD, rc(x, r.top + p.px(11), w - side - p.px(6), p.px(22)), &i.name, &th.text_primary, LEFT);
    let tag = rc(r.right - p.px(12) - side, r.top + p.px(12), side, p.px(20));
    let fill = p.tint(false);
    p.fill(tag, 99, Some(fill), None);
    p.text(CAPTION, tag, &e.kind, &th.text_secondary, CENTER);
    p.plain(SMALL, rc(x, r.top + p.px(36), w, p.px(42)), &i.description, &th.text_secondary, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    let version = if e.update { format!("{} → {}", e.installed, i.version) } else { i.version.clone() };
    let facts = [if busy { language::say("正在下载…").into_owned() } else { version }, i.author.clone(), size(i.size), i.updated.clone()];
    p.plain(CAPTION, rc(x, r.top + p.px(82), w, p.px(18)), &facts.into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join(" · "), &th.text_muted, LEFT);
    let row = |p: &Pane, x: i32, w: i32| rc(x, r.bottom - p.px(38), w, p.px(26));
    let get = || Some(later(Do::Install(i.id.clone())));
    let (label, tone, action) = match () {
        _ if busy => ("取消", Tone::Plain, Some(HitAction::Run(command(MarketAction::Cancel)))),
        _ if e.too_old => ("播放器版本太旧", Tone::Plain, None),
        _ if e.update => ("更新", Tone::Primary, get()),
        _ if !e.installed.is_empty() => ("已安装", Tone::Plain, None),
        _ => ("安装", Tone::Primary, get()),
    };
    let first = row(p, x, p.chip_width(label).max(p.px(74)));
    p.button(first, label, tone, action);
    let about = row(p, first.right + p.px(8), p.px(74));
    p.button(about, "详情", Tone::Plain, Some(later(Do::About(i.id.clone()))));
    p.icon(rc(r.right - p.px(42), r.bottom - p.px(39), p.px(30), p.px(28)), AppleIcon::More, false, later(Do::Item(i.id.clone())));
}

pub(super) unsafe fn act(h: HWND, what: Do) {
    let run = |action| tray::run(h, command(action));
    let find = |id: &str| picked::state().and_then(|s| s.market.items.iter().find(|i| i.item.id == *id).cloned());
    match what {
        Do::Open => {
            STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
                (st.page, st.plugin_group) = ("plugins".into(), GROUP.into());
                st.plugin_query.clear();
                (st.hub_pick, st.scroll_y) = (false, 0);
            });
            if picked::state().is_some_and(|s| tray::enabled(&s, MARKET)) {
                run(MarketAction::Refresh { quiet: true });
            }
            InvalidateRect(h, null(), 0);
        }
        Do::More => {
            let own = picked::state().is_some_and(|s| !s.market.address.is_empty());
            let mut items = vec![tray::Item::Do("提交我的插件…".into(), later(Do::Submit)), tray::Item::Do("更换市场地址…".into(), later(Do::Another))];
            if own {
                items.push(tray::Item::Do("换回默认的市场".into(), later(Do::Usual)));
            }
            tray::choose(h, items);
        }
        Do::Import => _ = tray::choose(h, vec![tray::Item::Do("从文件…".into(), later(Do::File)), tray::Item::Do("从网址…".into(), later(Do::Address))]),
        Do::File => {
            if let Some(path) = pick_single_file(h, "选择插件包", FILTER, false, PACKAGE_ENDING) {
                run(MarketAction::Import { url: String::new(), path });
                ask(h);
            }
        }
        Do::Address => {
            let check = |v: &[String]| if web(v[0].trim()) || v[0].trim().starts_with("http://") { Result::Ok(()) } else { Err("请输入以 https:// 开头的地址".into()) };
            let fields = vec![form::Field::new("插件包的网址", "", form::Kind::Text)];
            if let Some(url) = form::show(h, "从网址导入插件", "下载后会先写明它能做什么，确认以后才安装。", "下载", fields, &check).and_then(|mut v| v.pop()) {
                MINE.set(true);
                run(MarketAction::Import { url, path: String::new() });
            }
        }
        Do::Another => {
            let now = picked::state().map(|s| s.market.address.clone()).unwrap_or_default();
            let fields = vec![form::Field::new("市场地址", now, form::Kind::Text)];
            if let Some(url) = form::show(h, "更换插件市场", "一个 index.json 的网址，留空用默认的市场。", "确定", fields, &|_| Result::Ok(())).and_then(|mut v| v.pop()) {
                run(MarketAction::Address { url });
            }
        }
        Do::Usual => run(MarketAction::Address { url: String::new() }),
        Do::Install(id) => {
            MINE.set(true);
            run(MarketAction::Install { id });
        }
        Do::About(id) => {
            let Some(e) = find(&id) else { return };
            let (i, say) = (&e.item, language::say);
            let hosts = if i.hosts.is_empty() { say("不联网").into_owned() } else { i.hosts.join("\n") };
            let facts = [("版本", &i.version), ("作者", &i.author), ("许可证", &i.license), ("更新日期", &i.updated), ("更新内容", &i.news), ("访问的网站", &hosts), ("运行程序", &i.programs.join("\n")), ("需要播放器", &i.player)];
            let text = facts.iter().filter(|f| !f.1.is_empty()).map(|(name, value)| format!("{}{}{value}", say(name), if value.contains('\n') { ":\n" } else { ": " })).collect::<Vec<_>>().join("\n");
            form::show(h, &i.name, &format!("{}\n\n{text}", i.description), "好", vec![], &|_| Result::Ok(()));
        }
        Do::Item(id) => {
            let Some(e) = find(&id) else { return };
            let mut items = vec![tray::Item::Do("查看详情".into(), later(Do::About(id.clone())))];
            if web(&e.item.homepage) {
                items.push(tray::Item::Do("打开主页".into(), HitAction::OpenWebUrl(e.item.homepage.clone())));
            }
            if !e.installed.is_empty() {
                items.push(tray::Item::Line);
                items.push(tray::Item::Do("重新安装".into(), later(Do::Install(id.clone()))));
                items.push(tray::Item::Do("卸载…".into(), HitAction::Later(PostAction::Confirm(Box::new(kit::Confirm {
                    title: "删除插件",
                    text: format!("删除「{}」？文件会移到插件目录的 .removed 文件夹。", e.item.name),
                    button: "删除",
                    command: KernelCommand::RemoveUserPlugin { plugin_id: id },
                })))));
            }
            tray::choose(h, items);
        }
        Do::Ask => ask(h),
        Do::Submit => {
            let Some(snap) = picked::state() else { return };
            let own: Vec<_> = snap.plugins.iter().filter(|r| can_pack(r)).map(|r| tray::Item::Do(r.manifest.name.clone(), later(Do::HandIn(r.manifest.id.clone())))).collect();
            if own.is_empty() {
                form::show(h, "还没有可以提交的插件", "先在插件中心新建一个插件，或者导入一个。", "好", vec![], &|_| Result::Ok(()));
                return;
            }
            tray::choose(h, own);
        }
        Do::Pack(id) => _ = pack(h, &id),
        Do::HandIn(id) => {
            let Some(snap) = picked::state() else { return };
            let page = snap.market.submit.clone();
            let say = language::say;
            let how = if web(&page) {
                ["先保存插件包，得到一个 .lxplugin 文件", "在打开的 GitHub 页面登录，把文件拖进去，填一句说明，点 Propose changes", "自动检查通过、有人看过之后就会上架"].iter().enumerate().map(|(i, line)| format!("{}. {}", i + 1, say(line))).collect::<Vec<_>>().join("\n")
            } else {
                say("这个市场没有开放提交，可以把文件直接发给别人，用「导入」安装").into_owned()
            };
            let note = format!("{how}\n\n{}", say("插件包里是脚本和清单，不含你的设置和账号。脚本里如果写了密钥，请先删掉。"));
            if form::show(h, "提交到插件市场", &note, "保存插件包…", vec![], &|_| Result::Ok(())).is_some() && pack(h, &id) && web(&page) {
                run_post_action(h, PostAction::OpenUrl(page));
            }
        }
    }
}
pub(super) fn can_pack(r: &lx_contract::PluginRecord) -> bool {
    !r.built_in && r.manifest.group != lx_contract::PluginGroup::Source
}
unsafe fn pack(h: HWND, id: &str) -> bool {
    let Some(name) = tray::kernel().map(|k| k.lock().unwrap_or_else(|e| e.into_inner()).package_name(id)) else { return false };
    let Some(target_path) = pick_file_named(h, "保存插件包", "插件包 (*.lxplugin)\0*.lxplugin\0\0", true, PACKAGE_ENDING, &name) else { return false };
    tray::run(h, command(MarketAction::Pack { plugin_id: id.into(), target_path }));
    true
}

/// With every tick: the package this window asked for is here, or will not come.
pub(super) unsafe fn settle(h: HWND) {
    if !MINE.get() {
        return;
    }
    let Some(snap) = picked::state() else { return };
    if snap.market.waiting.is_some() {
        ask(h);
    } else if snap.market.busy.is_empty() {
        MINE.set(false);
    }
}
fn about(w: &ArrivedDto) -> String {
    let say = |t: &str| language::say(t).into_owned();
    let mut all = Vec::new();
    for p in &w.plugins {
        let mut text = Vec::new();
        if w.plugins.len() > 1 {
            text.push(format!("{} {}", p.name, p.version));
        }
        if !p.description.is_empty() {
            text.push(p.description.clone());
        }
        let version = if p.replaces.is_empty() { p.version.clone() } else { format!("{} → {}", p.replaces, p.version) };
        text.extend([("版本", version), ("作者", p.author.clone()), ("分类", say(&p.kind))].into_iter().filter(|f| !f.1.is_empty()).map(|(name, value)| format!("{}: {value}", say(name))));
        let hosts: Vec<String> = p.hosts.iter().map(|h| if p.new_hosts.contains(h) { format!("{h} ({})", say("新增")) } else { h.clone() }).collect();
        text.push(format!("{}: {}", say("访问的网站"), if hosts.is_empty() { say("不联网") } else { hosts.join(", ") }));
        if !p.commands.is_empty() {
            text.push(format!("{}: {}", say("额外的权限"), p.commands.join(", ")));
        }
        if !p.programs.is_empty() {
            text.push(format!("{}: {}\n{}", say("运行程序"), p.programs.join(", "), say("程序能读写你的文件，也能上网。装好后还要你再允许一次才会运行。")));
        }
        all.push(text.join("\n"));
    }
    all.push(say(if w.checked { "内容与市场登记的一致。" } else { "这个插件不是从市场来的，没有人审核过。只安装你信任的来源。" }));
    all.join("\n\n")
}
unsafe fn ask(h: HWND) {
    // The form runs a loop of its own, in which the ticks go on.
    MINE.set(false);
    let Some(w) = picked::state().and_then(|s| s.market.waiting.clone()) else { return };
    let news = w.plugins.iter().all(|p| !p.replaces.is_empty());
    let title = match w.plugins.as_slice() {
        [one] => format!("{}「{}」？", if news { "更新" } else { "安装" }, one.name),
        all => format!("安装这 {} 个插件？", all.len()),
    };
    let yes = form::show(h, &title, &about(&w), if news { "更新" } else { "安装" }, vec![], &|_| Result::Ok(())).is_some();
    tray::run(h, command(if yes { MarketAction::Confirm } else { MarketAction::Cancel }));
}
