//! Custom sources: their order, what they can do, and the quality test.
use super::form::{self, Field, Kind};
use super::kit::*;
use super::*;
use lx_contract::{SourceAction, SourceScriptDto, SourceTestBlockDto};

const PLUGIN: &str = "source.lx-sandbox";
const PLATFORMS: [(&str, &str); 5] = [("wy", "网易云音乐"), ("tx", "QQ 音乐"), ("kg", "酷狗音乐"), ("kw", "酷我音乐"), ("mg", "咪咕音乐")];

fn command(action: SourceAction) -> KernelCommand {
    KernelCommand::Sources { action }
}
fn act(action: SourceAction) -> HitAction {
    HitAction::Run(command(action))
}
/// Rough width of a caption in DIPs.
fn units(text: &str) -> i32 {
    text.chars().map(|c| if c.is_ascii() { 7 } else { 13 }).sum()
}

const ROW: i32 = 98;
const NOTICE: i32 = 34;
fn height(p: &Pane, s: &SourceScriptDto) -> i32 {
    p.px(ROW + if !s.note.is_empty() { NOTICE } else { 0 })
}

unsafe fn script(p: &mut Pane, r: RECT, i: usize, count: usize, s: &SourceScriptDto, first: bool) {
    let th = p.th;
    p.card(r);
    let left = r.left + p.px(16);
    p.text(HEADING, rc(left, r.top + p.px(12), p.px(26), p.px(24)), &(i + 1).to_string(), &th.text_muted, LEFT);
    let x = left + p.px(30);
    let actions = p.px(38 + 14 + 30 * 2 + 6 + 52 + 14 + 16);
    let w = (r.right - x - actions).max(p.px(120));

    // Name, version and state on one line.
    let color = if s.enabled { &th.text_primary } else { &th.text_muted };
    let name = if first { format!("{}（优先）", s.name) } else { s.name.clone() };
    p.text(HEADING, rc(x, r.top + p.px(11), w, p.px(24)), &name, color, LEFT);
    let (state, tone) = match s.phase.as_str() {
        "off" => ("已停用".to_string(), &th.text_muted),
        "unknown" => ("使用时自动启动".into(), &th.text_muted),
        "starting" => ("正在启动…".into(), &th.text_secondary),
        "ready" if s.running => (format!("运行中 · {:.1} MB", s.memory_kb as f32 / 1024.), &th.text_secondary),
        "ready" => ("就绪，闲置时已释放内存".into(), &th.text_muted),
        _ => (format!("启动失败：{}", s.error), &th.accent),
    };
    let about = [
        if s.version.is_empty() { String::new() } else { format!("v{}", s.version.trim_start_matches(['v', 'V'])) },
        s.author.clone(),
        state,
    ];
    let about = about.iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
    p.text(CAPTION, rc(x, r.top + p.px(36), w, p.px(18)), &about, tone, LEFT);

    // What it offers.
    let y = r.top + p.px(62);
    if s.platforms.is_empty() && !s.local {
        p.text(CAPTION, rc(x, y, r.right - x - p.px(16), p.px(22)), &s.description, &th.text_muted, LEFT);
    }
    let mut cx = x;
    let mut chips = s.platforms.iter().map(|a| (a.label.clone(), a.qualities.first().cloned().unwrap_or_default())).collect::<Vec<_>>();
    if s.local {
        chips.push(("本地歌曲".into(), "歌词封面".into()));
    }
    for (label, best) in chips {
        let (a, b) = (p.px(units(&label) + 8), p.px(units(&best) + 6));
        let chip = rc(cx, y, a + b + p.px(10), p.px(22));
        if chip.right > r.right - p.px(16) {
            break;
        }
        let fill = p.tint(false);
        p.fill(chip, 12, Some(fill), None);
        p.text(CAPTION, rc(chip.left + p.px(10), y, a, p.px(22)), &label, &th.text_secondary, LEFT);
        p.text(CAPTION, rc(chip.left + p.px(6) + a, y, b, p.px(22)), &best, if s.enabled { &th.accent } else { &th.text_muted }, LEFT);
        cx = chip.right + p.px(6);
    }

    let mut bx = r.right - p.px(16 + 38);
    let by = r.top + p.px(17);
    p.switch(bx, by, s.enabled, HitAction::TogglePlugin(s.id.clone()));
    let step = |delta: i32| act(SourceAction::Move { id: s.id.clone(), delta });
    bx -= p.px(14 + 52);
    p.button(rc(bx, by - p.px(3), p.px(52), p.px(28)), "更多", Tone::Plain, Some(HitAction::Later(PostAction::SourceMenu(s.id.clone()))));
    bx -= p.px(6 + 30);
    p.button(rc(bx, by - p.px(3), p.px(30), p.px(28)), "↓", Tone::Plain, (i + 1 < count).then(|| step(1)));
    bx -= p.px(4 + 30);
    p.button(rc(bx, by - p.px(3), p.px(30), p.px(28)), "↑", Tone::Plain, (i > 0).then(|| step(-1)));

    if !s.note.is_empty() {
        let y = r.top + p.px(ROW - 6);
        p.text(CAPTION, rc(x, y, r.right - x - p.px(128), p.px(26)), &s.note, &th.accent, LEFT);
        let id = || s.id.clone();
        let help = match s.remedy.as_str() {
            "update" => Some(("更新", Tone::Primary, act(SourceAction::Update { id: id() }))),
            "check" => Some(("检查更新", Tone::Soft, act(SourceAction::Check { id: id() }))),
            "address" => Some(("更新网址…", Tone::Soft, HitAction::Later(PostAction::SourceAddress(id())))),
            "open" => Some(("打开链接", Tone::Soft, HitAction::Later(PostAction::OpenUrl(s.update_url.clone())))),
            _ => None,
        };
        if let Some((label, tone, action)) = help {
            p.button(rc(r.right - p.px(16 + 96), y, p.px(96), p.px(26)), label, tone, Some(action));
        }
    }
}

fn block_height(p: &Pane, b: &SourceTestBlockDto) -> i32 {
    p.px(58 + 24 * b.rows.len() as i32 + 8)
}
unsafe fn block(p: &mut Pane, r: RECT, b: &SourceTestBlockDto) {
    let th = p.th;
    if !p.visible(&r) {
        return;
    }
    p.card(r);
    let (x, w) = (r.left + p.px(16), r.right - r.left - p.px(32));
    let title = if b.label.is_empty() { b.script.clone() } else { format!("{} · {}", b.script, b.label) };
    p.text(HEADING, rc(x, r.top + p.px(10), w - p.px(220), p.px(22)), &title, &th.text_primary, LEFT);
    let note = [b.song.as_str(), b.summary.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("　");
    p.text(CAPTION, rc(x, r.top + p.px(32), w, p.px(18)), &note, &th.text_muted, LEFT);
    let color = if b.state == "ok" { &th.accent } else { &th.text_secondary };
    let best = if b.best.is_empty() { String::new() } else { format!("实际最高 {}", b.best) };
    p.text(SMALL, rc(r.right - p.px(216), r.top + p.px(10), p.px(200), p.px(22)), &best, color, RIGHT);
    let mut y = r.top + p.px(56);
    for row in &b.rows {
        let h = p.px(24);
        let (word, color) = match row.kind.as_str() {
            "pass" => (row.got.clone(), &th.text_primary),
            "less" => (format!("降级为 {}", if row.got.is_empty() { "较低音质" } else { &row.got }), &th.accent),
            "unknown" => ("无法确认".into(), &th.text_secondary),
            "unsupported" => ("—".into(), &th.text_muted),
            _ => ("获取失败".into(), &th.accent),
        };
        let quiet = if row.kind == "unsupported" { &th.text_muted } else { &th.text_secondary };
        p.text(CAPTION, rc(x, y, p.px(112), h), &row.level, quiet, LEFT);
        p.text(CAPTION, rc(x + p.px(116), y, p.px(150), h), &word, color, LEFT);
        p.text(CAPTION, rc(x + p.px(272), y, w - p.px(272), h), &row.detail, &th.text_muted, LEFT);
        y += h;
    }
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let data = &snap.sources;
    let th = p.th;
    let head = p.header("音源", "从上往下依次询问，用第一个给出地址的");
    if !data.enabled {
        p.disabled("自定义音源插件已停用", PLUGIN);
        return;
    }
    let (left, w) = (p.area.left, p.width());
    let row = |p: &Pane, right: i32, width: i32| rc(right - p.px(width), head.top + p.px(3), p.px(width), p.px(28));
    let import = row(&p, head.right, 64);
    p.button(import, "导入…", Tone::Primary, Some(HitAction::Later(PostAction::SourceImport)));
    let test = row(&p, import.left - p.px(8), 78);
    let running = data.test.running;
    if running {
        p.button(test, "停止测试", Tone::Plain, Some(act(SourceAction::StopTest)));
    } else {
        p.button(test, "测试音质", Tone::Soft, data.scripts.iter().any(|s| s.enabled).then(|| HitAction::Later(PostAction::SourceTest(None))));
    }

    if data.scripts.is_empty() {
        if own::hidden("还没有自定义音源") {
            return;
        }
        let r = rc(left, p.area.top, w, p.px(168));
        p.card(r);
        p.text(HEADING, rc(left, r.top + p.px(36), w, p.px(26)), "还没有自定义音源", &th.text_primary, CENTER);
        let note = "导入落雪音源脚本（.js）后，可以播放各平台的完整歌曲。没有音源时只能播放免费歌曲和本地音乐。";
        p.text(CAPTION, rc(left, r.top + p.px(66), w, p.px(20)), note, &th.text_muted, CENTER);
        let b = rc(left + w / 2 - p.px(60), r.top + p.px(104), p.px(120), p.px(32));
        p.button(b, "导入音源", Tone::Primary, Some(HitAction::Later(PostAction::SourceImport)));
        return;
    }
    let test = &data.test;
    let shown = test.running || !test.blocks.is_empty();
    let gap = p.px(10);
    let mut content: i32 = data.scripts.iter().map(|s| height(&p, s) + gap).sum();
    if shown {
        content += p.px(64) + test.blocks.iter().map(|b| block_height(&p, b) + gap).sum::<i32>();
    }
    let mut y = p.scroll(content + p.px(10));
    let preferred = snap.playback.active_lx_source.as_str();
    for (i, s) in data.scripts.iter().enumerate() {
        let r = rc(left, y, w, height(&p, s));
        if p.visible(&r) {
            script(&mut p, r, i, data.scripts.len(), s, s.id == preferred);
        }
        y = r.bottom + gap;
    }
    if shown {
        y += p.px(14);
        p.text(HEADING, rc(left, y, p.px(160), p.px(24)), "音质测试", &th.text_primary, LEFT);
        let status = if test.running {
            format!("{}（{} / {}）", test.now, test.done, test.total)
        } else if test.stopped {
            "已停止，下面是停止前的结果".into()
        } else {
            "结果只代表这几首歌和这一次请求".into()
        };
        p.text(CAPTION, rc(left + p.px(90), y + p.px(1), w - p.px(180), p.px(24)), &status, &th.text_muted, LEFT);
        if !test.running {
            let b = rc(left + w - p.px(80), y - p.px(2), p.px(80), p.px(28));
            p.button(b, "复制结果", Tone::Quiet, Some(HitAction::Later(PostAction::SourceReport)));
        }
        y += p.px(24);
        let bar = rc(left, y + p.px(6), w, p.px(3));
        if test.running {
            let line = p.hairline();
            p.fill(bar, 2, Some(line), None);
            let part = w * test.done as i32 / test.total.max(1) as i32;
            p.fill(rc(left, bar.top, part.max(p.px(3)), p.px(3)), 2, Some(argb(&th.accent, 255)), None);
        }
        y += p.px(26);
        for b in &test.blocks {
            let r = rc(left, y, w, block_height(&p, b));
            block(&mut p, r, b);
            y = r.bottom + gap;
        }
    }
    p.end_scroll();
}

unsafe fn data() -> Option<KernelSnapshot> {
    Some(tray::kernel()?.lock().unwrap_or_else(|e| e.into_inner()).snapshot("Windows"))
}

pub(super) unsafe fn import(h: HWND) {
    match tray::menu(h, &["选择本地文件（.js）…".into(), "输入在线链接…".into()]) {
        1 => {
            let filter = "落雪音源脚本 (*.js)\0*.js\0所有文件 (*.*)\0*.*\0\0";
            if let Some(path) = pick_single_file(h, "选择音源脚本", filter, false, "js") {
                tray::run(h, KernelCommand::ImportLxSourceScript { path });
            }
        }
        2 => {
            let check = |v: &[String]| {
                let v = v[0].trim();
                if v.starts_with("https://") || v.starts_with("http://") { Result::Ok(()) } else { Err("请输入以 https:// 开头的脚本地址".into()) }
            };
            let note = "请只导入来源可信的脚本。脚本接触不到文件和系统，但会知道你播放了哪些歌。";
            let fields = vec![Field::new("脚本地址", "", Kind::Text)];
            if let Some(mut v) = form::show(h, "在线导入音源", note, "导入", fields, &check) {
                tray::run(h, KernelCommand::ImportLxSourceOnline { url: v.remove(0) });
            }
        }
        _ => {}
    }
}

/// Where new versions of a source come from.
pub(super) unsafe fn address(h: HWND, id: &str) {
    let Some(now) = data().and_then(|snap| Some(snap.sources.scripts.iter().find(|s| s.id == id)?.url.clone())) else { return };
    let check = |v: &[String]| {
        let v = v[0].trim();
        if v.is_empty() || v.starts_with("https://") || v.starts_with("http://") { Result::Ok(()) } else { Err("请输入以 https:// 开头的脚本地址".into()) }
    };
    let fields = vec![Field::new("脚本地址", now.clone(), Kind::Text)];
    if let Some(mut v) = form::show(h, "更新网址", "从这个网址检查和下载新版本", "保存", fields, &check) {
        let url = v.remove(0).trim().to_owned();
        if url != now {
            tray::run(h, command(SourceAction::Address { id: id.into(), url }));
        }
    }
}

pub(super) unsafe fn menu(h: HWND, id: &str) {
    let Some(snap) = data() else { return };
    let Some(s) = snap.sources.scripts.iter().find(|s| s.id == id) else { return };
    let preferred = snap.playback.active_lx_source == id;
    let mut items: Vec<(String, Option<HitAction>)> = Vec::new();
    let mut add = |label: &str, action: HitAction| items.push((label.into(), Some(action)));
    if s.enabled {
        let to = if preferred { "auto" } else { id };
        let set = KernelCommand::SetActiveLxSource { source_id: to.into() };
        add(if preferred { "不再优先使用" } else { "优先使用" }, HitAction::Run(set));
        add("立即启动，查看支持的平台", act(SourceAction::Start { id: id.into() }));
        if !snap.sources.test.running {
            add("测试音质…", HitAction::Later(PostAction::SourceTest(Some(id.into()))));
        }
    }
    let alerts = SourceAction::Alerts { id: id.into(), enabled: !s.alerts };
    add(if s.alerts { "不再提醒新版本" } else { "有新版本时提醒" }, act(alerts));
    if !s.url.is_empty() {
        add("检查更新", act(SourceAction::Check { id: id.into() }));
        add("复制链接", HitAction::Later(PostAction::CopyText(s.url.clone())));
    }
    add("更新网址…", HitAction::Later(PostAction::SourceAddress(id.into())));
    add("打开所在位置", HitAction::Run(KernelCommand::RevealPlugin { plugin_id: id.into() }));
    add("导出脚本…", HitAction::Later(PostAction::SourceExport(s.id.clone())));
    add("打包成文件…", market::later(market::Do::Pack(s.id.clone())));
    add("提交到插件市场…", market::later(market::Do::HandIn(s.id.clone())));
    let question = Confirm {
        title: "删除音源",
        text: format!("删除音源「{}」？脚本会移到插件目录的 .removed 文件夹。", s.name),
        button: "删除",
        command: KernelCommand::RemoveUserPlugin { plugin_id: id.into() },
    };
    items.push((String::new(), None));
    items.push(("删除…".into(), Some(HitAction::Later(PostAction::Confirm(question.into())))));
    let labels: Vec<_> = items.iter().map(|i| i.0.clone()).collect();
    let n = tray::menu(h, &labels);
    match n.checked_sub(1).and_then(|n| items.swap_remove(n).1) {
        Some(HitAction::Run(cmd)) => tray::run(h, cmd),
        Some(HitAction::Later(post)) => run_post_action(h, post),
        _ => {}
    }
}

pub(super) unsafe fn test(h: HWND, id: Option<String>) {
    let Some(snap) = data() else { return };
    let words = &snap.sources.test.words;
    let fields = PLATFORMS.iter().map(|(p, name)| Field::new(name, words.get(*p).cloned().unwrap_or_default(), Kind::Text)).collect();
    let check = |v: &[String]| {
        if v.iter().any(|w| !w.trim().is_empty()) { Result::Ok(()) } else { Err("请至少为一个平台填写歌名".into()) }
    };
    let name = id.as_ref().and_then(|id| snap.sources.scripts.iter().find(|s| s.id == *id)).map(|s| format!("「{}」", s.name));
    let title = format!("测试{}音质", name.unwrap_or_else(|| "全部已启用音源的".into()));
    let note = "填歌名，或「歌名 歌手」。没填的平台会跳过。每个平台取第一条搜索结果，逐档请求地址并读取文件开头，核对真实音质。";
    let Some(v) = form::show(h, &title, note, "开始测试", fields, &check) else { return };
    let words = PLATFORMS.iter().zip(v).map(|((p, _), w)| (p.to_string(), w)).collect();
    tray::run(h, command(SourceAction::Test { scripts: id.into_iter().collect(), words }));
}

pub(super) unsafe fn export(h: HWND, id: String) {
    if let Some(target_path) = pick_single_file(h, "导出音源脚本", "JavaScript (*.js)\0*.js\0\0", true, "js") {
        tray::run(h, KernelCommand::ExportSource { plugin_id: id, target_path });
    }
}

/// The result as text for a bug report.
pub(super) unsafe fn report(h: HWND) {
    let Some(snap) = data() else { return };
    let mut out = String::new();
    for b in &snap.sources.test.blocks {
        for r in &b.rows {
            let got = if r.got.is_empty() { r.kind.as_str() } else { r.got.as_str() };
            out += &format!("{} | {} | {} -> {} | {} | {}\r\n", b.script, b.label, r.level, got, r.detail, b.song);
        }
    }
    if tray::copy(h, &out) {
        if let Some(k) = tray::kernel() {
            k.lock().unwrap_or_else(|e| e.into_inner()).set_notice("已复制测试结果");
        }
        InvalidateRect(h, null(), 0);
    }
}
