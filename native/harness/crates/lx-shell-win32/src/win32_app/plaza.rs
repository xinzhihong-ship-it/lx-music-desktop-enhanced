//! The playlist square: platforms, orders and categories above a wall of playlists.
use super::*;
use kit::{Pane, Tone, CAPTION, CENTER, LEFT, SMALL};
use lx_contract::{PlazaAction, PlazaDto};

pub(super) fn command(source: Option<&str>, sort: Option<&str>, tag: Option<&str>) -> KernelCommand {
    let own = |v: Option<&str>| v.map(str::to_owned);
    KernelCommand::Plaza { action: PlazaAction::Open { source: own(source), sort: own(sort), order: None, tag: own(tag) } }
}
/// Called when the page appears.
pub(super) fn open(st: &mut UiState) {
    st.categories = false;
    let _ = st.kernel.lock().unwrap().execute(command(None, None, None));
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let v = &snap.plaza;
    let title = p.header("歌单广场", "");
    let r = rc(title.right - p.px(190), title.top + p.px(3), p.px(190), p.px(28));
    p.button(r, "打开搜索框里的链接", Tone::Soft, Some(HitAction::ImportPlaylistFromSearch));
    if v.sources.is_empty() {
        return p.disabled("请先启用一个音乐平台", "source.netease-public");
    }
    let (left, right) = (p.area.left, p.area.right);
    let y = p.area.top;
    let platforms: Vec<_> = v.sources.iter().map(|s| (s.name.replace(" 音乐", "").replace("音乐", ""), s.id == v.source, HitAction::PickCategory(command(Some(&s.id), None, None)))).collect();
    p.segments(left, y, &platforms);
    let name = v.orders.iter().find(|o| o.id == v.order).map_or("", |o| o.name.as_str());
    let name = format!("{}  ▾", language::say(name));
    let wide = p.chip_width(&name);
    p.chip(right - wide, y, &name, !v.order.is_empty(), HitAction::Later(PostAction::PlazaMenu));
    if v.sorts.len() > 1 {
        let sorts: Vec<_> = v.sorts.iter().map(|s| (s.name.clone(), s.id == v.sort, HitAction::PickCategory(command(None, Some(&s.id), None)))).collect();
        let x = right - wide - p.px(10) - p.segments_width(&sorts);
        p.segments(x, y, &sorts);
    }

    // The chosen category is always in sight, also when it is not a popular one.
    let y = y + p.px(40);
    let all = p.st.categories;
    let label = if v.tag.name.is_empty() || all { "全部分类".to_string() } else { v.tag.name.clone() };
    let mut x = left + p.chip(left, y, &format!("{label}  {}", if all { "▴" } else { "▾" }), all || !v.tag.id.is_empty(), HitAction::Categories) + p.px(8);
    for tag in v.hot.iter().filter(|t| t.id != v.tag.id || all) {
        let w = p.chip_width(&tag.name);
        if x + w > right {
            break;
        }
        x += p.chip(x, y, &tag.name, false, HitAction::PickCategory(command(None, None, Some(&tag.id)))) + p.px(6);
    }
    p.area.top = y + p.px(38);
    if all {
        categories(&mut p, v);
    } else {
        lists(&mut p, v);
    }
}

/// The orders of the playlists that are here.
pub(super) unsafe fn menu(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let v = &snap.plaza;
    let item = |o: &lx_contract::PlazaTagDto| {
        let action = PlazaAction::Open { source: None, sort: None, order: Some(o.id.clone()), tag: None };
        tray::Item::Mark(o.name.clone(), o.id == v.order, HitAction::Run(KernelCommand::Plaza { action }))
    };
    tray::choose(h, v.orders.iter().map(item).collect());
}
/// The day a playlist was changed, or else made.
pub(super) fn day(list: &lx_contract::SonglistCardDto) -> String {
    match list.updated.max(list.created) {
        0 => String::new(),
        t => format!("{} {}", talk::date(t * 1000), if list.updated >= list.created { "更新" } else { "创建" }),
    }
}

unsafe fn categories(p: &mut Pane, v: &PlazaDto) {
    let th = p.th;
    let width = p.width();
    let label = p.px(72);
    // Laid out first, because the scroll bar has to know the height.
    let mut titles = Vec::new();
    let mut chips = vec![(label, 0, "全部歌单", "")];
    let mut y = p.px(42);
    for group in v.groups.iter() {
        titles.push((y, group.name.as_str()));
        let mut x = label;
        for tag in &group.tags {
            let w = p.chip_width(&tag.name);
            if x + w > width && x > label {
                x = label;
                y += p.px(34);
            }
            chips.push((x, y, tag.name.as_str(), tag.id.as_str()));
            x += w + p.px(6);
        }
        y += p.px(42);
    }
    let left = p.area.left;
    let base = p.scroll(y + p.px(12)) + p.px(2);
    if v.groups.is_empty() {
        p.text(SMALL, rc(left + label, base + p.px(42), width - label, p.px(28)), "正在加载分类…", &th.text_muted, LEFT);
    }
    for (y, name) in titles {
        p.text(CAPTION, rc(left, base + y, label - p.px(8), p.px(26)), name, &th.text_muted, LEFT);
    }
    for (x, y, name, id) in chips {
        if p.visible(&rc(left, base + y, 1, p.px(26))) {
            p.chip(left + x, base + y, name, id == v.tag.id, HitAction::PickCategory(command(None, None, Some(id))));
        }
    }
    p.end_scroll();
}

pub(super) fn count(n: u64) -> String {
    match n {
        0..=9999 => n.to_string(),
        10_000..=99_999_999 => format!("{:.1}万", n as f64 / 1e4).replace(".0万", "万"),
        _ => format!("{:.1}亿", n as f64 / 1e8).replace(".0亿", "亿"),
    }
}
unsafe fn lists(p: &mut Pane, v: &PlazaDto) {
    let th = p.th;
    if v.lists.is_empty() {
        let r = rc(p.area.left, p.area.top, p.width(), p.px(30));
        let text = if v.loading { "正在加载歌单…" } else if v.error.is_empty() { "这个分类下没有歌单" } else { &v.error };
        p.text(SMALL, r, text, &th.text_secondary, LEFT);
        if !v.loading && !v.error.is_empty() {
            let b = rc(r.left, r.bottom + p.px(8), p.px(76), p.px(28));
            p.button(b, "重试", Tone::Soft, Some(HitAction::Run(KernelCommand::Plaza { action: PlazaAction::Refresh })));
        }
        return;
    }
    let grid = kit::Grid::new(p, v.lists.len()).lines(3);
    let y = p.scroll(grid.height + p.px(52)) + p.px(6);
    for (i, list) in v.lists.iter().enumerate() {
        let mut note = Vec::new();
        if list.play_count > 0 && (v.order != "songs" || list.track_count == 0) {
            note.push(format!("{} 次播放", count(list.play_count)));
        } else if list.track_count > 0 {
            note.push(format!("{} 首", list.track_count));
        }
        note.extend(Some(list.author.clone()).filter(|a| !a.is_empty()));
        let r = grid.cell(p, y, i);
        let open = |play| KernelCommand::OpenSonglist { source: list.source.clone(), name: list.name.clone(), playlist_id: list.id, play };
        p.tile(r, &list.cover, i, &list.name, &note.join(" · "), HitAction::RunOn(open(false), "library"));
        if p.visible(&r) {
            let top = r.top + r.right - r.left + p.px(45);
            p.text(CAPTION, rc(r.left, top, r.right - r.left, p.px(18)), &day(list), &p.th.text_muted, LEFT);
        }
        p.play_over(r, (r.right, r.top + r.right - r.left), open(true));
    }
    let end = rc(p.area.left, y + grid.height, p.width(), p.px(36));
    let more = KernelCommand::Plaza { action: PlazaAction::More };
    if p.visible(&end) {
        let text = match (v.loading, v.error.is_empty(), v.more) {
            (true, _, _) => "正在加载…",
            (_, false, _) => "加载失败，点这里重试",
            (_, _, true) if v.order.is_empty() => "加载更多",
            (_, _, true) => "加载更多并重新排列",
            _ => "没有更多歌单了",
        };
        p.text(CAPTION, end, text, &th.text_muted, CENTER);
        p.hit(end, HitAction::Run(more.clone()));
    }
    // The next page is asked for before the end comes into view.
    if v.more && v.order.is_empty() && !v.loading && v.error.is_empty() && end.top < p.area.bottom + p.px(500) && !p.st.is_screenshot {
        let _ = p.st.kernel.lock().unwrap().execute(more);
    }
    p.end_scroll();
}

#[test]
fn writes_play_counts() {
    assert_eq!((count(9999).as_str(), count(17_254_000).as_str(), count(120_000_000).as_str()), ("9999", "1725.4万", "1.2亿"));
}
