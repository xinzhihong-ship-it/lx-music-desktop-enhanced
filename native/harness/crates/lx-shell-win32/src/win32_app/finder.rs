//! Other lyrics for the playing song, in the place of the lines on the lyrics page.
use super::*;
use kit::{Pane, BODY, CAPTION, CENTER, HEADING, LEFT, RIGHT};
use lx_contract::{LyricFinderAction as Action, LyricFinderDto, LyricFoundDto};

const ROW: i32 = 54;
const LINE: i32 = 26;
const SHOWN: usize = 6;

pub(super) fn command(action: Action) -> KernelCommand {
    KernelCommand::LyricFinder { action }
}
fn about(f: &LyricFoundDto) -> String {
    let gap = match f.gap {
        None | Some(0) => String::new(),
        Some(s) if s.abs() < 60 => format!("{s:+} 秒"),
        Some(s) => format!("{}{}:{:02}", if s > 0 { "+" } else { "-" }, s.abs() / 60, s.abs() % 60),
    };
    [f.platform.as_str(), f.length.as_str(), gap.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

unsafe fn pill(p: &mut Pane, x: i32, y: i32, label: &str, on: bool, shade: &dyn Fn(f32) -> String, action: HitAction) -> i32 {
    if own::hidden(label) {
        return x;
    }
    let w = language::width(p.dc, p.st.fonts[CAPTION], label) + p.px(24);
    let r = rc(x, y, w, p.px(26));
    let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
    p.fill(r, 13, Some(argb_rgb(255, 255, 255, if on { 230 } else if hover { 56 } else { 30 })), None);
    p.text(CAPTION, r, label, &if on { "#2B2226".to_string() } else { shade(0.95) }, CENTER);
    p.hit(r, action);
    r.right + p.px(8)
}

pub(super) unsafe fn render(p: &mut Pane, snap: &KernelSnapshot, view: RECT, shade: &dyn Fn(f32) -> String) {
    let d: &LyricFinderDto = &snap.lyric_finder;
    let (strong, soft, faint) = (shade(0.95), shade(0.62), shade(0.42));
    let outer = std::mem::replace(&mut p.area, view);
    let width = p.width();
    p.text(HEADING, rc(view.left, view.top, width, p.px(30)), "选择歌词", &strong, LEFT);
    let shut = rc(view.right - p.px(52), view.top, p.px(52), p.px(30));
    p.text(CAPTION, shut, "完成", &soft, RIGHT);
    p.hit(shut, HitAction::Run(command(Action::Close)));

    // The words, then the platforms.
    let mut y = view.top + p.px(42);
    let label = "导入本地歌词…";
    let own = rc(view.right - language::width(p.dc, p.st.fonts[CAPTION], label) - p.px(24), y + p.px(5), 0, 0);
    pill(p, own.left, own.top, label, false, shade, HitAction::Later(PostAction::LyricFile));
    let field = rc(view.left, y, own.left - p.px(10) - view.left, p.px(36));
    let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&field, x, y));
    p.fill(field, 10, Some(argb_rgb(255, 255, 255, if hover { 44 } else { 28 })), None);
    p.text(BODY, RECT { left: field.left + p.px(14), right: field.right - p.px(60), ..field }, &d.text, &strong, LEFT);
    p.text(CAPTION, RECT { right: field.right - p.px(14), ..field }, "修改", &soft, RIGHT);
    p.hit(field, HitAction::Later(PostAction::LyricWords));
    y = field.bottom + p.px(10);
    let mut x = view.left;
    for (id, name) in [("all", "全部"), ("kg", "酷狗"), ("tx", "QQ"), ("wy", "网易云"), ("kw", "酷我"), ("mg", "咪咕"), ("qs", "汽水")] {
        let action = HitAction::Run(command(Action::Search { text: String::new(), source: id.into() }));
        if x + p.px(70) > view.right {
            x = view.left;
            y += p.px(34);
        }
        x = pill(p, x, y, name, d.source == id, shade, action);
    }
    y += p.px(38);
    if !d.chosen.is_empty() {
        p.text(CAPTION, rc(view.left, y, width - p.px(110), p.px(24)), &format!("现在使用：{}", d.chosen), &soft, LEFT);
        let back = rc(view.right - p.px(100), y, p.px(100), p.px(24));
        p.text(CAPTION, back, "恢复自动歌词", &strong, RIGHT);
        p.hit(back, HitAction::Run(command(Action::Restore)));
        y += p.px(30);
    }

    p.area.top = y;
    let middle = rc(view.left, (y + view.bottom) / 2 - p.px(40), width, p.px(40));
    if d.found.is_empty() {
        let text = if d.loading {
            "正在搜索…"
        } else if d.failed.is_empty() {
            "没有找到歌词，换个关键词试试"
        } else {
            "没有连上平台，点这里重试"
        };
        p.text(HEADING, middle, text, &soft, LEFT);
        if !d.failed.is_empty() && !d.loading {
            p.hit(middle, HitAction::Run(command(Action::Search { text: String::new(), source: String::new() })));
        }
    }
    let shown = Some(&d.preview).filter(|v| !v.id.is_empty());
    // The lines that are sung now, to compare by ear.
    let play = &snap.playback;
    let part = shown.map(|v| {
        let now = v.lines.partition_point(|l| l.time_ms <= play.position_ms).saturating_sub(1);
        let from = now.saturating_sub(1).min(v.lines.len().saturating_sub(SHOWN));
        (from, (from + SHOWN).min(v.lines.len()), now)
    });
    let ready = !d.preview.loading && d.preview.error.is_empty();
    let open = p.px(if ready { 48 } else { 10 }) + part.map_or(0, |(from, to, _)| (to - from).max(1) as i32) * p.px(LINE);
    let count = d.found.len() as i32;
    let content = count * p.px(ROW) + if shown.is_some() { open } else { 0 } + p.px(56);
    let mut y = p.scroll(content);
    for f in d.found.iter() {
        let on = shown.is_some_and(|v| v.id == f.id);
        let height = p.px(ROW) + if on { open } else { 0 };
        let all = rc(view.left, y, width - p.px(8), height - p.px(4));
        y += height;
        if !p.visible(&all) {
            continue;
        }
        let row = RECT { bottom: all.top + p.px(ROW - 4), ..all };
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&row, x, y));
        if on || hover {
            p.fill(all, 10, Some(argb_rgb(255, 255, 255, if on { 30 } else { 16 })), None);
        }
        let (name, note) = if f.doubtful { (&soft, &faint) } else { (&strong, &soft) };
        let left = row.left + p.px(12);
        let right = row.right - p.px(12);
        let side = p.px(150);
        p.plain(BODY, RECT { left, top: row.top + p.px(5), right: right - side, bottom: row.top + p.px(27) }, &f.title, name, LEFT);
        p.plain(CAPTION, RECT { left, top: row.top + p.px(26), right: right - side, bottom: row.bottom - p.px(3) }, &f.artist, note, LEFT);
        p.text(CAPTION, RECT { left: right - side, right, ..row }, &about(f), note, RIGHT);
        if !on {
            p.hit(row, HitAction::Run(command(Action::Preview { id: f.id.clone() })));
            continue;
        }
        let v = shown.unwrap();
        let mut top = row.bottom + p.px(2);
        if v.loading || !v.error.is_empty() {
            p.text(CAPTION, rc(left, top, right - left, p.px(LINE)), if v.loading { "正在读取歌词…" } else { &v.error }, &soft, LEFT);
            top += p.px(LINE);
        } else if let Some((from, to, now)) = part {
            for (i, line) in v.lines[from..to].iter().enumerate() {
                let r = rc(left, top, right - left, p.px(LINE));
                p.plain(CAPTION, r, &line.text, if from + i == now { &strong } else { &faint }, LEFT);
                top += p.px(LINE);
            }
        }
        if v.loading || !v.error.is_empty() {
            continue;
        }
        let x = pill(p, left, top + p.px(6), "使用这份歌词", true, shade, HitAction::Run(command(Action::Use { id: f.id.clone() })));
        let kinds = [(v.words, "逐字"), (v.translation, "翻译"), (v.roman, "罗马音")];
        let kinds = kinds.iter().filter(|k| k.0).map(|k| k.1).collect::<Vec<_>>().join(" · ");
        p.text(CAPTION, rc(x + p.px(4), top + p.px(6), p.px(180), p.px(26)), &kinds, &soft, LEFT);
    }
    let end = rc(view.left, y + p.px(8), width - p.px(8), p.px(30));
    if p.visible(&end) {
        let note = if d.failed.is_empty() { "也可以把歌词文件拖到窗口里".to_string() } else { format!("{}没有回应", d.failed.join("、")) };
        p.text(CAPTION, end, &note, &soft, LEFT);
    }
    p.end_scroll();
    p.area = outer;
}

pub(super) unsafe fn words(h: HWND) {
    let Some(snap) = picked::state() else { return };
    if let Some(text) = form::ask(h, "搜索歌词", &snap.lyric_finder.text) {
        tray::run(h, command(Action::Search { text, source: String::new() }));
    }
}
pub(super) unsafe fn import(h: HWND) {
    if let Some(path) = pick_single_file(h, "导入歌词文件", "歌词文件\0*.lrc;*.txt\0所有文件\0*.*\0\0", false, "lrc") {
        tray::run(h, command(Action::Import { path }));
    }
}
