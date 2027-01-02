//! Several songs chosen at once: Ctrl and Shift as everywhere in Windows, and a bar with what can be done.
use super::*;
use kit::{Pane, Tone, SMALL};
use lx_contract::{ListsAction, Track};
use std::collections::HashSet;
use tray::Item;

#[derive(Default)]
pub(super) struct Picked {
    /// The list the songs belong to.
    list: String,
    ids: Vec<String>,
    anchor: String,
    /// A click chooses instead of playing.
    on: bool,
}
impl Picked {
    pub fn active(&self) -> bool {
        self.on || !self.ids.is_empty()
    }
    pub fn has(&self, id: &str) -> bool {
        self.ids.iter().any(|i| i == id)
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// Forgets songs that left the list on screen.
    pub fn follow(&mut self, snap: &KernelSnapshot) {
        if !self.active() {
            return;
        }
        if self.list != snap.active_playlist_id {
            return self.clear();
        }
        let here: HashSet<&str> = snap.tracks.iter().map(|t| t.id.as_str()).collect();
        self.ids.retain(|id| here.contains(id.as_str()));
    }
    pub fn start(&mut self, snap: &KernelSnapshot, ids: Vec<String>) {
        self.anchor = ids.last().cloned().unwrap_or_default();
        *self = Self { list: snap.active_playlist_id.clone(), ids, on: true, anchor: std::mem::take(&mut self.anchor) };
    }
    pub fn click(&mut self, snap: &KernelSnapshot, id: &str, shift: bool) {
        if self.list != snap.active_playlist_id {
            *self = Self { list: snap.active_playlist_id.clone(), on: self.on, ..Default::default() };
        }
        let at = |id: &str| snap.tracks.iter().position(|t| t.id == id);
        if let (true, Some(a), Some(b)) = (shift, at(&self.anchor), at(id)) {
            for t in &snap.tracks[a.min(b)..=a.max(b)] {
                if !self.has(&t.id) {
                    self.ids.push(t.id.clone());
                }
            }
            return;
        }
        self.anchor = id.into();
        match self.ids.iter().position(|i| i == id) {
            Some(i) => {
                self.ids.remove(i);
                // Nothing left means done, unless it was asked for in the menu.
            }
            None => self.ids.push(id.into()),
        }
    }
    /// In the order of the list.
    pub fn sorted(&self, snap: &KernelSnapshot) -> Vec<String> {
        let all: HashSet<&str> = self.ids.iter().map(String::as_str).collect();
        snap.tracks.iter().filter(|t| all.contains(t.id.as_str())).map(|t| t.id.clone()).collect()
    }
}

pub(super) const BAR: i32 = 64;

/// Drawn over the lower end of the list.
pub(super) unsafe fn bar(p: &mut Pane, snap: &KernelSnapshot) {
    let th = p.th;
    let count = p.st.picked.ids.len();
    let label = if count == 0 { "点击歌曲来选择".to_string() } else { format!("已选 {count} 首") };
    let own = own_list(snap) || accounts::editable(snap).is_some();
    let mut buttons: Vec<(&str, &'static str)> = vec![(if count > 0 && count == snap.tracks.len() { "取消全选" } else { "全选" }, "all")];
    if count > 0 {
        buttons.extend([("下一首播放", "queue"), ("添加到…", "add")]);
        if tray::enabled(snap, "integration.downloader") {
            buttons.push(("下载", "download"));
        }
        if own {
            buttons.push(("移除", "remove"));
        }
        buttons.push(("更多…", "more"));
    }
    buttons.push(("完成", "done"));
    let text = language::width(p.dc, p.st.fonts[SMALL], &label) + p.px(4);
    let widths: Vec<i32> = buttons.iter().map(|b| p.chip_width(b.0)).collect();
    let gap = p.px(6);
    let all = p.px(18) + text + p.px(12) + widths.iter().sum::<i32>() + gap * (buttons.len() as i32 - 1) + p.px(10);
    let w = all.min(p.width());
    let r = rc(p.area.left + (p.width() - w) / 2, p.area.bottom - p.px(56), w, p.px(46));
    let line = p.hairline();
    p.fill(RECT { top: r.top + p.px(2), bottom: r.bottom + p.px(3), ..r }, 23, Some(argb_rgb(0, 0, 0, if th.dark { 90 } else { 28 })), None);
    p.fill(r, 23, Some(argb(if th.dark { &th.bg_surface_hover } else { &th.bg_surface }, 255)), Some(line));
    p.hit(r, HitAction::Nothing);
    p.text(SMALL, rc(r.left + p.px(18), r.top, text, p.px(46)), &label, &th.text_primary, kit::LEFT);
    let mut x = r.left + p.px(18) + text + p.px(12);
    for ((name, op), w) in buttons.into_iter().zip(widths) {
        let tone = match op {
            "done" => Tone::Primary,
            "all" => Tone::Quiet,
            _ => Tone::Plain,
        };
        p.button(rc(x, r.top + p.px(9), w, p.px(28)), name, tone, Some(HitAction::Later(PostAction::Picked(op))));
        x += w + gap;
    }
}

/// Songs can be taken out of the list on screen.
pub(super) fn own_list(snap: &KernelSnapshot) -> bool {
    snap.active_playlist_id.starts_with("native:") || snap.active_playlist_id.starts_with("doubles:") || lists::local(snap)
}
fn lists(action: ListsAction) -> HitAction {
    HitAction::Run(KernelCommand::Lists { action })
}
pub(super) fn state() -> Option<KernelSnapshot> {
    let kernel = tray::kernel()?;
    let snap = kernel.lock().unwrap_or_else(|e| e.into_inner()).snapshot("Win32");
    let home = STATE.with(|c| c.try_borrow().is_ok_and(|st| st.as_ref().is_some_and(|st| st.page == "home")));
    Some(if home { snap.at_home() } else { snap })
}

pub(super) unsafe fn act(h: HWND, op: &str) {
    let Some(snap) = state() else { return };
    let Some((list, ids)) = STATE.with(|c| {
        let state = c.borrow();
        let picked = &state.as_ref()?.picked;
        Some((picked.list.clone(), picked.sorted(&snap)))
    }) else { return };
    if op == "remove" && list != snap.active_playlist_id {
        if let Some(kernel) = tray::kernel() {
            kernel.lock().unwrap_or_else(|e| e.into_inner()).set_notice(CHANGED);
            InvalidateRect(h, null(), 0);
        }
        return;
    }
    match op {
        "all" => {
            STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
                let all: Vec<String> = snap.tracks.iter().map(|t| t.id.clone()).collect();
                let full = st.picked.ids.len() == all.len();
                st.picked.start(&snap, if full { Vec::new() } else { all });
            });
            InvalidateRect(h, null(), 0);
            return;
        }
        "queue" => tray::act(h, lists(ListsAction::Queue { track_ids: ids })),
        "add" => {
            let Some(items) = targets(&snap, &ids, false) else { return };
            if !tray::choose(h, items) {
                return;
            }
        }
        "download" => run_post_action(h, PostAction::DownloadAs(ids)),
        "remove" => {
            if !remove_songs(h, &list, ids) {
                return;
            }
        }
        "more" => {
            let about = own::About { tracks: ids.clone(), ..Default::default() };
            if !tray::choose_about(h, menu(&snap, ids), "song", about) {
                return;
            }
        }
        _ => {}
    }
    STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { st.picked.clear() });
    InvalidateRect(h, null(), 0);
}
const CHANGED: &str = "歌单已变化，未移除歌曲。请重新选择。";
const UNCHECKED: &str = "没能查清哪些歌单会受影响，未移除歌曲。请稍后重试。";

/// Even “ok” needs a confirmation: another device can add a song to a list before the write.
fn local_question(
    list: &str,
    ids: &[String],
    ask: impl FnOnce(ListsAction) -> Result<(String, Option<String>), String>,
) -> Result<(Option<String>, String), &'static str> {
    let (text, confirmation) = ask(ListsAction::AskRemove { track_ids: ids.to_vec(), list_id: list.into() }).map_err(|_| UNCHECKED)?;
    let confirmation = confirmation.filter(|v| !v.trim().is_empty()).ok_or(UNCHECKED)?;
    if text.trim().is_empty() {
        return Err(UNCHECKED);
    }
    let question = (text != "ok").then(|| format!("从本地音乐移除 {} 首？{text}", ids.len()));
    Ok((question, confirmation))
}

fn platform_question(snap: &KernelSnapshot, ids: &[String]) -> Result<String, &'static str> {
    let platform = accounts::editable(snap).ok_or(CHANGED)?;
    Ok(match ids {
        [id] => {
            let song = snap.tracks.iter().find(|t| &t.id == id).ok_or(CHANGED)?;
            format!("把「{}」从平台歌单「{}」中移除？手机等其他设备上也会一起移除。", song.title, platform.name)
        }
        _ => format!("把 {} 首歌曲从平台歌单「{}」中移除？手机等其他设备上也会一起移除。", ids.len(), platform.name),
    })
}

/// The dialog runs its own message loop. Check the screen again afterwards, but keep the original
/// confirmation for the transaction that checks which lists would lose songs.
pub(super) unsafe fn remove_songs(h: HWND, list: &str, ids: Vec<String>) -> bool {
    let Some(kernel) = tray::kernel() else { return false };
    let page = || STATE.with(|c| c.try_borrow().ok()?.as_ref().map(|st| st.page.clone()));
    let result = (|| {
        let from = page().ok_or(CHANGED)?;
        let mut k = kernel.lock().unwrap_or_else(|e| e.into_inner());
        let snap = k.snapshot("Win32");
        if ids.is_empty() || snap.active_playlist_id != list || !matches!(from.as_str(), "library" | "search") {
            return Err(CHANGED);
        }
        let (list_id, question, confirmation) = if list == "local:all" {
            let (question, confirmation) = local_question(list, &ids, |action| {
                let text = k.execute(KernelCommand::Lists { action })?;
                Ok((text, k.removal_confirmation()))
            })?;
            (list.to_owned(), question, confirmation)
        } else if let Some(id) = list.strip_prefix("doubles:") {
            (format!("native:{id}"), None, String::new())
        } else if list.starts_with("native:") {
            (list.to_owned(), None, String::new())
        } else {
            (String::new(), Some(platform_question(&snap, &ids)?), String::new())
        };
        if let Some(text) = question {
            drop(snap);
            drop(k);
            if form::show(h, "移除歌曲", &text, "移除", Vec::new(), &|_| Ok(())).is_none() {
                return Ok(false);
            }
            if page().as_ref() != Some(&from) {
                return Err(CHANGED);
            }
            k = kernel.lock().unwrap_or_else(|e| e.into_inner());
            let now = k.snapshot("Win32");
            if now.active_playlist_id != list || (list_id.is_empty() && platform_question(&now, &ids)? != text) {
                return Err(CHANGED);
            }
        }
        let action = ListsAction::Remove { track_ids: ids, list_id, confirmation };
        Ok(k.execute(KernelCommand::Lists { action }).is_ok())
    })();
    if let Err(reason) = result {
        kernel.lock().unwrap_or_else(|e| e.into_inner()).set_notice(reason);
    }
    InvalidateRect(h, null(), 0);
    result.unwrap_or(false)
}
/// A local song whose file is somewhere else now.
pub(super) unsafe fn relocate(h: HWND, id: String) {
    let filter = "音频文件\0*.mp3;*.flac;*.wav;*.m4a;*.ogg;*.aac;*.ape;*.wma;*.opus;*.aiff;*.aif;*.dsf;*.dff\0所有文件 (*.*)\0*.*\0\0";
    if let Some(path) = pick_single_file(h, "这首歌现在在哪里", filter, false, "") {
        tray::act(h, lists(ListsAction::Relocate { track_id: id, path }));
    }
}

/// The lists songs can go to.
fn targets(snap: &KernelSnapshot, ids: &[String], take: bool) -> Option<Vec<Item>> {
    targets_but(snap, ids, take, snap.active_playlist_id.trim_start_matches("doubles:").trim_start_matches("native:"))
}
/// The same without the list `here`, which has the songs already. Empty for songs that are not of the list on screen.
pub(super) fn targets_but(snap: &KernelSnapshot, ids: &[String], take: bool, here: &str) -> Option<Vec<Item>> {
    if !tray::enabled(snap, "library.native-sqlite") {
        return None;
    }
    let add = |list_id: &str| lists(ListsAction::Add { list_id: list_id.into(), track_ids: ids.to_vec(), take, new_list: String::new() });
    let mut items = vec![Item::Do("新建歌单…".into(), HitAction::Later(PostAction::NewListOf(ids.to_vec(), take))), Item::Line];
    for list in snap.playlists.iter().filter(|l| l.id.starts_with("native:") && !["native:history", "native:queue"].contains(&l.id.as_str())) {
        if !list.id.ends_with(here) || here.is_empty() {
            items.push(Item::List(list.name.clone(), add(&list.id)));
        }
    }
    Some(items)
}
/// Where the playing song is kept: any list of the library, and the lists of accounts.
pub(super) unsafe fn collect(h: HWND) {
    let Some(snap) = state() else { return };
    let p = &snap.playback;
    let Some(t) = &p.current_track else { return };
    let mut items = vec![Item::Head(t.title.clone(), language::say("添加到歌单").into_owned(), t.cover.clone(), 0)];
    if tray::enabled(&snap, "library.native-sqlite") {
        for l in snap.playlists.iter().filter(|l| l.id.starts_with("native:") && !["native:history", "native:queue"].contains(&l.id.as_str())) {
            let on = p.kept_in.contains(&l.id);
            items.push(Item::Kept(l.name.clone(), on, lists(ListsAction::Put { list_id: l.id.clone(), track_id: t.id.clone(), on: !on })));
        }
        items.push(Item::Do("新建歌单…".into(), HitAction::Later(PostAction::NewListOf(vec![t.id.clone()], false))));
    }
    if snap.accounts.enabled {
        items.push(Item::Line);
        let mut any = false;
        for a in snap.accounts.accounts.iter().filter(|a| a.source == t.platform || a.source != "bili") {
            any = true;
            let add = |list: &lx_contract::AccountPlaylistDto| HitAction::Run(KernelCommand::Account { action: lx_contract::AccountAction::Add { id: a.id.clone(), playlist: list.id.clone(), tracks: vec![t.id.clone()] } });
            let mut inner: Vec<Item> = a.playlists.iter().filter(|l| l.editable).map(|l| Item::List(l.name.clone(), add(l))).collect();
            if inner.is_empty() {
                inner.push(Item::Note((if a.loading { "正在加载…" } else { "没有可以收藏的歌单" }).into()));
            }
            items.push(Item::Sub(format!("{} · {}", a.label, a.nickname), inner));
        }
        if !any {
            items.push(Item::Do("登录平台账号，收藏到平台歌单…".into(), HitAction::SwitchPage("accounts".into())));
        }
    }
    tray::choose(h, items);
}
pub(super) unsafe fn new_list(h: HWND, track_ids: Vec<String>, take: bool) {
    if let Some(name) = form::ask(h, "新建歌单", "") {
        tray::act(h, lists(ListsAction::Add { list_id: String::new(), track_ids, take, new_list: name }));
    }
}
pub(super) unsafe fn place(h: HWND, track_ids: Vec<String>) {
    let Some(snap) = state() else { return };
    let now = snap.tracks.iter().position(|t| Some(&t.id) == track_ids.first()).map(|i| (i + 1).to_string()).unwrap_or_default();
    let check = |v: &[String]| match v[0].trim().parse::<usize>() {
        std::result::Result::Ok(n) if n > 0 => std::result::Result::Ok(()),
        _ => Err("请输入大于 0 的数字".to_string()),
    };
    let fields = vec![form::Field::new("", now, form::Kind::Text)];
    if let Some(position) = form::show(h, "移到第几位", "", "移动", fields, &check).and_then(|v| v[0].trim().parse().ok()) {
        // With a filter the number counts the songs that are seen.
        if snap.playlist_filter.is_empty() {
            tray::act(h, lists(ListsAction::Place { track_ids, position: Some(position), before: None, after: None }));
        } else if let Some(command) = reorder::send(&snap, track_ids, position - 1) {
            tray::act(h, HitAction::Run(command));
        }
    }
}

/// What the "…" button and the right mouse button show for one song or several.
pub(super) fn menu(snap: &KernelSnapshot, ids: Vec<String>) -> Vec<Item> {
    use Item::*;
    let songs: Vec<&Track> = snap.tracks.iter().filter(|t| ids.contains(&t.id)).collect();
    let Some(first) = songs.first() else { return Vec::new() };
    let one = songs.len() == 1;
    let id = || first.id.clone();
    let run = HitAction::Run;
    let later = HitAction::Later;
    let library = tray::enabled(snap, "library.native-sqlite");
    let local = songs.iter().all(|t| t.platform == "local");
    // First what is wanted every day, in the same order as on the web page. Everything else is one step further.
    let (mut items, mut rest) = (Vec::new(), Vec::new());
    if one {
        let seed = snap.tracks.iter().position(|t| t.id == first.id).unwrap_or(0);
        items.push(Head(first.title.clone(), first.artist.clone(), first.cover.clone(), seed));
        items.push(Do("播放".into(), run(snap.play(&first.id))));
    }
    if library {
        items.push(Do("下一首播放".into(), lists(ListsAction::Queue { track_ids: ids.clone() })));
        if one {
            items.push(Do((if first.liked { "取消喜欢" } else { "喜欢" }).into(), run(KernelCommand::ToggleLike { track_id: id() })));
        }
        items.extend(targets(snap, &ids, false).map(|t| Sub("添加到歌单".into(), t)));
    }
    if !local && tray::enabled(snap, "integration.downloader") {
        items.push(Do("下载…".into(), later(PostAction::DownloadAs(ids.clone()))));
    }
    if one && first.missing {
        items.push(Do("重新定位…".into(), later(PostAction::Relocate(id()))));
    }
    if own_list(snap) || accounts::editable(snap).is_some() {
        items.push(Do(if lists::local(snap) { "从本地音乐移除" } else { "从歌单移除" }.into(), later(PostAction::RemoveSongs(snap.active_playlist_id.clone(), ids.clone()))));
    }
    if one {
        items.push(Do("选择多首".into(), later(PostAction::PickSongs(ids.clone()))));
    }

    if library && own_list(snap) && !lists::local(snap) {
        rest.extend(targets(snap, &ids, true).map(|t| Sub("移动到歌单".into(), t)));
    }
    let same = songs.iter().all(|t| t.platform == first.platform);
    let mut platform = Vec::new();
    for a in snap.accounts.accounts.iter().filter(|a| same && a.source == first.platform) {
        for list in a.playlists.iter().filter(|p| p.editable) {
            let action = lx_contract::AccountAction::Add { id: a.id.clone(), playlist: list.id.clone(), tracks: ids.clone() };
            platform.push(List(format!("{} · {}", list.name, a.nickname), run(KernelCommand::Account { action })));
        }
    }
    if !platform.is_empty() {
        rest.push(Sub("加入平台歌单".into(), platform));
    }
    if library && snap.active_playlist_id.starts_with("native:") && snap.active_playlist_id != "native:history" {
        rest.push(Do("调整位置…".into(), later(PostAction::PlaceSongs(ids.clone()))));
    }
    if one {
        rest.push(Line);
        let query = format!("{} {}", first.title, first.artist);
        rest.push(Do("搜索这首歌".into(), HitAction::RunOn(KernelCommand::SearchOnline { query, source: "all".into(), search_lists: false }, "search")));
        rest.push(Do("同歌手作品".into(), HitAction::RunOn(KernelCommand::LoadRelated { track_id: id(), artist_only: true }, "library")));
        // These name no album, or it leads nowhere.
        if first.has_album() {
            rest.push(Do("查看专辑".into(), HitAction::RunOn(KernelCommand::LoadAlbum { track_id: id() }, "library")));
        }
        rest.push(Do("相似歌曲".into(), HitAction::RunOn(KernelCommand::LoadRelated { track_id: id(), artist_only: false }, "library")));
        rest.push(Line);
        if snap.song_key.enabled && snap.playback.current_track.as_ref().is_some_and(|t| t.id == first.id) {
            rest.push(Do("歌曲调性…".into(), later(PostAction::Key)));
        }
        if local && tray::enabled(snap, "dsp.wav-converter") {
            rest.push(Do("转换格式…".into(), later(PostAction::ConvertTrack(id()))));
        }
        let name = if first.artist.is_empty() { first.title.clone() } else { format!("{} - {}", first.title, first.artist) };
        rest.push(Do("复制歌名".into(), later(PostAction::CopyText(name))));
        if !first.page.is_empty() {
            rest.push(Do("在网页中打开".into(), later(PostAction::OpenUrl(first.page.clone()))));
        }
    }
    if tray::enabled(snap, "library.dislike-list") {
        rest.push(Line);
        rest.push(Do("不喜欢，以后跳过".into(), match one {
            true => run(KernelCommand::ToggleDislike { track_id: id() }),
            false => lists(ListsAction::Dislike { track_ids: ids }),
        }));
    }
    while matches!(rest.first(), Some(Line)) {
        rest.remove(0);
    }
    if !rest.is_empty() {
        items.push(Line);
        items.push(Sub("更多".into(), rest));
    }
    items
}
/// The button of a row that puts its song into a list.
pub(super) unsafe fn add_to(h: HWND, ids: Vec<String>) {
    if let Some(items) = state().and_then(|snap| targets(&snap, &ids, false)) {
        tray::choose(h, items);
    }
}
pub(super) unsafe fn pick(h: HWND, ids: Vec<String>) {
    let Some(snap) = state() else { return };
    STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { st.picked.start(&snap, ids) });
    InvalidateRect(h, null(), 0);
}
/// Songs the right mouse button was pressed on: all chosen ones when it is among them.
pub(super) fn under(id: &str, snap: &KernelSnapshot) -> Vec<String> {
    STATE.with(|c| c.borrow().as_ref().filter(|st| st.picked.has(id)).map(|st| st.picked.sorted(snap))).unwrap_or_else(|| vec![id.into()])
}

#[test]
fn local_preflight_requires_a_reply_for_the_original_list() {
    let ids = vec!["file-1".to_owned()];
    let check = |answer| local_question("local:all", &ids, |action| {
        assert!(matches!(action, ListsAction::AskRemove { list_id, track_ids } if list_id == "local:all" && track_ids == ids));
        answer
    });
    assert_eq!(check(Err("failed".into())), Err(UNCHECKED));
    let confirmation = "original".to_owned();
    for text in ["", "  "] {
        assert_eq!(check(Ok((text.into(), Some(confirmation.clone())))), Err(UNCHECKED));
    }
    for text in ["ok", "歌单「春天」"] {
        for missing in [None, Some(String::new()), Some("  ".into())] {
            assert_eq!(check(Ok((text.into(), missing))), Err(UNCHECKED));
        }
    }
    assert_eq!(check(Ok(("ok".into(), Some(confirmation.clone())))), Ok((None, confirmation.clone())));
    let long = "「很长的歌单」".repeat(6000);
    assert_eq!(check(Ok((long.clone(), Some(confirmation.clone())))), Ok((Some(format!("从本地音乐移除 1 首？{long}")), confirmation)));
}
