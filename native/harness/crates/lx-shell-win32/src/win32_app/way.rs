//! The way back: which pages and lists were looked at, as `visited` of the web page has them.
use super::*;
use kit::{Pane, CAPTION, CENTER};
use lx_contract::PlaylistSummary;

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Place {
    page: String,
    /// Id and name of the list on it.
    list: String,
    title: String,
}
impl Place {
    fn same(&self, other: &Place) -> bool {
        self.page == other.page && self.list == other.list
    }
    /// A list of the library that was deleted since.
    fn gone(&self, lists: &[PlaylistSummary]) -> bool {
        self.list.starts_with("native:") && !lists.iter().any(|l| l.id == self.list)
    }
}
/// Nothing for the lyrics, which have a way back of their own, and for a list that is not here yet.
fn here(page: &str, snap: &KernelSnapshot) -> Option<Place> {
    let list = &snap.active_playlist_id;
    let (list, title) = match page {
        "lyrics" => return None,
        "library" if list.is_empty() => return None,
        "library" => (list.clone(), snap.active_playlist_title.clone()),
        "search" if list.starts_with("search:") => (list.clone(), String::new()),
        _ => Default::default(),
    };
    Some(Place { page: page.into(), list, title })
}
/// A new search takes the place of the one before: there is only one box with its words.
fn note(been: &mut Vec<Place>, now: Place) {
    if let Some(last) = been.last_mut().filter(|last| last.same(&now)) {
        *last = now;
        return;
    }
    if now.page == "search" {
        been.retain(|p| p.page != "search");
    }
    been.push(now);
    if been.len() > 40 {
        been.remove(0);
    }
}
fn from(been: &[Place], now: Option<&Place>, lists: &[PlaylistSummary]) -> Option<usize> {
    been.iter().rposition(|p| !now.is_some_and(|now| p.same(now)) && !p.gone(lists))
}

/// Said by every picture of the window.
pub(super) fn visit(st: &mut UiState, snap: &KernelSnapshot) {
    if let Some(now) = here(&st.page, snap).filter(|_| !st.arrange.on) {
        note(&mut st.been, now);
    }
}
/// Closes what is open, or goes to the page or list before.
pub(super) unsafe fn back(h: HWND) {
    STATE.with(|c| {
        let Some(mut g) = c.try_borrow_mut().ok() else { return };
        let Some(st) = g.as_mut().filter(|st| !st.arrange.on && st.screen.full.is_none()) else { return };
        if st.popover != ActivePopover::None {
            st.popover = ActivePopover::None;
        } else if st.queue.open {
            st.queue.toggle(false);
        } else if st.page == "lyrics" {
            st.page = if st.prev_page.is_empty() || st.prev_page == "lyrics" { "home".into() } else { st.prev_page.clone() };
        } else {
            go(st);
        }
    });
    InvalidateRect(h, null(), 0);
}
fn go(st: &mut UiState) {
    let snap = st.kernel.lock().unwrap().snapshot("");
    let now = here(&st.page, &snap);
    while let Some(at) = from(&st.been, now.as_ref(), &snap.playlists) {
        let to = st.been.swap_remove(at);
        st.been.truncate(at);
        if !to.list.is_empty() && to.list != snap.active_playlist_id {
            // It cannot be shown any more: on to the one before it.
            if st.kernel.lock().unwrap().execute(KernelCommand::OpenPlaylist { playlist_id: to.list }).is_err() {
                continue;
            }
        }
        (st.prev_page, st.page) = (to.page.clone(), to.page);
        return;
    }
    st.been.clear();
    (st.prev_page, st.page) = ("home".into(), "home".into());
}

/// The name of where back leads, and whether the user or a platform gave it.
fn name(to: &Place, snap: &KernelSnapshot) -> (String, bool) {
    let name = match to.page.as_str() {
        "library" => return (to.title.clone(), !to.list.starts_with("native:") || to.list.starts_with("native:user-")),
        "home" => "主页",
        "shelf" => "我的曲库",
        "search" => "搜索结果",
        "accounts" => "平台音乐",
        "charts" => "排行榜",
        "songlist" => "歌单广场",
        id => snap.layout.sidebar_items.iter().find(|i| i.id == id).map_or("上一页", |i| &i.label),
    };
    (name.into(), false)
}
/// The button above a list. Gives its width, nothing when there is none.
pub(super) unsafe fn button(p: &mut Pane, snap: &KernelSnapshot, x: i32, y: i32) -> i32 {
    let now = here(&p.st.page, snap);
    let to = from(&p.st.been, now.as_ref(), &snap.playlists).map(|at| name(&p.st.been[at], snap));
    let known = to.is_some();
    let Some((name, own)) = to.or_else(|| snap.playlists.iter().any(|l| l.id == snap.active_playlist_id).then(|| ("我的曲库".into(), false))) else { return 0 };
    let label = format!("‹ {}", if own { name } else { language::say(&name).into_owned() });
    let w = (typography::width(p.dc, p.st.fonts[CAPTION], &label) + p.px(24)).min(p.px(190));
    let r = rc(x, y, w, p.px(28));
    if !own::drawn(&r, "返回") {
        return 0;
    }
    let over = p.over(&r);
    if over {
        let fill = p.tint(false);
        p.fill(r, 99, Some(fill), None);
    }
    p.plain(CAPTION, rc(r.left + p.px(8), r.top, w - p.px(16), r.bottom - r.top), &label, &p.th.text_secondary, CENTER);
    p.hint(r, "返回");
    p.hit(r, if known { HitAction::Later(PostAction::Back) } else { HitAction::SwitchPage("shelf".into()) });
    w
}

/// Whether the song that plays is one of the list on screen, even if a filter hides it.
pub(super) fn plays_here(snap: &KernelSnapshot) -> bool {
    let pb = &snap.playback;
    pb.current_track.as_ref().is_some_and(|t| !snap.playlist_filter.is_empty() && pb.list.id == snap.active_playlist_id || snap.tracks.iter().any(|x| x.id == t.id))
}
/// Size of the button that finds it.
pub(super) const FLOAT: i32 = 40;
/// Whether that button lies over the rows: on the page of a list, not where songs of another page are drawn.
pub(super) fn floats(p: &Pane, snap: &KernelSnapshot) -> bool {
    p.st.page == "library" && plays_here(snap)
}
/// In the corner over the rows, so that it is there wherever one has scrolled to.
pub(super) unsafe fn float(p: &mut Pane) {
    let (side, gap) = (p.px(FLOAT), p.px(14));
    let r = rc(p.area.right - side - gap, p.area.bottom - side - gap, side, side);
    let name = "定位到正在播放的歌曲";
    // Without a place of its own when a plugin hides it: the song below would lose its click instead.
    if own::hidden(name) || !own::drawn(&r, name) {
        return;
    }
    let (th, line, over) = (p.th, p.hairline(), p.over(&r));
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, side as f32 / 2., th.dark);
    }
    p.fill(r, 99, Some(argb(if over { &th.bg_surface_hover } else { &th.bg_surface }, 255)), Some(line));
    if !p.g.is_null() {
        draw_apple_icon(p.g, (r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2., p.px(18) as f32, AppleIcon::Aim, argb(&th.accent, 255));
    }
    p.st.screen.holes.push(r);
    p.hint(r, name);
    p.hit(r, HitAction::Later(PostAction::Locate));
}
/// Whether there is a list to open for it.
pub(super) fn findable(snap: &KernelSnapshot) -> bool {
    let list = &snap.playback.list.id;
    snap.playback.current_track.is_some() && !list.is_empty() && !list.starts_with("downloads:")
}
/// Opens the list that plays, unless the song is in the one on screen, and brings the song into view.
pub(super) unsafe fn locate(h: HWND) {
    STATE.with(|c| {
        let Some(mut g) = c.try_borrow_mut().ok() else { return };
        let Some(st) = g.as_mut() else { return };
        let snap = st.kernel.lock().unwrap().snapshot("");
        let Some(now) = &snap.playback.current_track else { return };
        let list = &snap.playback.list.id;
        let mut k = st.kernel.lock().unwrap();
        if (st.page != "library" || !plays_here(&snap)) && *list != snap.active_playlist_id {
            if let Err(e) = k.execute(KernelCommand::OpenPlaylist { playlist_id: list.clone() }) {
                return k.set_notice(e);
            }
        } else if !snap.playlist_filter.is_empty() && !snap.tracks.iter().any(|t| t.id == now.id) {
            let _ = k.execute(KernelCommand::FilterCurrentPlaylist { keyword: String::new() });
        }
        drop(k);
        (st.page, st.prev_page) = ("library".into(), "library".into());
        st.locate = true;
    });
    InvalidateRect(h, null(), 0);
}

/// The sidebar comes back, if it is folded away.
pub(super) unsafe fn unfold(h: HWND) {
    let folded = STATE.with(|c| c.try_borrow().is_ok_and(|g| g.as_ref().is_some_and(|st| st.kernel.lock().unwrap().snapshot("").layout.sidebar_hidden)));
    if folded {
        tray::run(h, fold(false));
        UpdateWindow(h);
    }
}
fn fold(away: bool) -> KernelCommand {
    KernelCommand::Layout { action: lx_contract::LayoutAction::Set { layout: serde_json::json!({ "sidebar_hidden": away }) } }
}
/// The small button at the edge of the sidebar, which stays at the edge of the window when that is folded away.
pub(super) unsafe fn handle(p: &mut Pane, off: bool, right: bool, edge: i32, height: i32) {
    let (w, h) = (p.px(14), p.px(52));
    let r = rc(if right { edge - w } else { edge }, (height - h) / 2, w, h);
    let name = if off { "展开侧边栏" } else { "收起侧边栏" };
    if !own::drawn(&r, name) {
        return;
    }
    let over = p.over(&r);
    p.fill(r, 7, Some(argb_rgb(128, 128, 128, if over { 96 } else { 40 })), None);
    if !p.g.is_null() {
        let icon = if off == right { AppleIcon::Left } else { AppleIcon::Right };
        draw_apple_icon(p.g, (r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2., p.px(11) as f32, icon, argb_rgb(140, 140, 140, 255));
    }
    p.st.screen.holes.push(r);
    p.hint(r, name);
    p.hit(r, HitAction::Run(fold(!off)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(page: &str, list: &str) -> Place {
        Place { page: page.into(), list: list.into(), title: list.into() }
    }
    fn walk(places: &[(&str, &str)]) -> Vec<Place> {
        let mut been = vec![];
        places.iter().for_each(|(page, list)| note(&mut been, at(page, list)));
        been
    }
    #[test]
    fn back_leads_to_the_list_before() {
        let lists = [PlaylistSummary { id: "native:favorites".into(), ..Default::default() }];
        let been = walk(&[("home", ""), ("library", "native:favorites"), ("library", "native:favorites"), ("library", "album:1")]);
        assert_eq!(been.len(), 3, "drawn twice, it is one visit");
        assert_eq!(from(&been, Some(&at("library", "album:1")), &lists), Some(1));
        // A list on its way has no id: back leads to the one that was left.
        assert_eq!(from(&been[..2], None, &lists), Some(1));
        // One that was deleted is passed over.
        assert_eq!(from(&been, Some(&at("library", "album:1")), &[]), Some(0));
        assert_eq!(from(&been[..1], Some(&at("home", "")), &lists), None);
    }
    #[test]
    fn only_the_last_search_is_kept() {
        let been = walk(&[("search", "search:a"), ("library", "album:1"), ("search", ""), ("search", "search:b"), ("library", "album:2")]);
        assert_eq!(been.iter().map(|p| p.list.as_str()).collect::<Vec<_>>(), ["album:1", "search:b", "album:2"]);
        assert_eq!(walk(&[("home", ""), ("shelf", "")].repeat(40)).len(), 40);
    }
}
