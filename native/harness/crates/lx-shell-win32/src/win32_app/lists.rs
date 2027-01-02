use super::*;
use windows_sys::Win32::UI::Controls::Dialogs::OFN_ALLOWMULTISELECT;
use super::form::ask;
use lx_contract::{platform_name, ListsAction, PlaylistSummary};
use tray::Item;

pub(super) unsafe fn files(h: HWND, title: &str) -> Vec<String> {
    let mut buf = vec![0u16; 65536];
    let filter =
        wide("音乐文件\0*.mp3;*.flac;*.wav;*.m4a;*.aac;*.ogg;*.alac;*.opus\0所有文件\0*.*\0");
    let title = wide(title);
    let mut dialog: OPENFILENAMEW = std::mem::zeroed();
    dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = h;
    dialog.lpstrTitle = title.as_ptr();
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = buf.as_mut_ptr();
    dialog.nMaxFile = buf.len() as u32;
    dialog.Flags = OFN_EXPLORER
        | OFN_ALLOWMULTISELECT
        | OFN_FILEMUSTEXIST
        | OFN_NOCHANGEDIR
        | OFN_PATHMUSTEXIST;
    if GetOpenFileNameW(&mut dialog) == 0 {
        return Vec::new();
    }
    let mut list = buf
        .split(|c| *c == 0)
        .take_while(|p| !p.is_empty())
        .map(String::from_utf16_lossy);
    let Some(first) = list.next() else {
        return Vec::new();
    };
    let files = list
        .map(|file| Path::new(&first).join(file).to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if files.is_empty() {
        vec![first]
    } else {
        files
    }
}

fn lists(action: ListsAction) -> HitAction {
    HitAction::Run(KernelCommand::Lists { action })
}

/// A new list.
pub(super) unsafe fn edit(h: HWND) {
    let Some(name) = ask(h, "新建歌单", "") else { return };
    tray::run(h, KernelCommand::CreatePlaylist { name });
    STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            (st.page, st.scroll_y, st.list_offset) = ("library".into(), 0, usize::MAX);
        }
    });
}
/// Reads the folders with songs on this computer.
pub(super) const LOCAL_PLUGIN: &str = "library.local-folder";
/// Whether the songs on this computer are open.
pub(super) fn local(snap: &KernelSnapshot) -> bool {
    snap.active_playlist_id.starts_with("local:")
}

/// The sidebar leaves out the songs to play next and those tried while there are none. The library shows them all the same.
pub(super) fn beside(list: &PlaylistSummary) -> bool {
    list.count > 0 || !["native:queue", "native:default"].contains(&list.id.as_str())
}
/// Asks before a list is emptied: how many songs go, and where else. Nothing for lists of a platform and empty ones.
pub(super) fn clearing(snap: &KernelSnapshot, id: &str) -> Option<HitAction> {
    let list = snap.playlists.iter().find(|l| l.id == id && l.count > 0)?;
    let shared = snap.sync.enabled && snap.sync.role != "off" && snap.sync.kinds.iter().any(|k| k == "list") || snap.cloud.enabled && snap.cloud.auto && !snap.cloud.url.is_empty();
    let mut text = format!("清空「{}」的 {} 首歌曲？音乐文件会保留。", list.name, list.count);
    if shared && !["native:history", "native:queue"].contains(&id) {
        text += "其他设备上也会清空。";
    }
    if list.follow {
        text += "会停止和平台自动同步，平台上的歌单不受影响。";
    }
    Some(HitAction::Later(PostAction::Confirm(Box::new(kit::Confirm {
        title: "清空列表",
        text,
        button: "清空",
        command: KernelCommand::Lists { action: ListsAction::Clear { list_id: id.into() } },
    }))))
}
/// What can be done with a list as a whole.
fn list_items(snap: &KernelSnapshot, list: &PlaylistSummary) -> Vec<Item> {
    use Item::*;
    let id = || list.id.clone();
    let later = HitAction::Later;
    let mut items = Vec::new();
    let Some(raw) = list.id.strip_prefix("native:") else { return items };
    if !list.platform.is_empty() {
        items.push(Do(format!("从{}更新", platform_name(&list.platform)), lists(ListsAction::Update { list_id: id() })));
        items.push(Mark("和平台自动同步".into(), list.follow, lists(ListsAction::Follow { list_id: id(), on: !list.follow })));
        if !list.page.is_empty() {
            items.push(Do("在网页中打开".into(), later(PostAction::OpenUrl(list.page.clone()))));
        }
        items.push(Line);
    }
    if raw != "history" && list.count > 1 {
        let sort = |by: &str, order: &str| lists(ListsAction::Sort { list_id: id(), by: by.into(), order: order.into() });
        let mut kinds = Vec::new();
        for (by, up, down) in [("name", "歌名 A 到 Z", "歌名 Z 到 A"), ("artist", "歌手 A 到 Z", "歌手 Z 到 A"), ("album", "专辑 A 到 Z", "专辑 Z 到 A"), ("duration", "时长从短到长", "时长从长到短"), ("platform", "按平台", "")] {
            kinds.push(Do(up.into(), sort(by, "up")));
            if !down.is_empty() {
                kinds.push(Do(down.into(), sort(by, "down")));
            }
        }
        kinds.extend([Line, Do("随机打乱".into(), sort("name", "random"))]);
        items.push(Sub("排序".into(), kinds));
        items.push(Do("查找重复歌曲".into(), HitAction::RunOn(KernelCommand::Lists { action: ListsAction::Doubles { list_id: id() } }, "library")));
    }
    if !["history", "queue"].contains(&raw) && tray::enabled(snap, "library.local-folder") {
        items.push(Do("添加本地歌曲…".into(), later(PostAction::AddFiles(id()))));
    }
    if list.count > 0 {
        items.push(Do("导出歌单…".into(), later(PostAction::ExportList(id(), list.name.clone()))));
    }
    items.push(Line);
    if list.removable {
        let own: Vec<_> = snap.playlists.iter().filter(|p| p.removable).collect();
        let at = own.iter().position(|p| p.id == list.id).unwrap_or(0);
        items.push(Do("重命名…".into(), later(PostAction::RenameList(id(), list.name.clone()))));
        if at > 0 {
            items.push(Do("上移".into(), lists(ListsAction::Arrange { list_id: id(), position: at })));
        }
        if at + 1 < own.len() {
            items.push(Do("下移".into(), lists(ListsAction::Arrange { list_id: id(), position: at + 2 })));
        }
        items.push(Do("删除歌单".into(), later(PostAction::Confirm(Box::new(kit::Confirm {
            title: "删除歌单",
            text: format!("删除歌单「{}」？音乐文件会保留。", list.name),
            button: "删除",
            command: KernelCommand::DeletePlaylist { playlist_id: id() },
        })))));
    }
    items.extend(clearing(snap, &list.id).map(|ask| Do("清空歌单…".into(), ask)));
    items
}
pub(super) unsafe fn menu(h: HWND, id: &str) {
    let Some(snap) = picked::state() else { return };
    if let Some(list) = snap.playlists.iter().find(|p| p.id == id) {
        let mut items = list_items(&snap, list);
        if items.iter().all(|i| matches!(i, Item::Line)) {
            items = vec![Item::Note("还没有歌曲".into())];
        }
        tray::choose_about(h, items, "list", own::About { list: id.into(), ..Default::default() });
    }
}
pub(super) unsafe fn rename(h: HWND, playlist_id: String, old: &str) {
    if let Some(new_name) = ask(h, "重命名歌单", old) {
        tray::run(h, KernelCommand::RenamePlaylist { playlist_id, new_name });
    }
}
pub(super) unsafe fn export(h: HWND, list_id: String, name: &str) {
    let safe: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let filter = "洛雪歌单 (*.lxmc)\0*.lxmc\0JSON (*.json)\0*.json\0文本 (*.txt)\0*.txt\0表格 (*.csv)\0*.csv\0\0";
    let Some(path) = pick_file_named(h, "导出歌单", filter, true, "lxmc", &format!("{safe}.lxmc")) else { return };
    save(h, &path.clone(), KernelCommand::Lists { action: ListsAction::Export { list_id, path } });
}
/// Runs a command that writes a new file, in place of an old one the user agreed to lose.
pub(super) unsafe fn save(h: HWND, path: &str, cmd: KernelCommand) {
    kit::replacing(path, || {
        let Some(k) = tray::kernel() else { return false };
        let mut k = k.lock().unwrap_or_else(|e| e.into_inner());
        match k.execute(cmd) {
            Result::Ok(_) => true,
            Err(e) => {
                k.set_notice(e);
                false
            }
        }
    });
    InvalidateRect(h, null(), 0);
}

/// "3 小时前更新"
fn since(updated: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    match now.saturating_sub(updated) {
        s if s < 120 => "刚刚更新".into(),
        s if s < 3600 => format!("{} 分钟前更新", s / 60),
        s if s < 86400 => format!("{} 小时前更新", s / 3600),
        s => format!("{} 天前更新", s / 86400),
    }
}

/// All lists: those every player has, those kept from platforms, and own ones.
pub(super) unsafe fn shelf(mut p: kit::Pane, snap: &KernelSnapshot) {
    use kit::*;
    let th = p.th;
    let head = p.header("我的曲库", "");
    let mut right = head.right;
    for (label, action) in [("导入歌单文件…", HitAction::Later(PostAction::ImportBackup)), ("新建歌单", HitAction::CreateQuickPlaylist)] {
        let w = p.chip_width(label);
        p.button(rc(right - w, head.top + p.px(3), w, p.px(28)), label, Tone::Plain, Some(action));
        right -= w + p.px(8);
    }
    // The songs of this computer are no list, and are looked for right here.
    let here = PlaylistSummary { id: "local:all".into(), name: "本地音乐".into(), count: snap.local_songs, ..Default::default() };
    let mut base: Vec<_> = snap.playlists.iter().filter(|l| !l.removable).collect();
    if tray::enabled(snap, LOCAL_PLUGIN) {
        base.insert(1.min(base.len()), &here);
    }
    let (kept, own): (Vec<_>, Vec<_>) = snap.playlists.iter().filter(|l| l.removable).partition(|l| !l.platform.is_empty());
    const ROW: i32 = 70;
    let gap = p.px(12);
    let n = ((p.width() + gap) / (p.px(210) + gap)).max(1);
    let wide = (p.width() - gap * (n - 1)) / n;
    let rows = (base.len() as i32 + n - 1) / n;
    let parts = [("收藏的歌单", &kept, "打开歌单广场或搜索里的歌单，点「收藏为歌单」，就会出现在这里"), ("自建歌单", &own, "还没有自己建的歌单")];
    let tall = |p: &Pane, list: &Vec<&PlaylistSummary>| p.px(34) + if list.is_empty() { p.px(40) } else { Grid::new(p, list.len()).height };
    let content = rows * (p.px(ROW) + gap) + p.px(8) + parts.iter().map(|x| tall(&p, x.1)).sum::<i32>();
    let mut y = p.scroll(content);
    for (i, l) in base.iter().enumerate() {
        let r = rc(p.area.left + i as i32 % n * (wide + gap), y + i as i32 / n * (p.px(ROW) + gap), wide, p.px(ROW));
        if !p.visible(&r) {
            continue;
        }
        p.card(r);
        if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
            let fill = p.tint(false);
            p.fill(r, 16, Some(fill), None);
        }
        let face = rc(r.left + p.px(10), r.top + p.px(10), p.px(50), p.px(50));
        tone::face(&mut p, face, l, i, 12);
        let (left, w) = (face.right + p.px(12), r.right - face.right - p.px(22));
        let at = rc(left, r.top + p.px(14), w, p.px(22));
        name(&mut p, at, l);
        p.text(CAPTION, rc(left, r.top + p.px(36), w, p.px(18)), &format!("{} 首", l.count), &th.text_muted, LEFT);
        p.hit(r, HitAction::OpenPlaylist(l.id.clone()));
        if l.count > 0 {
            p.play_over(r, (r.right, r.bottom - p.px(7)), KernelCommand::Lists { action: ListsAction::Play { list_id: l.id.clone(), track_id: String::new() } });
        }
    }
    y += rows * (p.px(ROW) + gap) + p.px(8);
    for (title, list, none) in parts {
        p.text(HEADING, rc(p.area.left, y, p.width(), p.px(24)), title, &th.text_primary, LEFT);
        let top = y + p.px(34);
        if list.is_empty() {
            p.text(CAPTION, rc(p.area.left, top, p.width(), p.px(20)), none, &th.text_muted, LEFT);
        }
        let grid = Grid::new(&p, list.len());
        for (i, l) in list.iter().enumerate() {
            let r = grid.cell(&p, top, i);
            let platform = if l.platform.is_empty() { String::new() } else { format!(" · {}", platform_name(&l.platform)) };
            p.tile(r, &l.cover, i + 1, &l.name, &format!("{} 首{platform}", l.count), HitAction::OpenPlaylist(l.id.clone()));
            if l.count > 0 {
                p.play_over(r, (r.right, r.top + r.right - r.left), KernelCommand::Lists { action: ListsAction::Play { list_id: l.id.clone(), track_id: String::new() } });
            }
        }
        y += tall(&p, list);
    }
    p.end_scroll();
}

/// The page a list was opened from.
fn back(st: &UiState, snap: &KernelSnapshot) -> Option<(&'static str, &'static str)> {
    let from_search = st.search_lists && snap.search_songlists.iter().any(|item| snap.active_playlist_id == format!("songlist:{}:{}", item.source, item.id));
    match snap.active_playlist_id.starts_with("account:") {
        true => Some(("‹ 平台音乐", "accounts")),
        false if from_search => Some(("‹ 搜索结果", "search")),
        false => snap.playlists.iter().any(|l| l.id == snap.active_playlist_id).then_some(("‹ 我的曲库", "shelf")),
    }
}
/// How many songs there are and where they come from, and what went wrong with them. `long` also says how long they take.
fn about(snap: &KernelSnapshot, long: bool) -> (String, String) {
    let (mut count, mut trouble) = (format!("{} 首", snap.tracks.len()), String::new());
    let minutes = (snap.tracks.iter().map(|t| t.duration_sec as u64).sum::<u64>() + 30) / 60;
    if long && minutes > 0 {
        count += &if minutes < 60 { format!(" · {minutes} 分钟") } else { format!(" · {} 小时 {} 分钟", minutes / 60, minutes % 60) };
    }
    if let Some(list) = snap.playlists.iter().find(|l| l.id == snap.active_playlist_id && !l.platform.is_empty()) {
        count += &format!(" · {}", platform_name(&list.platform));
        if list.updating {
            count += " · 正在更新…";
        } else if list.updated > 0 {
            count += &format!(" · {}", since(list.updated));
        }
        if !list.updating && !list.failed.is_empty() {
            trouble = format!("上次同步失败：{}", list.failed);
        }
    }
    (count, trouble)
}
/// A round button with a picture.
unsafe fn round(p: &mut kit::Pane, r: RECT, name: &str, accent: bool, action: HitAction, draw: impl Fn(*mut GpGraphics, f32, f32, u32)) {
    if !own::drawn(&r, name) {
        return;
    }
    let th = p.th;
    let over = p.over(&r);
    let fill = if accent { argb(&th.accent, if over { 225 } else { 255 }) } else { p.tint(over) };
    p.fill(r, 99, Some(fill), None);
    if !p.g.is_null() {
        draw(p.g, (r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2., argb(if accent { &th.accent_text } else { &th.text_primary }, 255));
    }
    p.hint(r, name);
    p.hit(r, action);
}
/// The list below a large picture, which scrolls away with the songs.
unsafe fn with_cover(p: kit::Pane, snap: &KernelSnapshot) {
    use kit::*;
    let back = back(p.st, snap);
    let top = if back.is_some() { p.px(38) } else { p.px(6) };
    let side = p.px(if p.width() < p.px(560) { 120 } else { 176 });
    let (count, trouble) = about(snap, true);
    let note = if trouble.is_empty() { count } else { format!("{count} · {trouble}") };
    let cover = tone::cover(snap).to_owned();
    let list = snap.playlists.iter().find(|l| l.id == snap.active_playlist_id);
    let head = top + side + p.px(20);
    tracks::around(p, snap, head, 0, |p, y, below| {
        if below || y + head < p.area.top {
            return;
        }
        let th = p.th;
        if let Some((label, page)) = back {
            let w = p.chip_width(label);
            p.button(rc(p.area.left - p.px(10), y, w, p.px(28)), label, Tone::Quiet, Some(HitAction::SwitchPage(page.into())));
        }
        let art = rc(p.area.left, y + top, side, side);
        if !p.g.is_null() {
            gp_soft_shadow(p.g, art, p.px(14) as f32, th.dark);
        }
        match list.filter(|_| cover.is_empty()) {
            Some(l) => tone::face(p, art, l, 1, 14),
            None => p.art(art, &cover, 1, 14),
        }
        let left = art.right + p.px(24);
        let w = p.area.right - left;
        let big = p.px(48);
        let line = art.bottom - big;
        let wide = |p: &Pane, font: usize| language::width(p.dc, p.st.fonts[font], &snap.active_playlist_title);
        // A long name gets smaller letters before it is cut.
        let font = if side < p.px(176) || wide(p, 7) > w { TITLE } else { 7 };
        p.text(CAPTION, rc(left, line - p.px(36), w, p.px(20)), &note, &th.text_secondary, LEFT);
        p.text(font, rc(left, line - p.px(36 + 54), w, p.px(50)), &snap.active_playlist_title, &th.text_primary, LEFT);
        let mut x = left;
        if !snap.tracks.is_empty() {
            let all = |shuffle| HitAction::Run(KernelCommand::PlayAll { shuffle, list_id: String::new() });
            let size = p.px(16) as f32;
            round(p, rc(x, line, big, big), "播放全部", true, all(false), |g, x, y, c| draw_transport_icon(g, x, y, size, 0, c));
            x += big + p.px(10);
            let r = rc(x, line + p.px(4), p.px(40), p.px(40));
            let size = p.px(15) as f32;
            round(p, r, "随机播放", false, all(true), |g, x, y, c| draw_apple_icon(g, x, y, size, AppleIcon::Shuffle, c));
            x = r.right + p.px(10);
        }
        let r = rc(x, line + p.px(4), p.px(40), p.px(40));
        let size = p.px(15) as f32;
        round(p, r, "更多", false, HitAction::Later(PostAction::LibraryMenu), |g, x, y, c| draw_apple_icon(g, x, y, size, AppleIcon::More, c));
        x = r.right + p.px(10);
        if !snap.active_playlist_id.is_empty() && !snap.active_playlist_id.starts_with("native:") && !local(snap) && !snap.tracks.is_empty() {
            let w = p.chip_width("收藏为歌单");
            p.button(rc(x, line + p.px(10), w, p.px(28)), "收藏为歌单", Tone::Plain, Some(lists(ListsAction::Keep { name: String::new() })));
            x += w + p.px(10);
        }
        if local(snap) && tray::enabled(snap, LOCAL_PLUGIN) {
            let w = p.chip_width("添加…");
            p.button(rc(x, line + p.px(10), w, p.px(28)), "添加…", Tone::Plain, Some(HitAction::Later(PostAction::PickLocalAudio)));
            x += w + p.px(10);
        }
        let w = (p.area.right - x).clamp(p.px(96), p.px(200));
        find::field(p, rc(p.area.right - w, line + p.px(7), w, p.px(34)), find::Where::List, &snap.playlist_filter);
    });
}

/// Whether the name comes from the user or a platform. Those are the same in every language.
pub(super) fn named_by_user(l: &lx_contract::PlaylistSummary) -> bool {
    l.id.starts_with("native:user-") || !l.id.starts_with("native:") && l.id != "local:all"
}
/// The name of a list. What the user has called one is not translated.
pub(super) unsafe fn name(p: &mut kit::Pane, r: RECT, l: &lx_contract::PlaylistSummary) {
    use kit::*;
    let ink = &p.th.text_primary;
    if l.id == "native:favorites" {
        p.text(SMALL, r, "我喜欢的歌曲", ink, LEFT);
    } else if !named_by_user(l) {
        p.text(SMALL, r, &l.name, ink, LEFT);
    } else if own::drawn(&r, &l.name) {
        p.plain(SMALL, r, &l.name, ink, LEFT);
    }
}

/// The songs of a list, of a search in the platforms' lists or of a folder.
pub(super) unsafe fn render(mut p: kit::Pane, snap: &KernelSnapshot) {
    use kit::*;
    if snap.layout.list_header == "cover" {
        return with_cover(p, snap);
    }
    let back = back(p.st, snap);
    let head = p.header("", "");
    let th = p.th;
    let top = head.top + p.px(3);
    let more = rc(head.right - p.px(34), head.top, p.px(34), p.px(34));
    p.icon(more, AppleIcon::More, false, HitAction::Later(PostAction::LibraryMenu));
    let w = (p.width() / 4).clamp(p.px(112), p.px(200));
    let r = rc(more.left - p.px(8) - w, head.top, w, p.px(34));
    find::field(&mut p, r, find::Where::List, &snap.playlist_filter);
    let mut end = r.left;
    if local(snap) && tray::enabled(snap, LOCAL_PLUGIN) {
        let w = p.chip_width("添加…");
        end -= w + p.px(8);
        p.button(rc(end, top, w, p.px(28)), "添加…", Tone::Plain, Some(HitAction::Later(PostAction::PickLocalAudio)));
    }
    if picked::own_list(snap) && !snap.tracks.is_empty() {
        let w = p.chip_width("选择");
        end -= w + p.px(8);
        p.button(rc(end, top, w, p.px(28)), "选择", Tone::Plain, Some(HitAction::Later(PostAction::PickSongs(vec![]))));
    }
    if !snap.tracks.is_empty() {
        end = p.play_all(end - p.px(8), top, "") + p.px(8);
    }
    let mut left = head.left;
    if let Some((label, page)) = back {
        let w = p.chip_width(label);
        p.button(rc(left - p.px(8), top, w, p.px(28)), label, Tone::Quiet, Some(HitAction::SwitchPage(page.into())));
        left += w - p.px(4);
    }
    let (count, trouble) = about(snap, false);
    let note = language::width(p.dc, p.st.fonts[CAPTION], &count) + p.px(4);
    let room = end - p.px(16) - left;
    let title = (language::width(p.dc, p.st.fonts[TITLE], &snap.active_playlist_title) + p.px(4)).min((room - note - p.px(10)).max(p.px(60)));
    p.text(TITLE, rc(left, head.top, title, p.px(34)), &snap.active_playlist_title, &th.text_primary, LEFT);
    p.text(CAPTION, rc(left + title + p.px(10), head.top + p.px(5), note, p.px(26)), &count, &th.text_muted, LEFT);
    if !trouble.is_empty() {
        // A line of its own: the reason may be long.
        let line = rc(p.area.left, p.area.top - p.px(12), p.width(), p.px(20));
        p.text(CAPTION, line, &trouble, &th.text_secondary, LEFT);
        p.area.top += p.px(14);
    }
    tracks::render(p, snap);
}
pub(super) unsafe fn library_menu(h: HWND) {
    use Item::*;
    let Some(snap) = picked::state() else { return };
    let on = |id: &str| tray::enabled(&snap, id);
    let later = HitAction::Later;
    let library = on("library.native-sqlite");
    let mut items = Vec::new();
    if !snap.tracks.is_empty() {
        items.push(Do("选择歌曲".into(), later(PostAction::PickSongs(vec![]))));
        if on("integration.downloader") {
            items.push(Do("下载全部…".into(), later(PostAction::DownloadAs(vec![]))));
        }
        if library && !snap.active_playlist_id.starts_with("native:") {
            items.push(Do("收藏为歌单".into(), lists(ListsAction::Keep { name: String::new() })));
        }
        items.push(Line);
    }
    if let Some(list) = snap.playlists.iter().find(|l| l.id == snap.active_playlist_id) {
        items.extend(list_items(&snap, list));
        items.push(Line);
    }
    if library {
        items.push(Do("导入歌单文件…".into(), later(PostAction::ImportBackup)));
        if snap.playlists.iter().any(|l| !l.platform.is_empty()) {
            items.push(Do("更新全部平台歌单".into(), lists(ListsAction::Update { list_id: String::new() })));
        }
    }
    items.push(Do("导入本地音乐…".into(), later(PostAction::PickLocalAudio)));
    if on("library.webdav-remote") {
        items.push(Do("打开 WebDAV 曲库…".into(), later(PostAction::DavFolder)));
    }
    if let Some(now) = &snap.playback.current_track {
        items.push(Do("与正在播放的相似".into(), HitAction::RunOn(KernelCommand::LoadRelated { track_id: now.id.clone(), artist_only: false }, "library")));
    }
    tray::choose(h, items);
}
