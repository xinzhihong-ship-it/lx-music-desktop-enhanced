//! Downloads and conversions.
use super::kit::*;
use super::*;
use lx_contract::{ConversionDto, DownloadAction, DownloadTaskDto};

const ROW: i32 = 58;
const TABS: [(&str, &str); 5] = [("all", "全部"), ("busy", "进行中"), ("done", "已完成"), ("failed", "出错"), ("convert", "格式转换")];
const LEVELS: [&str; 7] = ["128k", "320k", "flac", "hires", "atmos", "atmos_plus", "master"];

pub(super) fn act(action: DownloadAction) -> KernelCommand {
    KernelCommand::Download { action }
}
fn run(action: DownloadAction) -> HitAction {
    HitAction::Run(act(action))
}
pub(super) fn set(changes: serde_json::Value) -> KernelCommand {
    act(DownloadAction::Set { settings: changes })
}

fn belongs(tab: &str, state: &str) -> bool {
    match tab {
        "busy" => matches!(state, "queued" | "running" | "paused"),
        "done" | "failed" => state == tab,
        _ => true,
    }
}
fn size(bytes: u64) -> String {
    let (mb, kb) = (bytes as f64 / 1048576., bytes as f64 / 1024.);
    if mb >= 1. { format!("{mb:.1} MB/s") } else { format!("{kb:.0} KB/s") }
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let (loads, turns) = (tray::enabled(snap, "integration.downloader"), tray::enabled(snap, "dsp.wav-converter"));
    let head = p.header("下载", "");
    let tab = p.st.download_tab;
    let tabs: Vec<_> = TABS
        .iter()
        .map(|(id, name)| {
            let count = if *id == "convert" { snap.transfers.conversions.len() } else { snap.downloads.iter().filter(|t| belongs(id, &t.state)).count() };
            (if count > 0 { format!("{name} {count}") } else { name.to_string() }, tab == *id, HitAction::DownloadTab(id))
        })
        .collect();
    let x = p.after(&head, "下载");
    p.segments(x, head.top + p.px(2), &tabs);
    let more = rc(head.right - p.px(32), head.top + p.px(2), p.px(32), p.px(30));
    p.icon(more, AppleIcon::More, false, HitAction::Later(PostAction::DownloadMenu));
    let mut edge = more.left - p.px(8);
    let mut button = |p: &mut Pane, label: &str, action: HitAction| {
        let w = p.chip_width(label);
        edge -= w;
        p.button(rc(edge, head.top + p.px(3), w, p.px(28)), label, Tone::Plain, Some(action));
        edge -= p.px(8);
    };
    if tab == "convert" {
        if !turns {
            return p.disabled("格式转换插件已停用", "dsp.wav-converter");
        }
        button(&mut p, "添加文件…", HitAction::Later(PostAction::ConvertFiles));
        return conversions(p, snap);
    }
    if !loads {
        return p.disabled("下载中心插件已停用", "integration.downloader");
    }
    if snap.downloads.iter().any(|t| matches!(t.state.as_str(), "queued" | "running")) {
        button(&mut p, "全部暂停", run(DownloadAction::Pause { ids: vec![] }));
    } else if snap.downloads.iter().any(|t| matches!(t.state.as_str(), "paused" | "failed")) {
        button(&mut p, "全部开始", run(DownloadAction::Start { ids: vec![] }));
    }
    let list: Vec<_> = snap.downloads.iter().filter(|t| belongs(tab, &t.state)).collect();
    if list.is_empty() {
        return nothing(&mut p, "这里还没有歌曲", "在歌曲的「更多」菜单里点「下载」，歌曲会出现在这里");
    }
    let top = p.scroll(p.px(ROW * list.len() as i32 + 16));
    for (i, t) in list.into_iter().enumerate() {
        let r = rc(p.area.left, top + p.px(ROW * i as i32), p.width(), p.px(ROW));
        if p.visible(&r) {
            row(&mut p, r, t);
        }
    }
    p.end_scroll();
}
unsafe fn nothing(p: &mut Pane, text: &str, hint: &str) {
    let th = p.th;
    let mid = (p.area.top + p.area.bottom) / 2 - p.px(40);
    let r = rc(p.area.left, mid, p.width(), p.px(28));
    p.text(HEADING, r, text, &th.text_secondary, CENTER);
    p.text(CAPTION, rc(r.left, r.bottom + p.px(4), p.width(), p.px(20)), hint, &th.text_muted, CENTER);
}

/// Shading, the round mark on the left, name, note and progress. Returns where the buttons begin.
unsafe fn frame(p: &mut Pane, r: RECT, name: &str, note: &str, state: &str, percent: u8) -> i32 {
    let th = p.th;
    if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
        let shade = if th.dark { 255 } else { 0 };
        p.fill(rc(r.left, r.top + 1, p.width(), r.bottom - r.top - 2), 12, Some(argb_rgb(shade, shade, shade, 10)), None);
    }
    let side = p.px(38);
    let mark = rc(r.left + p.px(8), (r.top + r.bottom - side) / 2, side, side);
    let failed = state == "failed";
    p.fill(mark, 12, Some(argb(if failed { &th.bg_surface_hover } else { &th.accent_soft }, 255)), None);
    let color = if failed { &th.text_muted } else { &th.accent };
    if state == "running" {
        p.text(CAPTION, mark, &format!("{percent}%"), color, CENTER);
    } else if !p.g.is_null() {
        let kind = if state == "done" { AppleIcon::Songs } else { AppleIcon::Downloads };
        draw_apple_icon(p.g, (mark.left + mark.right) as f32 / 2., (mark.top + mark.bottom) as f32 / 2., p.px(15) as f32, kind, argb(color, 255));
    }
    let left = mark.right + p.px(12);
    let edge = r.right - p.px(8);
    let width = edge - p.px(150) - left;
    p.plain(BODY, rc(left, r.top + p.px(8), width, p.px(22)), name, &th.text_primary, LEFT);
    p.text(CAPTION, rc(left, r.top + p.px(30), width, p.px(18)), note, &th.text_muted, LEFT);
    if matches!(state, "running" | "paused") && percent < 100 {
        let bar = rc(left, r.bottom - p.px(5), width, p.px(3));
        let track = p.hairline();
        p.fill(bar, 2, Some(track), None);
        p.fill(RECT { right: bar.left + width * percent as i32 / 100, ..bar }, 2, Some(argb(&th.accent, if state == "running" { 255 } else { 110 })), None);
    }
    edge
}
unsafe fn tools(p: &mut Pane, r: RECT, edge: i32, items: Vec<(AppleIcon, HitAction)>) {
    let mut x = edge;
    for (kind, action) in items.into_iter().rev() {
        x -= p.px(34);
        p.icon(rc(x, (r.top + r.bottom) / 2 - p.px(15), p.px(32), p.px(30)), kind, false, action);
    }
}

unsafe fn row(p: &mut Pane, r: RECT, t: &DownloadTaskDto) {
    let ids = vec![t.id];
    let status = match t.state.as_str() {
        "queued" => "等待下载".into(),
        "running" if !t.note.is_empty() => t.note.clone(),
        "running" if t.speed > 0 => size(t.speed),
        "running" => "正在下载".into(),
        "paused" => format!("已暂停 · {}%", t.progress_pct),
        "failed" => t.note.clone(),
        _ => String::new(),
    };
    let note = [t.artist.as_str(), &t.quality, &status].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let edge = frame(p, r, &t.title, &note, &t.state, t.progress_pct);
    let remove = (AppleIcon::Remove, run(DownloadAction::Remove { ids: ids.clone() }));
    let items = match t.state.as_str() {
        "done" => {
            p.hit(r, run(DownloadAction::Play { id: t.id }));
            vec![(AppleIcon::Folder, HitAction::Later(PostAction::Reveal(t.path.clone()))), remove]
        }
        "queued" | "running" => vec![(AppleIcon::Pause, run(DownloadAction::Pause { ids })), remove],
        _ => vec![(AppleIcon::Start, run(DownloadAction::Start { ids })), remove],
    };
    tools(p, r, edge, items);
}

unsafe fn conversions(mut p: Pane, snap: &KernelSnapshot) {
    let list = &snap.transfers.conversions;
    if list.is_empty() {
        return nothing(&mut p, "没有转换任务", "可以把文件转换为 FLAC、ALAC、WAV、MP3 或 AAC，标签与封面会保留");
    }
    let top = p.scroll(p.px(ROW * list.len() as i32 + 16));
    for (i, t) in list.iter().enumerate() {
        let r = rc(p.area.left, top + p.px(ROW * i as i32), p.width(), p.px(ROW));
        if p.visible(&r) {
            conversion(&mut p, r, t);
        }
    }
    p.end_scroll();
}
unsafe fn conversion(p: &mut Pane, r: RECT, t: &ConversionDto) {
    let status = match t.state.as_str() {
        "queued" => "等待转换",
        "running" => "正在转换",
        "done" if t.note.is_empty() => "已完成",
        _ => &t.note,
    };
    let edge = frame(p, r, &t.name, &format!("{} · {status}", t.format), &t.state, t.percent);
    let remove = (AppleIcon::Remove, run(DownloadAction::RemoveConversions { ids: vec![t.id] }));
    let items = match t.state.as_str() {
        "done" => vec![(AppleIcon::Folder, HitAction::Later(PostAction::Reveal(t.path.clone()))), remove],
        "failed" => vec![(AppleIcon::Sync, run(DownloadAction::RetryConversion { id: t.id })), remove],
        "running" => vec![(AppleIcon::Pause, run(DownloadAction::StopConversion { id: t.id }))],
        _ => vec![remove],
    };
    tools(p, r, edge, items);
}

pub(super) fn snapshot() -> Option<KernelSnapshot> {
    Some(tray::kernel()?.lock().unwrap().snapshot("Win32"))
}
pub(super) unsafe fn page_menu(h: HWND) {
    let Some(snap) = snapshot() else { return };
    let convert = STATE.with(|c| c.borrow().as_ref().is_some_and(|st| st.download_tab == "convert"));
    match tray::menu(h, &["打开下载目录".into(), "清除已完成的记录".into(), String::new(), "下载设置…".into()]) {
        1 => {
            let _ = std::fs::create_dir_all(&snap.downloads_dir);
            run_post_action(h, PostAction::OpenFolder(snap.downloads_dir.into()));
        }
        2 => tray::run(h, act(if convert { DownloadAction::RemoveConversions { ids: vec![] } } else { DownloadAction::Clear })),
        4 => settings::open(h, "download"),
        _ => {}
    }
}
/// Which quality one song, or the whole list on screen, is wanted in.
pub(super) unsafe fn pick_quality(h: HWND, track_ids: Vec<String>) {
    let mut labels: Vec<String> = LEVELS.iter().map(|q| quality_full_label(q).into()).collect();
    labels.extend([String::new(), "没有所选音质时自动降低一级".into()]);
    if let Some(quality) = tray::menu(h, &labels).checked_sub(1).and_then(|i| LEVELS.get(i)) {
        tray::run(h, act(DownloadAction::Add { track_ids, quality: quality.to_string() }));
    }
}
unsafe fn format(h: HWND, snap: &KernelSnapshot) -> Option<String> {
    let usable: Vec<_> = snap.transfers.formats.iter().filter(|f| f.usable).collect();
    let i = tray::menu(h, &usable.iter().map(|f| f.name.clone()).collect::<Vec<_>>());
    Some(usable.get(i.checked_sub(1)?)?.id.clone())
}
pub(super) unsafe fn pick_format(h: HWND) {
    let Some(snap) = snapshot() else { return };
    if let Some(format) = format(h, &snap) {
        tray::run(h, set(serde_json::json!({ "format": format })));
    }
}
pub(super) unsafe fn pick_record_format(h: HWND) {
    let Some(snap) = snapshot() else { return };
    if let Some(format) = format(h, &snap) {
        tray::run(h, settings::record_set(serde_json::json!({ "format": format })));
    }
}
pub(super) unsafe fn convert_track(h: HWND, id: String) {
    let Some(snap) = snapshot() else { return };
    if let Some(format) = format(h, &snap) {
        tray::run(h, act(DownloadAction::Convert { track_ids: vec![id], files: vec![], folder: String::new(), format, delete_source: false }));
    }
}
pub(super) unsafe fn convert_files(h: HWND) {
    let Some(snap) = snapshot() else { return };
    let files = lists::files(h, "选择要转换的音频，可多选");
    if files.is_empty() {
        return;
    }
    let Some(format) = format(h, &snap) else { return };
    let Some(folder) = pick_folder(h, "保存到哪个文件夹") else { return };
    tray::run(h, act(DownloadAction::Convert { track_ids: vec![], files, folder, format, delete_source: false }));
}
pub(super) unsafe fn pick_place(h: HWND) {
    if let Some(folder) = pick_folder(h, "选择下载目录") {
        tray::run(h, set(serde_json::json!({ "folder": folder })));
    }
}
pub(super) unsafe fn pick_name(h: HWND) {
    let Some(snap) = snapshot() else { return };
    let note = "「歌名」「歌手」「专辑」「平台」「音质」会换成每首歌自己的内容，其他文字和符号照样保留。例如「歌手 - 专辑 - 歌名 [音质]」得到「周杰伦 - 叶惠美 - 晴天 [无损].flac」。没有专辑等信息时自动省略。";
    let check = |all: &[String]| if all[0].contains("歌名") { Result::Ok(()) } else { Err("必须有「歌名」".to_string()) };
    let fields = vec![form::Field::new("", &snap.transfers.settings.name, form::Kind::Text)];
    if let Some(name) = form::show(h, "文件命名", note, "确定", fields, &check).and_then(|mut all| all.pop()) {
        tray::run(h, set(serde_json::json!({ "name": name })));
    }
}
pub(super) fn reveal(path: &str) {
    use std::os::windows::process::CommandExt;
    if !path.contains('"') {
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
    }
}
