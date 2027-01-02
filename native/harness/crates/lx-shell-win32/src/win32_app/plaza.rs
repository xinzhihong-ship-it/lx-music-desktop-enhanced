//! The playlist square: platforms, orders and categories above a wall of playlists.
use super::*;
use kit::{Pane, Tone, CAPTION, CENTER, LEFT, SMALL};
use lx_contract::{PlazaAction, PlazaDto, PlazaTagDto};

pub(super) fn command(source: Option<&str>, sort: Option<&str>, tag: Option<&str>) -> KernelCommand {
    let own = |v: Option<&str>| v.map(str::to_owned);
    KernelCommand::Plaza { action: PlazaAction::Open { source: own(source), sort: own(sort), order: None, tag: own(tag) } }
}
/// Called when the page appears.
pub(super) fn open(st: &mut UiState) {
    st.categories = false;
    let _ = st.kernel.lock().unwrap().execute(command(None, None, None));
}

#[derive(Clone, Copy)]
pub(super) enum Choice {
    Source,
    Sort,
    Order,
}
impl Choice {
    fn options(self, v: &PlazaDto) -> (&[PlazaTagDto], &str) {
        match self {
            Self::Source => (&v.sources, &v.source),
            Self::Sort => (&v.sorts, &v.sort),
            Self::Order => (&v.orders, &v.order),
        }
    }
    fn select(self, id: &str) -> KernelCommand {
        match self {
            Self::Source => command(Some(id), None, None),
            Self::Sort => command(None, Some(id), None),
            Self::Order => KernelCommand::Plaza { action: PlazaAction::Open { source: None, sort: None, order: Some(id.into()), tag: None } },
        }
    }
}

/// Half the first row for the title and two equal spaces beside it. The second row has three groups.
fn slots(width: i32, gap: i32) -> (i32, i32) {
    let usable = (width - 2 * gap).max(0);
    (usable / 4, usable / 3)
}

/// Fit each group into its row. The compact button opens the same choices, including the active one.
unsafe fn choices(p: &mut Pane, v: &PlazaDto, choice: Choice, end: i32, top: i32, room: i32) -> i32 {
    let (items, active) = choice.options(v);
    let short = |s: &PlazaTagDto| if matches!(choice, Choice::Source) { s.name.replace(" 音乐", "").replace("音乐", "") } else { s.name.clone() };
    if !matches!(choice, Choice::Order) {
        let tabs: Vec<_> = items.iter().map(|s| (short(s), s.id == active, HitAction::PickCategory(choice.select(&s.id)))).collect();
        let wide = p.segments_width(&tabs);
        if wide <= room {
            p.segments(end - wide, top, &tabs);
            return end - wide;
        }
    }
    let name = items.iter().find(|s| s.id == active).or_else(|| items.first()).map(short).unwrap_or_else(|| "排序".into());
    let label = format!("{name}  ▾");
    let w = p.chip_width(&label).min(room);
    let r = rc(end - w, top + p.px(3), w, p.px(28));
    let on = matches!(choice, Choice::Order) && !active.is_empty();
    p.button(r, &label, if on { Tone::Soft } else { Tone::Plain }, Some(HitAction::Later(PostAction::PlazaMenu(choice))));
    p.hint(r, &name);
    r.left
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let v = &snap.plaza;
    let top = p.area.top;
    let (left, right, gap) = (p.area.left, p.area.right, p.px(8));
    let (slot, third) = slots(p.width(), gap);
    let w = p.chip_width("打开链接…").min(slot);
    let link = rc(right - w, top + p.px(6), w, p.px(28));
    // Reserve a platform picker before measuring the title, even with large translated tabs.
    p.area.right = link.left - gap - if v.sources.is_empty() { 0 } else { slot.min(p.px(100)) + gap };
    let used = home::find_head(&mut p, snap, "songlist").min(p.area.right);
    p.area.right = right;
    p.button(link, "打开链接…", Tone::Plain, Some(HitAction::Later(PostAction::OpenListLink)));
    p.hint(link, "打开链接…");
    if v.sources.is_empty() {
        return p.disabled("请先启用一个音乐平台", "source.netease-public");
    }
    let source_y = top + p.px(3);
    choices(&mut p, v, Choice::Source, link.left - gap, source_y, link.left - used - gap * 2);
    let y = p.area.top;

    // The chosen category is always in sight, also when it is not a popular one.
    let all = p.st.categories;
    let label = if v.tag.name.is_empty() || all { "全部分类".to_string() } else { v.tag.name.clone() };
    let toggle = format!("{label}  {}", if all { "▴" } else { "▾" });
    let category = p.chip_width(&toggle).min(third);
    let mut end = choices(&mut p, v, Choice::Order, right, y, third);
    if v.sorts.len() > 1 {
        end = choices(&mut p, v, Choice::Sort, end - gap, y, end - left - category - gap * 2);
    }
    let y = y + p.px(3);
    let r = rc(left, y, category, p.px(28));
    p.button(r, &toggle, if all || !v.tag.id.is_empty() { Tone::Soft } else { Tone::Plain }, Some(HitAction::Categories));
    p.hint(r, &label);
    let mut x = r.right + gap;
    for tag in v.hot.iter().filter(|t| t.id != v.tag.id || all) {
        let w = p.chip_width(&tag.name);
        if x + w > end - p.px(12) {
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

pub(super) unsafe fn open_link(h: HWND) {
    if let Some(input) = form::ask(h, "粘贴歌单链接", "").filter(|t| !t.trim().is_empty()) {
        tray::run(h, KernelCommand::ImportOnlinePlaylist { input });
        tray::act(h, HitAction::SwitchPage("library".into()));
    }
}
pub(super) unsafe fn menu(h: HWND, choice: Choice) {
    let Some(snap) = picked::state() else { return };
    let (items, active) = choice.options(&snap.plaza);
    let item = |o: &PlazaTagDto| tray::Item::Mark(o.name.clone(), o.id == active, HitAction::Run(choice.select(&o.id)));
    if tray::choose(h, items.iter().map(item).collect()) {
        STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
            st.categories = false;
            st.scroll_y = 0;
        });
        InvalidateRect(h, null(), 0);
    }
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
    let end = rc(p.area.left, y + grid.height, p.width(), p.px(34));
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
fn narrow_plaza_keeps_both_rows_and_all_three_choices() {
    for dpi in [96, 120, 144, 192] {
        let gap = s(8, dpi);
        for width in [272, 375, 480, 704] {
            let width = s(width, dpi);
            let (slot, third) = slots(width, gap);
            assert!(slot >= s(40, dpi) && width - 2 * slot - 2 * gap >= slot * 2);
            assert!(third >= s(40, dpi) && width - 2 * third - 2 * gap >= third);
        }
    }
    for (i, picker) in [Choice::Source, Choice::Sort, Choice::Order].into_iter().enumerate() {
        let KernelCommand::Plaza { action: PlazaAction::Open { source, sort, order, tag } } = picker.select("selected") else { panic!() };
        let fields = [source, sort, order, tag];
        assert_eq!(fields[i].as_deref(), Some("selected"));
        assert_eq!(fields.iter().flatten().count(), 1);
    }
}

#[test]
fn writes_play_counts() {
    assert_eq!((count(9999).as_str(), count(17_254_000).as_str(), count(120_000_000).as_str()), ("9999", "1725.4万", "1.2亿"));
}
