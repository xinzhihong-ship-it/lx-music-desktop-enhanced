//! The market in the plugin centre, and plugins from files and addresses. What a package may do is shown
//! before it is installed.
use super::*;
use kit::{Pane, Tone, BODY, CAPTION, CENTER, LEFT, SMALL, TITLE};
use lx_contract::{ArrivedDto, LineDto, MarketAction, MarketDto, MarketEntryDto, MARKET, PACKAGE_ENDING};
use std::cell::Cell;

pub(super) const GROUP: &str = "market";
const CARD: i32 = 150;
const GAP: i32 = 12;
const BOLD: usize = 2;
const FILTER: &str = "插件包 (*.lxplugin;*.zip;*.json;*.js)\0*.lxplugin;*.zip;*.json;*.js\0所有文件 (*.*)\0*.*\0\0";

#[derive(Clone)]
pub(super) enum Do {
    Open,
    /// The ways to files on GitHub, or back to the plugins.
    Lines(bool),
    OpenLines,
    NewLine,
    /// All plugins, those that are here, those that are not, or those that have a new version.
    Show(u8),
    Order(u8),
    /// Where a plugin is shown.
    Place(String),
    More,
    Import,
    /// From a file, into this category of the user or none.
    File(String),
    Address,
    Another,
    Usual,
    Install(String),
    UpdateAll,
    /// The list of those that have a new version.
    New,
    /// What to do about new versions.
    News,
    About(String),
    Item(String),
    /// Asks about what waits.
    Ask,
    Submit,
    Pack(String),
    /// Whether it is fit to be given to others.
    Check(String),
    /// Name, author, description and version.
    Facts(String),
    ForAi,
    McpAddress,
    WholeGuide,
    HandIn(String),
}
pub(super) const NEWS: [(&str, &str); 3] = [("auto", "自动更新"), ("tell", "先问我"), ("off", "不检查")];
pub(super) const SOURCE_NEWS: [(&str, &str); 3] = [("auto", "自动更新"), ("tell", "只提醒"), ("off", "不检查")];
pub(super) fn later(what: Do) -> HitAction {
    HitAction::Later(PostAction::Market(what))
}
fn command(action: MarketAction) -> KernelCommand {
    KernelCommand::Market { action }
}

thread_local! {
    /// This window asked for a package and shows the question when it is there.
    static MINE: Cell<bool> = const { Cell::new(false) };
    static SHOW: Cell<u8> = const { Cell::new(0) };
    static ORDER: Cell<u8> = const { Cell::new(0) };
    static LINES: Cell<bool> = const { Cell::new(false) };
}

/// What `SHOW` is for those that have a new version.
const NEW: u8 = 3;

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
    if on && LINES.get() {
        return lines(p, m);
    }
    let (left, top, right) = (p.area.left, p.area.top, p.area.right);
    let mut x = right;
    let mut buttons = vec![("导入…", Tone::Primary, later(Do::Import))];
    if on {
        buttons.insert(0, (if m.state == "loading" { "正在检查…" } else { "检查更新" }, Tone::Plain, HitAction::Run(command(MarketAction::Check))));
        buttons.insert(0, ("线路…", Tone::Plain, later(Do::Lines(true))));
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
    if m.updating > 0 {
        line(&mut p, &format!("正在更新插件，还剩 {} 个", m.updating), "取消", HitAction::Run(command(MarketAction::Cancel)));
    } else if m.updates > 0 && m.state == "ready" {
        line(&mut p, &format!("{} 个插件有新版本", m.updates), "全部更新", later(Do::UpdateAll));
    }
    let words = query.to_lowercase();
    let mut items: Vec<&MarketEntryDto> = m.items.iter().filter(|i| [&i.item.name, &i.item.description, &i.item.author, &i.item.id, &i.kind].iter().any(|t| t.to_lowercase().contains(&words))).collect();
    let order = ORDER.get();
    let metric = |i: &MarketEntryDto| if order == 1 { i.item.downloads_7d } else { i.item.downloads };
    match order {
        1 | 2 => items.sort_by(|a, b| metric(b).cmp(&metric(a)).then_with(|| b.item.updated.cmp(&a.item.updated)).then_with(|| a.item.id.cmp(&b.item.id))),
        3 => items.sort_by(|a, b| b.item.updated.cmp(&a.item.updated)),
        4 => items.sort_by(|a, b| a.item.name.cmp(&b.item.name)),
        _ => items.sort_by_key(|i| (!i.update, !i.installed.is_empty())),
    }
    // Everything else that is here: what came with the player, and what the user made or brought.
    let group = |r: &lx_contract::PluginRecord| snap.sidebar_groups.iter().find(|g| g.id == r.manifest.group.id());
    let fits = |r: &&lx_contract::PluginRecord| {
        let d = &r.manifest;
        [&d.name, &d.description, &d.author, &d.id].iter().any(|t| t.to_lowercase().contains(&words)) || group(r).is_some_and(|g| g.label.to_lowercase().contains(&words))
    };
    let others: Vec<_> = snap.plugins.iter().filter(|r| !m.items.iter().any(|i| i.item.id == r.manifest.id)).filter(fits).collect();
    let away: Vec<_> = snap.uninstalled.iter().filter(fits).collect();
    let (mut official, mut own): (Vec<_>, Vec<_>) = others.iter().copied().partition(|r| r.built_in);
    if order == 4 {
        for group in [&mut official, &mut own] {
            group.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        }
    }
    let here = items.iter().filter(|i| !i.installed.is_empty()).count() + others.len();
    let all = items.len() + others.len() + away.len();
    let show = SHOW.get();
    let news = items.iter().filter(|i| i.update).count();
    let mut tabs = vec![("全部", all, 0), ("已安装", here, 1), ("未安装", all - here, 2)];
    if news > 0 || show == NEW {
        tabs.insert(1, ("可更新", news, NEW));
    }
    let tabs: Vec<_> = tabs.into_iter().map(|(label, n, i)| (format!("{} {n}", language::say(label)), show == i, later(Do::Show(i)))).collect();
    p.segments(left, p.area.top, &tabs);
    p.area.top += p.px(42);
    items.retain(|i| if show == NEW { i.update } else { show == 0 || i.installed.is_empty() == (show == 2) });
    let sorts: Vec<_> = ["默认", "近7天热门", "下载量", "更新", "名称"].into_iter().zip(0u8..).map(|(name, n)| (name.to_string(), order == n, later(Do::Order(n)))).collect();
    p.segments(left, p.area.top, &sorts);
    p.area.top += p.px(38);
    if matches!(order, 1 | 2) {
        let source = if m.local_stats { "本机统计，含更新" } else { "市场统计" };
        let note = if items.iter().any(|i| metric(i).unwrap_or(0) > 0) { "仅统计社区插件" } else { "暂无可排名的下载记录" };
        p.text(CAPTION, rc(left, p.area.top, right - left, p.px(20)), &format!("{source} · {note}"), &th.text_muted, LEFT);
        p.area.top += p.px(24);
    }
    let (official, own) = if show == 2 || show == NEW { Default::default() } else { (official, own) };
    let away = if show == 1 || show == NEW { Vec::new() } else { away };
    let parts = [
        if show == NEW { ("有新版本", "可以单独更新，也可以全部更新", items.len()) } else { ("社区插件", "由用户制作和提交，审核后上架", items.len()) },
        ("我的插件", "自己新建或导入的，只在这台设备上", own.len()),
        ("官方插件", "随播放器提供，跟着播放器一起更新，可以卸载和装回", away.len() + official.len()),
    ];
    let total = items.len() + own.len() + official.len() + away.len();
    if m.state != "ready" || total == 0 {
        let text = match m.state.as_str() {
            "failed" if m.address.is_empty() => "插件市场还没有开放，或者暂时连不上",
            "failed" => "连不上这个插件市场",
            "ready" if !words.is_empty() => "没有找到这样的插件",
            "ready" if show == NEW => "插件都是最新的",
            "ready" => "市场里的插件都已经安装了",
            _ => "正在读取插件市场…",
        };
        p.text(SMALL, rc(left, p.area.top, right - left, p.px(24)), text, &th.text_secondary, LEFT);
        if m.state == "failed" {
            p.text(CAPTION, rc(left, p.area.top + p.px(24), right - left - p.px(110), p.px(20)), &m.error, &th.text_muted, LEFT);
            p.button(rc(right - p.px(92), p.area.top + p.px(8), p.px(92), p.px(28)), "换线路…", Tone::Primary, Some(later(Do::Lines(true))));
            p.area.top += p.px(28);
        }
        p.area.top += p.px(30);
    }
    let columns = if p.width() >= p.px(540) { 2 } else { 1 };
    let wide = (p.width() - p.px(GAP) * (columns - 1)) / columns;
    let step = p.px(CARD + GAP);
    let head = p.px(38);
    let rows = |n: usize| (n as i32 + columns - 1) / columns;
    let mut y = p.scroll(parts.iter().filter(|t| t.2 > 0).map(|t| head + rows(t.2) * step + p.px(6)).sum::<i32>());
    let (gap, tall) = (p.px(GAP), p.px(CARD));
    for (n, (name, note, count)) in parts.into_iter().enumerate().filter(|t| t.1 .2 > 0) {
        p.text(BOLD, rc(left, y, p.px(150), p.px(28)), name, &th.text_primary, LEFT);
        let x = left + language::width(p.dc, p.st.fonts[BOLD], name) + p.px(12);
        p.text(CAPTION, rc(x, y + p.px(2), right - x, p.px(26)), &format!("{count}  ·  {}", language::say(note)), &th.text_muted, LEFT);
        y += head;
        for i in 0..count {
            let r = rc(left + i as i32 % columns * (wide + gap), y + i as i32 / columns * step, wide, tall);
            match n {
                0 => card(&mut p, snap, items[i], r, m.busy == items[i].item.id, i + 1),
                2 if i < away.len() => hub::away(&mut p, away[i], group(away[i]).map_or("", |g| g.label.as_str()), r),
                _ => {
                    let rec = if n == 1 { own[i] } else { official[i - away.len()] };
                    hub::card(&mut p, snap, rec, r, group(rec).is_some_and(|g| g.exclusive), true);
                }
            }
        }
        y += rows(count) * step + p.px(6);
    }
    p.end_scroll();
}

/// Which of them work differs from network to network, so the user has the last word.
unsafe fn lines(mut p: Pane, m: &MarketDto) {
    let th = p.th;
    let (left, top, right) = (p.area.left, p.area.top, p.area.right);
    let testing = m.lines.iter().any(|l| l.state == "testing");
    let mut x = right;
    let buttons = [
        ("完成", Tone::Plain, Some(later(Do::Lines(false)))),
        (if testing { "正在测速…" } else { "测速" }, Tone::Plain, (!testing).then(|| HitAction::Run(command(MarketAction::TestLines)))),
        ("添加线路…", Tone::Primary, Some(later(Do::NewLine))),
    ];
    for (label, tone, action) in buttons {
        let w = p.chip_width(label);
        x -= w;
        p.button(rc(x, top + p.px(3), w, p.px(28)), label, tone, action);
        x -= p.px(8);
    }
    p.text(TITLE, rc(left, top, x - left, p.px(34)), "下载线路", &th.text_primary, LEFT);
    let note = "插件市场放在 GitHub 上。连不上时自动换下面的镜像站，哪条先通就用哪条";
    p.text(CAPTION, rc(left, top + p.px(36), right - left, p.px(18)), note, &th.text_muted, LEFT);
    p.area.top = top + p.px(66);
    let step = p.px(58);
    let mut y = p.scroll(m.lines.len() as i32 * step + p.px(34));
    // Those of the user first.
    for l in m.lines.iter().filter(|l| l.own).chain(m.lines.iter().filter(|l| !l.own)) {
        let r = rc(left, y, right - left, step - p.px(8));
        y += step;
        if p.visible(&r) {
            line_row(&mut p, l, r, l.name == m.by);
        }
    }
    p.text(CAPTION, rc(left, y + p.px(4), right - left, p.px(20)), "镜像站由别人运营，随时可能失效。插件列表也从线路上读取，所以只添加你信任的镜像站", &th.text_muted, LEFT);
    p.end_scroll();
}
unsafe fn line_row(p: &mut Pane, l: &LineDto, r: RECT, used: bool) {
    let th = p.th;
    p.card(r);
    let mid = (r.top + r.bottom) / 2;
    p.switch(r.right - p.px(52), mid - p.px(11), l.on, HitAction::Run(command(MarketAction::SwitchLine { address: l.address.clone(), on: !l.on })));
    let mut x = r.right - p.px(64);
    let first = if l.first { String::new() } else { l.address.clone() };
    let mut buttons = vec![("优先", if l.first { Tone::Primary } else { Tone::Plain }, HitAction::Run(command(MarketAction::FirstLine { address: first })))];
    if l.own {
        buttons.push(("删除", Tone::Plain, HitAction::Later(PostAction::Confirm(Box::new(kit::Confirm {
            title: "删除线路",
            text: format!("删除线路「{}」？", l.name),
            button: "删除",
            command: command(MarketAction::RemoveLine { address: l.address.clone() }),
        })))));
    }
    for (label, tone, action) in buttons {
        let w = p.chip_width(label);
        x -= w;
        p.button(rc(x, mid - p.px(13), w, p.px(26)), label, tone, Some(action));
        x -= p.px(8);
    }
    let state = match l.state.as_str() {
        "testing" => "正在测试…".to_string(),
        "ok" => format!("{} 毫秒", l.ms),
        "failed" => "连不上".into(),
        _ if used => "正在使用".into(),
        _ => String::new(),
    };
    p.text(CAPTION, rc(x - p.px(90), r.top, p.px(84), r.bottom - r.top), &state, if l.state == "failed" { &th.accent } else { &th.text_secondary }, kit::RIGHT);
    let words = rc(r.left + p.px(14), r.top + p.px(6), x - p.px(100) - r.left, p.px(22));
    let ink = if l.on { &th.text_primary } else { &th.text_muted };
    if l.own { p.plain(BODY, words, &l.name, ink, LEFT) } else { p.text(BODY, words, &l.name, ink, LEFT) }
    p.plain(CAPTION, RECT { top: words.bottom - p.px(1), bottom: r.bottom - p.px(5), ..words }, &l.address, &th.text_muted, LEFT);
}

unsafe fn card(p: &mut Pane, snap: &KernelSnapshot, e: &MarketEntryDto, r: RECT, busy: bool, rank: usize) {
    if !p.visible(&r) {
        return;
    }
    let th = p.th;
    let i = &e.item;
    p.card(r);
    let (x, w) = (r.left + p.px(14), r.right - r.left - p.px(28));
    // Once it is here, the group it is shown in, which can be opened.
    let place = hub::places(snap, &i.id).next().filter(|_| !e.installed.is_empty());
    let kind = place.map_or(&e.kind, |g| &g.label);
    let side = p.chip_width(kind) - p.px(8);
    let status = if e.update { "可更新" } else if e.installed.is_empty() { "未安装" } else { "已安装" };
    let state = hub::badge(p, r, status, !e.installed.is_empty());
    let metric = match ORDER.get() { 1 => i.downloads_7d, 2 => i.downloads, _ => None };
    let name = if metric.unwrap_or(0) > 0 { format!("#{rank}  {}", i.name) } else { i.name.clone() };
    p.plain(BOLD, rc(x, r.top + p.px(11), w - side - state - p.px(12), p.px(22)), &name, &th.text_primary, LEFT);
    let tag = rc(r.right - p.px(18) - state - side, r.top + p.px(12), side, p.px(20));
    let hover = place.is_some() && p.st.hover_pt.is_some_and(|(x, y)| pt_in(&tag, x, y));
    let fill = if hover { argb(&th.accent_soft, 255) } else { p.tint(false) };
    p.fill(tag, 99, Some(fill), None);
    p.text(CAPTION, tag, kind, if hover { &th.accent } else { &th.text_secondary }, CENTER);
    if let Some(g) = place {
        p.hit(tag, HitAction::SwitchPluginGroup(g.id.clone()));
    }
    let news = Some(&i.news).filter(|n| SHOW.get() == NEW && !n.is_empty()).map(|n| format!("{}：{n}", language::say("更新内容")));
    p.plain(SMALL, rc(x, r.top + p.px(36), w, p.px(42)), news.as_ref().unwrap_or(&i.description), &th.text_secondary, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
    let version = if e.update { format!("{} → {}", e.installed, i.version) } else { i.version.clone() };
    // All versions together. What was only counted on this computer says little, so it is shown when it is asked for.
    let taken = metric.or(i.downloads.filter(|_| !snap.market.local_stats)).filter(|n| *n > 0);
    let count = taken.map(|n| language::say(&if ORDER.get() == 1 { format!("近 7 天 {n} 次") } else { format!("{n} 次下载") }).into_owned()).unwrap_or_default();
    let facts = [count, if busy { language::say("正在下载…").into_owned() } else { version }, if i.author.is_empty() { String::new() } else { format!("{}{}", language::say("作者："), i.author) }, size(i.size), i.updated.clone()];
    p.plain(CAPTION, rc(x, r.top + p.px(82), w, p.px(18)), &facts.into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>().join(" · "), &th.text_muted, LEFT);
    let row = |p: &Pane, x: i32, w: i32| rc(x, r.bottom - p.px(38), w, p.px(26));
    let get = || Some(later(Do::Install(i.id.clone())));
    let (label, tone, action) = match () {
        _ if busy => ("取消", Tone::Plain, Some(HitAction::Run(command(MarketAction::Cancel)))),
        _ if e.too_old => ("播放器版本太旧", Tone::Plain, None),
        _ if e.update => ("更新", Tone::Primary, get()),
        _ if !e.installed.is_empty() => match snap.plugins.iter().find(|r| r.manifest.id == i.id) {
            Some(rec) => hub::use_button(snap, rec),
            None => ("已安装", Tone::Plain, None),
        },
        _ => ("安装", Tone::Primary, get()),
    };
    let first = row(p, x, p.chip_width(label).max(p.px(74)));
    p.button(first, label, tone, action);
    let about = row(p, first.right + p.px(8), p.px(74));
    p.button(about, "详情", Tone::Plain, Some(later(Do::About(i.id.clone()))));
    if place.is_some() {
        let w = p.chip_width("移动到…");
        if about.right + p.px(8) + w < r.right - p.px(46) {
            p.button(row(p, about.right + p.px(8), w), "移动到…", Tone::Plain, Some(later(Do::Place(i.id.clone()))));
        }
    }
    p.icon(rc(r.right - p.px(42), r.bottom - p.px(39), p.px(30), p.px(28)), AppleIcon::More, false, later(Do::Item(i.id.clone())));
}

pub(super) unsafe fn act(h: HWND, what: Do) {
    let run = |action| tray::run(h, command(action));
    let find = |id: &str| picked::state().and_then(|s| s.market.items.iter().find(|i| i.item.id == *id).cloned());
    match what {
        Do::Lines(on) => {
            LINES.set(on);
            STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { st.scroll_y = 0 });
            if on && picked::state().is_some_and(|s| s.market.lines.iter().all(|l| l.state.is_empty())) {
                run(MarketAction::TestLines);
            }
            InvalidateRect(h, null(), 0);
        }
        Do::Order(order) => {
            ORDER.set(order);
            act(h, Do::Show(SHOW.get()));
        }
        Do::Show(what) => {
            SHOW.set(what);
            STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { st.scroll_y = 0 });
            InvalidateRect(h, null(), 0);
        }
        Do::OpenLines => {
            act(h, Do::Open);
            act(h, Do::Lines(true));
        }
        Do::NewLine => {
            let fields = vec![form::Field::new("镜像站的网址", "", form::Kind::Text)];
            let check = |v: &[String]| lx_contract::line_address(&v[0]).map(drop);
            let note = "粘贴 GitHub 镜像站的网址就行，例如 https://ghproxy.net 或 https://cdn.jsdmirror.com/gh。也可以用 {url}，或者 {repo}、{ref} 和 {path} 写出地址的样子。";
            if let Some(address) = form::show(h, "添加线路", note, "添加", fields, &check).and_then(|mut v| v.pop()) {
                run(MarketAction::AddLine { address });
            }
        }
        Do::Place(id) => {
            if let Some(snap) = picked::state() {
                tray::choose(h, hub::place_items(&snap, &id));
            }
        }
        Do::Open => {
            LINES.set(false);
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
            let mut items = vec![tray::Item::Do("提交我的插件…".into(), later(Do::Submit)), tray::Item::Do("下载线路…".into(), later(Do::Lines(true))), tray::Item::Do("插件有新版本时…".into(), later(Do::News)), tray::Item::Do("更换市场地址…".into(), later(Do::Another))];
            if own {
                items.push(tray::Item::Do("换回默认的市场".into(), later(Do::Usual)));
            }
            tray::choose(h, items);
        }
        Do::Import => _ = tray::choose(h, vec![tray::Item::Do("从文件…".into(), later(Do::File(String::new()))), tray::Item::Do("从网址…".into(), later(Do::Address))]),
        Do::File(group) => {
            if let Some(path) = pick_single_file(h, "选择插件包", FILTER, false, PACKAGE_ENDING) {
                let ids = || picked::state().map(|s| s.plugins.iter().map(|p| p.manifest.id.clone()).collect::<Vec<_>>()).unwrap_or_default();
                let before = ids();
                run(MarketAction::Import { url: String::new(), path });
                let named = ask(h);
                if !group.is_empty() {
                    for plugin_id in ids().into_iter().filter(|id| !before.contains(id) || named.contains(id)) {
                        tray::run(h, KernelCommand::Category { action: lx_contract::CategoryAction::Put { id: group.clone(), plugin_id, on: true } });
                    }
                }
            }
        }
        Do::Address => {
            let check = |v: &[String]| if web(v[0].trim()) || v[0].trim().starts_with("http://") { Result::Ok(()) } else { Err("请输入以 https:// 开头的地址".into()) };
            let fields = vec![form::Field::new("插件包或音源脚本的网址", "", form::Kind::Text)];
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
        Do::New => {
            act(h, Do::Open);
            act(h, Do::Show(NEW));
        }
        Do::UpdateAll => {
            MINE.set(true);
            run(MarketAction::UpdateAll);
        }
        Do::News => {
            let now = picked::state().map(|s| s.options.plugin_update.clone()).unwrap_or_default();
            tray::choose(h, NEWS.iter().map(|(id, name)| tray::Item::Do(format!("{}{}", language::say(name), if now == *id { "　✓" } else { "" }), HitAction::Run(tray::options(serde_json::json!({ "plugin_update": id }))))).collect());
        }
        Do::About(id) => {
            let Some(e) = find(&id) else { return };
            let (i, say) = (&e.item, language::say);
            let hosts = if i.hosts.is_empty() { say("不联网").into_owned() } else { i.hosts.iter().map(|h| site(h)).collect::<Vec<_>>().join("\n") };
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
                if let Some(snap) = picked::state() {
                    items.push(tray::Item::Sub("移动到分类".into(), hub::place_items(&snap, &id)));
                }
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
        Do::Ask => _ = ask(h),
        Do::Submit => {
            let Some(snap) = picked::state() else { return };
            let own: Vec<_> = snap.plugins.iter().filter(|r| can_pack(r)).map(|r| tray::Item::Do(r.manifest.name.clone(), later(Do::HandIn(r.manifest.id.clone())))).collect();
            if own.is_empty() {
                form::show(h, "还没有可以提交的插件", "先在插件中心新建一个插件，或者导入一个插件、音源。", "好", vec![], &|_| Result::Ok(()));
                return;
            }
            tray::choose(h, own);
        }
        Do::Pack(id) => _ = pack(h, &id),
        Do::Check(id) => {
            let name = picked::state().and_then(|s| Some(s.plugins.iter().find(|r| r.manifest.id == id)?.manifest.name.clone())).unwrap_or_default();
            if let Some(told) = checked(h, &id) {
                form::show(h, &format!("检查「{name}」"), &told, "好", vec![], &|_| Result::Ok(()));
            }
        }
        Do::Facts(id) => _ = facts_of(h, &id, "保存"),
        Do::ForAi => {
            let mcp = STATE.with(|c| c.borrow().as_ref().and_then(|st| st.web_url.clone())).map(|u| format!("{}/mcp", u.trim_end_matches('/')));
            copied(h, &lx_contract::ai_request(mcp.as_deref()), "已复制，粘贴给 AI，在最后写上你要的功能");
        }
        Do::McpAddress => {
            let Some(url) = STATE.with(|c| c.borrow().as_ref().and_then(|st| st.web_url.clone())) else { return };
            let on = picked::state().is_some_and(|s| s.mcp_enabled);
            copied(h, &format!("{}/mcp", url.trim_end_matches('/')), if on { "已复制，填进 AI 工具的 MCP 设置" } else { "已复制。MCP 现在停用着，要在设置里开启" });
        }
        Do::WholeGuide => copied(h, lx_contract::PLUGIN_GUIDE, "已复制全文，可以直接交给 AI"),
        Do::HandIn(id) => {
            let Some(snap) = picked::state() else { return };
            let page = snap.market.submit.clone();
            // Nobody installs something without a name and a word about it.
            let bare = |m: &lx_contract::PluginManifest| m.group != lx_contract::PluginGroup::Source && (m.author.is_empty() || m.author == "User" || m.description.is_empty() || m.description.starts_with("用户新建插件"));
            if snap.plugins.iter().any(|r| r.manifest.id == id && bare(&r.manifest)) && !facts_of(h, &id, "下一步") {
                return;
            }
            let Some(told) = checked(h, &id) else { return };
            let say = language::say;
            let how = if web(&page) {
                ["先保存插件包，得到一个 .lxplugin 文件", "在打开的 GitHub 页面登录，把文件拖进去，填一句说明，点 Propose changes", "自动检查通过、有人看过之后就会上架"].iter().enumerate().map(|(i, line)| format!("{}. {}", i + 1, say(line))).collect::<Vec<_>>().join("\n")
            } else {
                say("这个市场没有开放提交，可以把文件直接发给别人，用「导入」安装").into_owned()
            };
            let note = format!("{how}\n\n{told}\n\n{}", say("插件、音源、主题，什么都可以提交。插件包里是脚本和清单，不含你的设置和账号。上架后所有人都能看到脚本，里面如果有只属于你的密钥，先删掉再交。"));
            if form::show(h, "提交到插件市场", &note, "保存插件包…", vec![], &|_| Result::Ok(())).is_some() && pack(h, &id) && web(&page) {
                run_post_action(h, PostAction::OpenUrl(page));
            }
        }
    }
}
unsafe fn copied(h: HWND, text: &str, news: &str) {
    if tray::copy(h, &text.replace("\r\n", "\n").replace('\n', "\r\n")) {
        if let Some(k) = tray::kernel() {
            k.lock().unwrap_or_else(|e| e.into_inner()).set_notice(news);
        }
        InvalidateRect(h, null(), 0);
    }
}
fn fail(why: String) {
    if let Some(k) = tray::kernel() {
        k.lock().unwrap_or_else(|e| e.into_inner()).set_notice(why);
    }
}
/// What the check says, in words.
unsafe fn checked(h: HWND, id: &str) -> Option<String> {
    let got = tray::kernel()?.lock().unwrap_or_else(|e| e.into_inner()).check_plugin(id);
    let c = match got {
        Result::Ok(c) => c,
        Err(e) => {
            fail(e);
            InvalidateRect(h, null(), 0);
            return None;
        }
    };
    let part = |name: &str, all: &[String]| (!all.is_empty()).then(|| format!("{}\n{}", language::say(name), all.iter().map(|t| format!("· {}", language::say(t))).collect::<Vec<_>>().join("\n")));
    let mut parts: Vec<String> = [part("要先改好", &c.problems), part("建议", &c.advice)].into_iter().flatten().collect();
    if parts.is_empty() {
        parts.push(language::say("没有发现问题").into_owned());
    }
    parts.push(language::say(&format!("{} 个文件，共 {}", c.files, size(c.size))).into_owned());
    Some(parts.join("\n\n"))
}
/// Asks for what others see before they install it. False if the user left.
unsafe fn facts_of(h: HWND, id: &str, yes: &str) -> bool {
    let Some(kernel) = tray::kernel() else { return false };
    let read = || -> Result<(String, serde_json::Value), String> {
        let mut k = kernel.lock().unwrap_or_else(|e| e.into_inner());
        let path = k.execute(KernelCommand::ForkPluginForEdit { plugin_id: id.into() })?;
        let text = k.read_plugin_source(&path)?;
        Result::Ok((path, serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?))
    };
    let (path, mut m) = match read() {
        Result::Ok(got) => got,
        Err(e) => {
            fail(e);
            return false;
        }
    };
    let now = |key: &str| m[key].as_str().filter(|v| *v != "User" && !v.starts_with("用户新建插件")).unwrap_or_default().to_owned();
    let fields = [("名称", "name"), ("作者", "author"), ("说明", "description"), ("版本", "version")].map(|(name, key)| form::Field::new(name, now(key), form::Kind::Text));
    let fine = |v: &[String]| if v[0].trim().is_empty() || !v[3].bytes().any(|b| b.is_ascii_digit()) { Err("请填写名称和版本，版本里要有数字".to_string()) } else { Result::Ok(()) };
    let Some(said) = form::show(h, "插件资料", "别人安装前会看到这些", yes, fields.into(), &fine) else { return false };
    for (key, value) in ["name", "author", "description", "version"].iter().zip(said) {
        m[*key] = value.trim().into();
    }
    let content = serde_json::to_string_pretty(&m).unwrap_or_default() + "\n";
    let saved = kernel.lock().unwrap_or_else(|e| e.into_inner()).execute(KernelCommand::SaveUserPlugin { relative_path: path, content });
    InvalidateRect(h, null(), 0);
    match saved {
        Result::Ok(_) => true,
        Err(e) => {
            fail(e);
            false
        }
    }
}
pub(super) fn can_pack(r: &lx_contract::PluginRecord) -> bool {
    !r.built_in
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
    } else if snap.market.busy.is_empty() && snap.market.updating == 0 {
        MINE.set(false);
    }
}
/// `*` stands for all of them.
fn site(host: &str) -> String {
    if host == "*" { language::say("任何网站").into_owned() } else { host.into() }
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
        let hosts: Vec<String> = p.hosts.iter().map(|h| if p.new_hosts.contains(h) { format!("{} ({})", site(h), say("新增")) } else { site(h) }).collect();
        text.push(format!("{}: {}", say("访问的网站"), if hosts.is_empty() { say("不联网") } else { hosts.join(", ") }));
        if !p.commands.is_empty() {
            text.push(format!("{}: {}", say("额外的权限"), p.commands.join(", ")));
        }
        if !p.programs.is_empty() {
            text.push(format!("{}: {}\n{}", say("运行程序"), p.programs.join(", "), say("程序能读写你的文件，也能上网。装好后还要你再允许一次才会运行。")));
        }
        all.push(text.join("\n"));
    }
    all.push(format!("{}: {}", say("大小"), size(w.size)));
    all.extend(w.notes.iter().map(|n| say(n)));
    all.push(say(if w.checked { "内容与市场登记的一致。" } else { "这个插件不是从市场来的，没有人审核过。只安装你信任的来源。" }));
    all.join("\n\n")
}
/// Returns the plugins that were installed.
unsafe fn ask(h: HWND) -> Vec<String> {
    // The form runs a loop of its own, in which the ticks go on.
    MINE.set(false);
    let Some(w) = picked::state().and_then(|s| s.market.waiting.clone()) else { return vec![] };
    let news = w.plugins.iter().all(|p| !p.replaces.is_empty());
    let title = match w.plugins.as_slice() {
        [one] => format!("{}「{}」？", if news { "更新" } else { "安装" }, one.name),
        all => format!("安装这 {} 个插件？", all.len()),
    };
    let yes = form::show(h, &title, &about(&w), if news { "更新" } else { "安装" }, vec![], &|_| Result::Ok(())).is_some();
    tray::run(h, command(if yes { MarketAction::Confirm } else { MarketAction::Cancel }));
    // The other new versions may want something as well.
    MINE.set(picked::state().is_some_and(|s| s.market.updating > 0));
    if yes { w.plugins.into_iter().map(|p| p.id).collect() } else { vec![] }
}
