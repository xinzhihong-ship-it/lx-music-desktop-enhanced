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

/// A record looking out of a coloured card.
unsafe fn card(p: &mut Pane, r: RECT, seed: usize, c: &ChartItem) {
    if p.g.is_null() || !p.visible(&r) {
        return;
    }
    let radius = p.px(12);
    draw_apple_art(p.g, p.dc, p.st.fonts[HEADING], r, seed, "", radius as f32);
    let clip = make_round_path(r, radius as f32);
    if !clip.is_null() {
        let mut before = 0;
        GdipSaveGraphics(p.g, &mut before);
        GdipSetClipPath(p.g, clip, CombineModeIntersect);
        let (x, y, size) = ((r.right - p.px(22)) as f32, (r.bottom - p.px(4)) as f32, p.px(70) as f32);
        gp_circle(p.g, x, y, size, 0xe2121020);
        for groove in 0..9 {
            let ring = size * (0.95 - groove as f32 * 0.058);
            let mut pen = null_mut();
            if GdipCreatePen1(0x24ffffff, 1., UnitPixel, &mut pen) == 0 {
                GdipDrawEllipse(p.g, pen, x - ring, y - ring, ring * 2., ring * 2.);
                GdipDeletePen(pen);
            }
        }
        gp_circle(p.g, x, y, size * 0.36, [0xffef6578, 0xff6cbcff, 0xffffa955, 0xffb599ff][seed % 4]);
        gp_circle(p.g, x, y, size * 0.06, 0xff171421);
        GdipRestoreGraphics(p.g, before);
        GdipDeletePath(clip);
    }
    if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y) && pt_in(&p.area, x, y)) {
        p.fill(r, 12, Some(argb_rgb(0, 0, 0, 36)), None);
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
    let head = p.header("主页", "");
    let th = p.th;
    let add = rc(head.right - p.px(96), head.top + p.px(3), p.px(96), p.px(28));
    p.button(add, "添加音乐", Tone::Plain, Some(HitAction::Later(PostAction::AddMusic)));

    // Without a source of their own most songs of the platforms stay silent.
    let bare = snap.sources.scripts.is_empty() && !snap.charts.is_empty();
    let hint = if bare { p.px(64 + 22) } else { 0 };
    let grid = Grid::with(&p, 1, 116);
    let recent = grid.columns() as usize;
    let last = if snap.recent.is_empty() { 0 } else { p.px(HEAD) + grid.height + p.px(4) };
    let (n, wide) = columns(&p);
    let order = snap.layout.zone("home");
    let charts = featured(&snap.charts, n as usize);
    let shelf = if charts.is_empty() { 0 } else { p.px(HEAD + CARD + 26) };
    let tall = |id: &str| match id {
        "recent" => last,
        "charts" => shelf,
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
                card(p, rc(p.area.left + i as i32 * (wide + p.px(GAP)), y + p.px(HEAD), wide, p.px(CARD)), i, c);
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
        if !snap.tracks.is_empty() {
            p.play_all(p.area.right, y - p.px(3));
        }
        heading(p, y, &snap.active_playlist_title, None);
        let r = rc(p.area.left - p.px(6), y - p.px(6), p.width() + p.px(12), (p.area.bottom - y).clamp(p.px(40), p.px(200)));
        p.st.arrange.spot(arrange::Grip::Home("songs".into()), r);
    });
}

pub(super) unsafe fn charts(mut p: Pane, snap: &KernelSnapshot) {
    p.header("排行榜", "");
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
    let step = p.px(CARD + GAP);
    let top = p.scroll((list.len() as i32 + n - 1) / n * step);
    if list.is_empty() {
        p.text(SMALL, rc(p.area.left, top, p.width(), p.px(28)), "这个平台的插件已停用", &th.text_secondary, LEFT);
    }
    for (i, c) in list.iter().enumerate() {
        let at = i as i32;
        let r = rc(p.area.left + at % n * (wide + p.px(GAP)), top + at / n * step, wide, p.px(CARD));
        card(&mut p, r, i, c);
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
