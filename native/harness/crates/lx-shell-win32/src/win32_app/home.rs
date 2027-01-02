//! The first page and the charts.
use super::*;
use kit::{Grid, Pane, Tone, CAPTION, HEADING, LEFT, RIGHT, SMALL};
use lx_contract::{ChartItem, ListsAction};

const GAP: i32 = 14;
const CARD: i32 = 112;
const HEAD: i32 = 34;

/// Name of a section, with a way to all of it.
unsafe fn heading(p: &mut Pane, y: i32, name: &str, more: Option<(String, HitAction)>) {
    let th = p.th;
    p.text(HEADING, rc(p.area.left, y, p.width() - p.px(150), p.px(24)), name, &th.text_primary, LEFT);
    if let Some((label, action)) = more {
        let w = language::width(p.dc, p.st.fonts[SMALL], &label) + p.px(4);
        let r = rc(p.area.right - w, y + p.px(1), w, p.px(22));
        p.text(SMALL, r, &label, &th.accent, RIGHT);
        p.hit(r, action);
    }
}

/// How high the card of a chart is. In the colour of a cover they are quieter.
fn tall_card(snap: &KernelSnapshot) -> i32 {
    if snap.layout.cover_tint > 0 { 84 } else { CARD }
}
/// The lists of the first page. The songs to play next and those played last are at hand elsewhere.
fn at_hand(snap: &KernelSnapshot) -> Vec<&lx_contract::PlaylistSummary> {
    snap.playlists.iter().filter(|l| l.count > 0 && !["native:queue", "native:history"].contains(&l.id.as_str())).take(8).collect()
}
const TILE: i32 = 64;
const TILES: i32 = 10;
unsafe fn list_tile(p: &mut Pane, r: RECT, l: &lx_contract::PlaylistSummary, seed: usize) {
    if !p.visible(&r) || own::hidden(&l.name) {
        return;
    }
    let th = p.th;
    let over = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y) && pt_in(&p.area, x, y));
    let fill = p.tint(over);
    p.fill(r, 12, Some(fill), None);
    let side = r.bottom - r.top;
    let face = rc(r.left, r.top, side, side);
    tone::face(p, face, l, seed, 12);
    let (left, w) = (face.right + p.px(12), r.right - face.right - p.px(if over { 62 } else { 22 }));
    let at = rc(left, r.top + p.px(12), w, p.px(21));
    lists::name(p, at, l);
    p.text(CAPTION, rc(left, r.top + p.px(33), w, p.px(18)), &format!("{} 首", l.count), &th.text_muted, LEFT);
    p.hit(r, HitAction::OpenPlaylist(l.id.clone()));
    p.play_over(r, (r.right, r.bottom - p.px(4)), KernelCommand::Lists { action: ListsAction::Play { list_id: l.id.clone(), track_id: String::new() } });
}

/// A coloured card.
unsafe fn card(p: &mut Pane, r: RECT, seed: usize, c: &ChartItem, quiet: bool) {
    if p.g.is_null() || !p.visible(&r) || own::hidden(&c.name) {
        return;
    }
    let radius = p.px(14);
    draw_apple_art(p.g, p.dc, p.st.fonts[HEADING], r, seed, "", radius as f32);
    if quiet {
        p.fill(r, 16, Some(argb_rgb(28, 28, 30, 87)), None);
    }
    if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y) && pt_in(&p.area, x, y)) {
        p.fill(r, 16, Some(argb_rgb(0, 0, 0, 30)), None);
    }
    let w = r.right - r.left - p.px(28);
    p.text(CAPTION, rc(r.left + p.px(14), r.top + p.px(12), w, p.px(18)), lx_contract::platform_name(&c.source), "#FFFFFF", LEFT);
    p.text(HEADING, rc(r.left + p.px(14), r.top + p.px(32), w, p.px(26)), &c.name, "#FFFFFF", LEFT);
    let open = |play| KernelCommand::OpenChart { source: Some(c.source.clone()), name: c.name.clone(), chart_id: c.id, play };
    p.hit(r, HitAction::RunOn(open(false), "library"));
    p.play_over(r, (r.right, r.bottom), open(true));
}
/// How many cards stand side by side, and how wide they are.
fn columns(p: &Pane) -> (i32, i32) {
    let gap = p.px(GAP);
    let n = ((p.width() + gap) / (p.px(176) + gap)).clamp(2, 6);
    (n, (p.width() - gap * (n - 1)) / n)
}
/// One chart of every platform first.
fn featured(all: &[ChartItem], count: usize) -> Vec<&ChartItem> {
    let first = |c: &&ChartItem| all.iter().find(|o| o.source == c.source).is_some_and(|o| o.id == c.id);
    all.iter().filter(first).chain(all.iter().filter(|c| !first(c))).take(count).collect()
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let snap = &snap.clone().at_home();
    let head = p.header("主页", "");
    let th = p.th;
    let add = rc(head.right - p.px(96), head.top + p.px(3), p.px(96), p.px(28));
    p.button(add, "添加音乐", Tone::Plain, Some(HitAction::Later(PostAction::AddMusic)));

    // Without a source of their own most songs of the platforms stay silent.
    let bare = snap.sources.scripts.is_empty() && !snap.charts.is_empty() && !own::hidden("还没有音源");
    let hint = if bare { p.px(64 + 22) } else { 0 };
    let grid = Grid::with(&p, 1, 116);
    let recent = grid.columns() as usize;
    let last = if snap.recent.is_empty() { 0 } else { p.px(HEAD) + grid.height + p.px(4) };
    let (n, wide) = columns(&p);
    let order = snap.layout.zone("home");
    let charts = featured(&snap.charts, n as usize);
    let (high, quiet) = (tall_card(snap), snap.layout.cover_tint > 0);
    let shelf = if charts.is_empty() { 0 } else { p.px(HEAD + high + 26) };
    let lists = at_hand(snap);
    let side_by_side = ((p.width() + p.px(TILES)) / p.px(250 + TILES)).max(1);
    let mine = if lists.is_empty() { 0 } else { p.px(HEAD + 16) + (lists.len() as i32 + side_by_side - 1) / side_by_side * p.px(TILE + TILES) };
    let tall = |id: &str| match id {
        "recent" => last,
        "charts" => shelf,
        "lists" => mine,
        _ => 0,
    };
    let (before, after) = match order.iter().position(|id| id == "songs") {
        Some(at) => (&order[..at], Some(&order[at + 1..])),
        None => (order, None),
    };
    let sum = |ids: &[String]| ids.iter().map(|id| tall(id)).sum::<i32>();
    let section = |p: &mut Pane, id: &str, y: i32| {
        let r = rc(p.area.left - p.px(6), y - p.px(6), p.width() + p.px(12), tall(id) - p.px(6));
        if id == "recent" && last > 0 {
            heading(p, y, "最近播放", Some(("查看全部 ›".into(), HitAction::OpenPlaylist("native:history".into()))));
            for (i, t) in snap.recent.iter().take(recent).enumerate() {
                let r = grid.cell(p, y + p.px(HEAD), i);
                let play = ListsAction::Play { list_id: "native:history".into(), track_id: t.id.clone() };
                p.tile(r, &t.cover, i + 1, &t.title, &t.artist, HitAction::Run(KernelCommand::Lists { action: play }));
            }
        } else if id == "charts" && shelf > 0 {
            heading(p, y, "排行榜", Some((format!("全部 {} 个 ›", snap.charts.len()), HitAction::SwitchPage("charts".into()))));
            for (i, c) in charts.iter().enumerate() {
                card(p, rc(p.area.left + i as i32 * (wide + p.px(GAP)), y + p.px(HEAD), wide, p.px(high)), i, c, quiet);
            }
        } else if id == "lists" && mine > 0 {
            heading(p, y, "我的歌单", Some((format!("全部 {} 个 ›", snap.playlists.len()), HitAction::SwitchPage("shelf".into()))));
            let wide = (p.width() - p.px(TILES) * (side_by_side - 1)) / side_by_side;
            for (i, l) in lists.iter().enumerate() {
                let at = i as i32;
                let r = rc(p.area.left + at % side_by_side * (wide + p.px(TILES)), y + p.px(HEAD) + at / side_by_side * p.px(TILE + TILES), wide, p.px(TILE));
                list_tile(p, r, l, i + 1);
            }
        } else {
            return;
        }
        p.st.arrange.spot(arrange::Grip::Home(id.into()), r);
    };
    let sections = |p: &mut Pane, ids: &[String], mut y: i32| {
        for id in ids {
            section(p, id, y);
            y += tall(id);
        }
    };
    let warning = |p: &mut Pane, y: i32| {
        if !bare {
            return;
        }
        let r = rc(p.area.left, y, p.width(), p.px(64));
        p.card(r);
        p.text(SMALL, rc(r.left + p.px(16), r.top + p.px(11), p.width() - p.px(150), p.px(22)), "还没有音源", &th.text_primary, LEFT);
        p.text(CAPTION, rc(r.left + p.px(16), r.top + p.px(33), p.width() - p.px(150), p.px(18)), "导入自定义音源（.js）后，就能播放各平台的歌曲", &th.text_muted, LEFT);
        p.button(rc(r.right - p.px(108), r.top + p.px(18), p.px(92), p.px(28)), "导入音源", Tone::Primary, Some(HitAction::Later(PostAction::SourceImport)));
    };
    let head = hint + sum(before);
    let Some(after) = after else {
        // Without the list of songs.
        let y = p.scroll(head);
        warning(&mut p, y);
        sections(&mut p, before, y + hint);
        return p.end_scroll();
    };
    let title = p.px(HEAD);
    let tail = if sum(after) > 0 { sum(after) + p.px(18) } else { 0 };
    tracks::around(p, snap, head + title, tail, |p, y, below| {
        if below {
            return sections(p, after, y + p.px(18));
        }
        warning(p, y);
        sections(p, before, y + hint);
        let y = y + head;
        let mut more = None;
        if snap.home.count > 0 {
            let label = format!("全部 {} 首 ›", snap.home.count);
            let w = language::width(p.dc, p.st.fonts[SMALL], &label) + p.px(18);
            p.play_all(p.area.right - w, y - p.px(3), &snap.home.list_id);
            more = Some((label, HitAction::OpenPlaylist(snap.home.list_id.clone())));
        }
        heading(p, y, &snap.home.title, more);
        let r = rc(p.area.left - p.px(6), y - p.px(6), p.width() + p.px(12), (p.area.bottom - y).clamp(p.px(40), p.px(200)));
        p.st.arrange.spot(arrange::Grip::Home("songs".into()), r);
    });
}

/// The top of both sides of 「发现」, or the name of the one page where both have an entry of their own. Returns where the
/// room at its right begins.
pub(super) unsafe fn find_head(p: &mut Pane, snap: &KernelSnapshot, at: &str) -> i32 {
    let sides = [("charts", "排行榜"), ("songlist", "歌单广场")];
    if !snap.layout.sidebar_items.iter().any(|i| i.id == "discover" && i.visible) {
        let name = sides.iter().find(|s| s.0 == at).map_or("", |s| s.1);
        let row = p.header(name, "");
        return p.after(&row, name);
    }
    let items: Vec<_> = sides.map(|(id, name)| (name.to_string(), id == at, HitAction::SwitchPage(id.into()))).into();
    let x = p.area.left;
    let w = p.tabs(x, p.area.top, &items);
    p.area.top += p.px(50);
    x + w
}
/// The pages behind 「工具」: id and name.
pub(super) fn tool_items(snap: &KernelSnapshot) -> Vec<(String, String)> {
    snap.layout.sidebar_items.iter().filter(|i| i.visible && lx_contract::nav_group(&i.id) == "tools").map(|i| (i.id.clone(), i.label.clone())).collect()
}
pub(super) unsafe fn tools(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let mut items: Vec<_> = tool_items(&snap).into_iter().map(|(id, name)| tray::Item::Do(name, HitAction::SwitchPage(id))).collect();
    items.push(tray::Item::Do("音源".into(), HitAction::SwitchPage("sources".into())));
    tray::choose(h, items);
}
pub(super) unsafe fn charts(mut p: Pane, snap: &KernelSnapshot) {
    find_head(&mut p, snap, "charts");
    let th = p.th;
    if snap.charts.is_empty() {
        return p.disabled("各平台的歌单和榜单插件都已停用", "source.netease-public");
    }
    let mut tabs = vec![("all".to_string(), "全部")];
    for c in snap.charts.iter() {
        if tabs.last().is_none_or(|t| t.0 != c.source) {
            tabs.push((c.source.clone(), lx_contract::platform_name(&c.source)));
        }
    }
    let mut x = p.area.left;
    for (id, name) in tabs {
        let on = p.st.chart_tab == id;
        x += p.chip(x, p.area.top, name, on, HitAction::SelectChartTab(id)) + p.px(8);
    }
    p.area.top += p.px(40);
    let tab = p.st.chart_tab.clone();
    let list = snap.charts.iter().filter(|c| tab == "all" || c.source == tab).collect::<Vec<_>>();
    let (n, wide) = columns(&p);
    let high = tall_card(snap);
    let step = p.px(high + GAP);
    let top = p.scroll((list.len() as i32 + n - 1) / n * step);
    if list.is_empty() {
        p.text(SMALL, rc(p.area.left, top, p.width(), p.px(28)), "这个平台的插件已停用", &th.text_secondary, LEFT);
    }
    for (i, c) in list.iter().enumerate() {
        let at = i as i32;
        let r = rc(p.area.left + at % n * (wide + p.px(GAP)), top + at / n * step, wide, p.px(high));
        card(&mut p, r, i, c, snap.layout.cover_tint > 0);
    }
    p.end_scroll();
}
pub(super) unsafe fn add_menu(h: HWND) {
    use tray::Item::*;
    let later = HitAction::Later;
    tray::choose(h, vec![
        Do("导入本地音乐…".into(), later(PostAction::PickLocalAudio)),
        Do("导入歌单文件…".into(), later(PostAction::ImportBackup)),
        Line,
        Do("导入音源…".into(), later(PostAction::SourceImport)),
        Do("管理音源".into(), HitAction::SwitchPage("sources".into())),
    ]);
}

#[test]
fn every_platform_comes_first() {
    let chart = |source: &str, id| ChartItem { id, source: source.into(), name: format!("{source}{id}"), provider_plugin: String::new() };
    let all = [chart("wy", 1), chart("wy", 2), chart("tx", 1), chart("kg", 9)];
    let names = |n| featured(&all, n).into_iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(3), ["wy1", "tx1", "kg9"]);
    assert_eq!(names(9), ["wy1", "tx1", "kg9", "wy2"]);
}
