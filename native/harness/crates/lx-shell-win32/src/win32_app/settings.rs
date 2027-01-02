//! Settings: sections at the top, below them cards of rows with one control each.
use super::kit::*;
use super::slide::Slide;
use super::*;
use lx_contract::{FontAction, FontDto, LayoutAction};
use serde_json::json;

use own::{NOTED, ROW};
/// Width of the box with a shortcut.
const KEY: i32 = 168;

enum Control {
    Switch(bool, HitAction),
    /// Current value of a list that opens.
    List(String, ActivePopover),
    Choice(Vec<(String, bool, HitAction)>),
    Buttons(Vec<(String, HitAction)>),
    /// The same, with the level of the microphone before them.
    Mic(Vec<(String, HitAction)>, bool),
    /// Position, where the filled part begins, shown value.
    Slide(f32, f32, String, Slide),
    /// Shortcuts of an action in the window and everywhere.
    Keys(lx_contract::HotkeyDto, bool, bool),
    /// Field of the desktop lyrics and its colour.
    Color(&'static str, String),
    /// The colours of the lyrics page together.
    Sample(Box<KernelSnapshot>),
    /// Themes to choose from, the one in use, and those for light and dark.
    Themes(Arc<Vec<lx_contract::ThemeCardDto>>, String, Option<(String, String)>, i32),
    /// Another control from a plugin, and what it sets.
    Other(lx_contract::ui::ControlDto, own::Goal),
    /// A whole line of a plugin.
    Block(Box<lx_contract::ui::BlockDto>),
    Nothing,
}
struct Line {
    name: String,
    note: String,
    control: Control,
}
fn line(name: impl Into<String>, control: Control) -> Line {
    Line { name: name.into(), note: String::new(), control }
}
impl Line {
    fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
    fn height(&self) -> i32 {
        match self.control {
            Control::Themes(.., height) => height,
            Control::Block(ref b) => own::row_height(b),
            Control::Sample(_) => 100,
            _ if self.note.is_empty() => ROW,
            _ => NOTED,
        }
    }
}
struct Group {
    title: &'static str,
    lines: Vec<Line>,
}
/// The name of the plugin in use where there is only one at a time.
fn active(snap: &KernelSnapshot, group: &str) -> String {
    snap.plugins.iter().find(|p| p.active && p.manifest.group.id() == group).map(|p| p.manifest.name.clone()).unwrap_or_default()
}
fn plugin(snap: &KernelSnapshot, id: &str) -> bool {
    tray::enabled(snap, id)
}
fn run(cmd: KernelCommand) -> HitAction {
    HitAction::Run(cmd)
}
fn button(label: &str, action: HitAction) -> Control {
    Control::Buttons(vec![(label.into(), action)])
}

use lx_contract::settings::TABS;

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let head = p.header("设置", "");
    let tabs: Vec<_> = TABS.iter().map(|(id, name, _)| (name.to_string(), p.st.settings_tab == *id, HitAction::SettingsTab(id))).collect();
    let x = p.after(&head, "设置");
    let find = p.st.settings_find.clone();
    let wide = p.px(190);
    // The sections beside the name when there is room, or else in a row of their own.
    let beside = x + p.segments_width(&tabs) + p.px(12) + wide <= p.area.right;
    let field = rc(p.area.right - wide, head.top + p.px(2), wide, p.px(30));
    find::field(&mut p, field, find::Where::Settings, &find);
    if find.is_empty() {
        p.segments(if beside { x } else { p.area.left }, if beside { head.top + p.px(2) } else { p.area.top }, &tabs);
        if !beside {
            p.area.top += p.px(42);
        }
    }
    let id = p.st.settings_tab;
    let look_width = p.width() * 96 / p.st.dpi;
    let web = p.st.web_url.clone();
    let of = |id: &str| match id {
        "lyrics" => lyrics(snap),
        "look" => look(snap, look_width),
        "desktop" => desktop(snap, web.as_deref()),
        "download" => download(snap),
        "keys" => shortcuts(snap),
        "link" => link(snap, web.as_deref()),
        "general" => general(snap),
        _ => play(snap),
    };
    let tab = TABS.iter().find(|t| t.0 == id).map_or("", |t| t.1);
    let _in = own::inside(&[if find.is_empty() { tab } else { "" }]);
    let groups = if find.is_empty() {
        split(id, with_plugins(tab, of(id), snap), p.st.settings_more.contains(&id))
    } else {
        found(&find, of)
    };
    if groups.is_empty() {
        let r = rc(p.area.left, p.area.top, p.width(), p.px(24));
        p.text(SMALL, r, &format!("没有找到「{find}」。换个说法试试，或者到「插件中心」里找"), &th_muted(&p), LEFT);
    }
    let folia = find.is_empty() && id == "link";
    let total: i32 = groups.iter().map(|g| 30 + 16 + g.lines.iter().map(Line::height).sum::<i32>()).sum();
    let mut y = p.scroll(p.px(total + if folia { folia::height(&snap.folia) } else { 0 } + 16));
    for group in groups {
        let th = p.th;
        let r = rc(p.area.left, y, p.width(), p.px(24));
        p.text(SMALL, r, group.title, &th.text_secondary, LEFT);
        let _in = own::inside(&[group.title]);
        if matches!(group.lines[0].control, Control::Keys(..)) {
            for (i, name) in ["窗口内", "所有程序"].into_iter().enumerate() {
                let column = rc(r.right - p.px(16 + KEY * (2 - i as i32) + 8 * (1 - i as i32)), y, p.px(KEY), p.px(24));
                p.text(CAPTION, column, name, &th.text_muted, CENTER);
            }
        }
        y += p.px(30);
        let height = group.lines.iter().map(|l| p.px(l.height())).sum();
        let card = rc(p.area.left, y, p.width(), height);
        if p.visible(&card) {
            p.card(card);
            let mut top = y;
            for (i, line) in group.lines.into_iter().enumerate() {
                let r = rc(card.left, top, card.right - card.left, p.px(line.height()));
                if i > 0 {
                    let color = p.hairline();
                    p.fill(rc(r.left + p.px(16), r.top, r.right - r.left - p.px(16), 1), 0, Some(color), None);
                }
                if p.visible(&r) {
                    draw(&mut p, r, line);
                }
                top = r.bottom;
            }
        }
        y += height + p.px(16);
    }
    if folia {
        y -= p.px(16);
        folia::section(&mut p, y, &snap.folia);
    }
    p.end_scroll();
}

fn th_muted(p: &Pane) -> String {
    p.th.text_muted.clone()
}
/// What few people need goes to the end, behind 「高级设置」. A line that begins with a space belongs to the one above it.
fn split(tab: &'static str, groups: Vec<Group>, open: bool) -> Vec<Group> {
    let (mut usual, mut rest, mut count) = (Vec::new(), Vec::new(), 0);
    for group in groups {
        let mut to = false;
        let (late, now): (Vec<_>, Vec<_>) = group.lines.into_iter().partition(|l| {
            if !l.name.starts_with('　') {
                to = lx_contract::settings::is_advanced(tab, &l.name);
            }
            to
        });
        count += late.len();
        usual.extend((!now.is_empty()).then_some(Group { title: group.title, lines: now }));
        rest.extend((!late.is_empty()).then_some(Group { title: group.title, lines: late }));
    }
    if count > 0 {
        let more = line("高级设置", button(if open { "收起" } else { "展开" }, HitAction::SettingsMore(tab))).note(format!("{count} 项，平时用不到"));
        usual.push(Group { title: "", lines: vec![more] });
        if open {
            usual.extend(rest);
        }
    }
    usual
}
/// Every setting whose name, note or group says all the words. They work right there.
fn found(find: &str, of: impl Fn(&str) -> Vec<Group>) -> Vec<Group> {
    let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let both = |text: &str| format!("{text} {} ", language::say(text));
    let meant = lx_contract::settings::is_meant;
    let mut out = Vec::new();
    for (id, name, _) in TABS {
        for group in of(id) {
            let (own, mut to) = (meant(&words, &both(name), &both(group.title)), false);
            let place = both(name) + &both(group.title);
            let lines: Vec<_> = group.lines.into_iter().filter(|l| {
                if !l.name.starts_with('　') || !to {
                    to = own || meant(&words, &place, &(both(&l.name) + &both(&l.note)));
                }
                to
            }).collect();
            if !lines.is_empty() {
                out.push(Group { title: own::keep(&format!("{name} › {}", group.title)), lines });
            }
        }
    }
    out
}

/// The settings as the plugins of the user want them.
fn with_plugins(tab: &str, mut groups: Vec<Group>, snap: &KernelSnapshot) -> Vec<Group> {
    use lx_contract::ui::BlockDto;
    own::arrange(&mut groups, |g| g.title.into());
    for g in &mut groups {
        let _in = own::inside(&[g.title]);
        own::arrange(&mut g.lines, |l| l.name.clone());
        for l in &mut g.lines {
            let Some(said) = own::said(&l.name) else { continue };
            if let Some(note) = said.note {
                l.note = note;
            }
            if let Some(mut c) = said.control {
                let (goal, now) = if c.act.is_empty() { setter(&l.control, snap).unwrap_or_default() } else { (own::Goal::Act(c.act.clone()), json!(null)) };
                if c.act.is_empty() && !(c.kind == "button" && !c.value.is_null()) {
                    c.value = now;
                }
                l.control = Control::Other(c, goal);
            } else if !said.act.is_empty() {
                let act = own::later(own::Do::Act(own::Goal::Act(said.act), json!(null)));
                match &mut l.control {
                    Control::Switch(_, old) => *old = act,
                    Control::Buttons(all) => all.iter_mut().for_each(|b| b.1 = act.clone()),
                    Control::Choice(all) => all.iter_mut().for_each(|b| b.2 = act.clone()),
                    other => *other = button("打开", act),
                }
            }
        }
    }
    let names: Vec<_> = groups.iter().map(|g| (g.title.to_owned(), g.lines.iter().map(|l| l.name.clone()).collect())).collect();
    let row = |b: BlockDto| line(b.name.clone(), Control::Block(Box::new(b)));
    let mut shift = std::collections::HashMap::<usize, Vec<usize>>::new();
    for (at, block) in own::settings(tab, &names) {
        match at {
            Some((g, at)) => {
                // Those before it have moved it on.
                let moved = shift.entry(g).or_default();
                let real = at + moved.iter().filter(|m| **m <= at).count();
                moved.push(at);
                let lines = &mut groups[g].lines;
                lines.insert(real.min(lines.len()), row(block));
            }
            None if block.kind == "group" => groups.push(Group { title: own::keep(&block.name), lines: block.items.into_iter().map(row).collect() }),
            None => groups.push(Group { title: "", lines: vec![row(block)] }),
        }
    }
    groups.retain(|g| !g.lines.is_empty());
    groups
}
/// How the control of a line sets what it is for, and what that is now.
fn setter(control: &Control, snap: &KernelSnapshot) -> Option<(own::Goal, serde_json::Value)> {
    let now = &snap.playback;
    match control {
        Control::Switch(on, action) => own::setter(&[(*on, action.clone())]),
        Control::Choice(all) => own::setter(&all.iter().map(|c| (c.1, c.2.clone())).collect::<Vec<_>>()),
        Control::Slide(_, _, value, kind) => {
            let (goal, _) = own::setter(&[0., 1.].map(|at| (false, run(kind.command(at)))))?;
            let number: String = value.chars().take_while(|c| c.is_ascii_digit() || *c == '-' || *c == '.').collect();
            Some((goal, json!(number.parse::<f64>().unwrap_or(0.) as i64)))
        }
        Control::List(_, popover) => {
            let (a, b, value) = match popover {
                ActivePopover::SettingsQuality => (HitAction::SetPreferredQuality("a".into()), HitAction::SetPreferredQuality("b".into()), json!(now.preferred_quality)),
                ActivePopover::SettingsSpeed => (HitAction::SetSpeed(1), HitAction::SetSpeed(2), json!(now.speed_percent)),
                ActivePopover::SettingsMode => (HitAction::SetPlaybackMode(0), HitAction::SetPlaybackMode(1), json!(now.active_mode_idx)),
                _ => return None,
            };
            Some((own::setter(&[(false, a), (false, b)])?.0, value))
        }
        Control::Buttons(all) => Some((own::Goal::Same(Box::new(all.first()?.1.clone())), json!(null))),
        _ => None,
    }
}

unsafe fn draw(p: &mut Pane, r: RECT, line: Line) {
    let th = p.th;
    let (left, right, mid) = (r.left + p.px(16), r.right - p.px(16), (r.top + r.bottom) / 2);
    let mut edge = right;
    match line.control {
        Control::Nothing => {}
        Control::Block(b) => return own::row(p, r, &b),
        Control::Sample(snap) => return stage::sample(p, &snap, RECT { left, right, top: r.top + p.px(8), bottom: r.bottom - p.px(8) }),
        Control::Other(c, goal) => edge = own::control(p, right, mid, &c, &goal),
        Control::Themes(themes, active, halves, _) => return themes::tiles(p, r, &themes, &active, halves),
        Control::Switch(on, action) => {
            edge = right - p.px(38);
            p.switch(edge, mid - p.px(11), on, action);
        }
        Control::List(value, popover) => {
            let w = (language::width(p.dc, p.st.fonts[SMALL], &value) + p.px(50)).clamp(p.px(110), p.px(300));
            edge = right - w;
            let b = rc(edge, mid - p.px(14), w, p.px(28));
            let open = p.st.popover == popover;
            let value = language::say(&value).into_owned();
            p.select(b, &value, open, &th.text_primary);
            p.hit(b, HitAction::OpenDropdown(popover, b));
        }
        Control::Choice(items) => {
            edge = right - p.segments_width(&items);
            p.segments(edge, mid - p.px(15), &items);
        }
        Control::Buttons(_) | Control::Mic(..) => {
            let (items, meter) = match line.control {
                Control::Mic(items, on) => (items, on),
                Control::Buttons(items) => (items, false),
                _ => return,
            };
            for (label, action) in items.into_iter().rev() {
                let w = p.chip_width(&label);
                edge -= w;
                p.button(rc(edge, mid - p.px(14), w, p.px(28)), &label, Tone::Plain, Some(action));
                edge -= p.px(8);
            }
            if meter {
                edge -= p.px(84);
                p.meter(rc(edge, mid - p.px(3), p.px(76), p.px(6)));
            }
        }
        Control::Slide(at, from, value, kind) => {
            let number = rc(right - p.px(56), r.top, p.px(56), r.bottom - r.top);
            p.text(SMALL, number, &value, &th.text_primary, RIGHT);
            let w = p.px(240);
            edge = number.left - p.px(12) - w;
            p.slider(rc(edge, mid - p.px(14), w, p.px(28)), at, from, kind);
        }
        Control::Keys(keys, local, global) => {
            use lx_contract::HotkeyScope::*;
            for (scope, key, on) in [(Global, &keys.global, global), (Local, &keys.local, local)] {
                edge -= p.px(KEY);
                let b = rc(edge, mid - p.px(14), p.px(KEY), p.px(28));
                let waits = hotkeys::recording(scope, &keys.action);
                let fill = if waits { argb(&th.accent_soft, 255) } else { p.tint(p.over(&b)) };
                p.fill(b, 99, Some(fill), waits.then_some(argb(&th.accent, 220)));
                let label = match key.as_str() {
                    _ if waits => "请按下按键…".into(),
                    "" => "未设置".into(),
                    key => lx_contract::hotkey_label(key),
                };
                let color = if waits { &th.accent } else if key.is_empty() || !on { &th.text_muted } else { &th.text_primary };
                p.text(SMALL, b, &label, color, CENTER);
                p.hit(b, HitAction::Later(PostAction::RecordKey(scope, keys.action.clone())));
                edge -= p.px(8);
            }
        }
        Control::Color(key, now) => {
            let other = !desk::COLORS.iter().any(|(hex, _)| *hex == now) && now != "#000000";
            let mut dots: Vec<(String, bool)> = desk::COLORS.iter().filter(|(hex, _)| key == "played" || !hex.is_empty()).map(|(hex, _)| (hex.to_string(), *hex == now)).collect();
            if key == "shadow" {
                dots.push(("#000000".into(), now == "#000000"));
            }
            edge -= p.px(52);
            let b = rc(edge, mid - p.px(13), p.px(52), p.px(26));
            p.button(b, "其他…", if other { Tone::Soft } else { Tone::Quiet }, Some(HitAction::Later(PostAction::LyricColor(key))));
            for (hex, on) in dots.into_iter().rev() {
                edge -= p.px(28);
                let (cx, cy, size) = (edge + p.px(13), mid, p.px(18));
                let ring = rc(cx - size / 2 - p.px(3), cy - size / 2 - p.px(3), size + p.px(6), size + p.px(6));
                if on {
                    p.fill(ring, 12, None, Some(argb(&th.text_primary, 230)));
                }
                let dot = rc(cx - size / 2, cy - size / 2, size, size);
                let border = p.hairline();
                p.fill(dot, 99, Some(argb(if hex.is_empty() { &th.accent } else { &hex }, 255)), Some(border));
                if hex.is_empty() {
                    p.text(CAPTION, dot, "A", &th.accent_text, CENTER);
                }
                p.hit(ring, run(match key.strip_prefix("theme.") {
                    Some(key) => themes::edit(json!({ key: hex })),
                    None => desk::set(json!({ key: hex })),
                }));
            }
        }
    }
    let text = RECT { left, right: edge - p.px(12), ..r };
    if line.note.is_empty() {
        p.text(BODY, text, &line.name, &th.text_primary, LEFT);
    } else {
        p.text(BODY, RECT { top: r.top + p.px(9), bottom: r.top + p.px(31), ..text }, &line.name, &th.text_primary, LEFT);
        let left = text.left + if line.name.starts_with('　') { p.px(15) } else { 0 };
        p.text(CAPTION, RECT { left, top: r.top + p.px(32), bottom: r.top + p.px(50), ..text }, &line.note, &th.text_muted, LEFT);
    }
}

fn flag(name: &str, key: &str, on: bool) -> Line {
    line(name, Control::Switch(on, run(tray::options(json!({ key: !on })))))
}
fn number(key: &str, now: u8, all: &[(u8, &str)]) -> Control {
    Control::Choice(all.iter().map(|(n, name)| (name.to_string(), *n == now, run(tray::options(json!({ key: n }))))).collect())
}
pub(super) unsafe fn sleep_time(h: HWND) {
    let field = form::Field::new("多少分钟后停止", "", form::Kind::Text);
    let check = |v: &[String]| match v[0].trim().parse::<u32>() {
        Result::Ok(1..=1440) => Result::Ok(()),
        _ => Err("请输入 1 到 1440 之间的整数".to_string()),
    };
    if let Some(minutes) = form::show(h, "定时停止播放", "", "确定", vec![field], &check).and_then(|v| v[0].trim().parse().ok()) {
        tray::run(h, KernelCommand::SetSleepTimer { minutes });
    }
}

/// How much of what was played stays on this device.
fn kept(snap: &KernelSnapshot) -> Vec<Line> {
    if !plugin(snap, lx_contract::SONG_CACHE) {
        return vec![];
    }
    let (now, has) = (snap.options.song_cache, snap.kept_songs);
    let mut room: Vec<_> = lx_contract::SONG_ROOM.iter().map(|(n, name)| (*n, name.to_string())).collect();
    // One that was set in another way.
    if let Err(at) = room.binary_search_by_key(&now, |r| r.0) {
        room.insert(at, (now, format!("{now} MB")));
    }
    let all = room.into_iter().map(|(n, name)| (name, n == now, run(tray::options(json!({ "song_cache": n }))))).collect();
    let mut lines = vec![line("歌曲缓存", Control::Choice(all)).note("听过的平台歌曲再听时马上开始。满了先删最久没听的")];
    if has.songs > 0 {
        let empty = run(KernelCommand::Options { action: lx_contract::OptionsAction::EmptySongs });
        lines.push(line("已缓存的歌曲", button("清空", empty)).note(format!("{} 首 · {}", has.songs, lx_contract::jobs::amount(has.bytes))));
    }
    lines
}

fn play(snap: &KernelSnapshot) -> Vec<Group> {
    let now = &snap.playback;
    let mode = snap.playback_modes.get(now.active_mode_idx).cloned().unwrap_or_default();
    let o = &snap.options;
    let mut trouble = vec![line("重试次数", number("retries", o.retries, &[(0, "不重试"), (1, "1"), (2, "2"), (3, "3"), (5, "5")])).note("播放失败时，同一首歌再试几次")];
    trouble.push(line("每首歌询问的音源", number("scripts", o.scripts, &[(1, "1 个"), (2, "2 个"), (3, "3 个"), (0, "全部")])).note("一个音源没有找到时，最多问几个"));
    for place in 0..lx_contract::STEPS.len().min(o.steps.len() + 1) {
        let choices = lx_contract::STEPS.iter().map(|(id, name)| (Some(*id), *name)).chain([(None, "无")]).map(|(id, name)| {
            let on = o.steps.get(place).map(String::as_str) == id;
            (name.to_string(), on, run(tray::options(json!({ "steps": lx_contract::steps_with(&o.steps, place, id) }))))
        });
        let row = line(["先尝试", "然后", "最后"][place], Control::Choice(choices.collect()));
        trouble.push(if place == 0 { row.note("换平台：播放其他平台上的同一首歌") } else { row });
    }
    if !o.steps.is_empty() {
        trouble.push(flag("严格音质", "strict_quality", o.strict_quality).note("实际音质低于音源所说的音质时，按上面的顺序继续尝试"));
    }
    trouble.push(line("仍然失败时自动切歌", Control::Switch(now.auto_skip_on_error, HitAction::SetAutoSkipOnError(!now.auto_skip_on_error))).note("连续播放时才会。自己点的那首放不了会停下来，告诉你原因"));
    let mut songs = vec![
        line("音源", Control::List(active_lx_source_display(snap), ActivePopover::SettingsSource)).note("音源负责提供歌曲的播放地址"),
    ];
    if plugin(snap, "source.song-index") {
        songs.push(line("歌曲索引", button(if o.song_index.is_empty() { "填写…" } else { "修改…" }, HitAction::Later(PostAction::SongIndex))).note(if o.song_index.is_empty() { "搜索和播放自己服务器或代码仓库里的歌曲" } else { &o.song_index }));
    }
    let mut all = vec![
        Group {
            title: "声音",
            lines: vec![
                line("播放引擎", Control::List(now.active_engine.clone(), ActivePopover::SettingsEngine)),
                line("输出设备", Control::List(now.active_device.clone(), ActivePopover::SettingsDevice)),
                line("优先音质", Control::List(quality_full_label(&now.preferred_quality).into(), ActivePopover::SettingsQuality)).note("歌曲没有这个音质时，按下面「无法播放时」的顺序处理"),
                line("音效", button("打开", HitAction::SwitchPage("effects".into()))),
            ],
        },
        Group { title: "音源", lines: songs },
        Group {
            title: "视频",
            // With one of a kind there is nothing to choose.
            lines: [("video-engine", "视频引擎", "由谁解码插件里的视频。画面都在播放器的窗口里"), ("video-player", "视频播放器", "视频下方的控制条")]
                .into_iter()
                .filter(|(group, ..)| snap.plugins.iter().filter(|p| p.manifest.group.id() == *group).count() > 1)
                .map(|(group, name, note)| line(name, Control::List(active(snap, group), ActivePopover::SettingsVideo(group))).note(note))
                .collect(),
        },
        Group {
            title: "播放",
            lines: Vec::from([
                line("播放模式", Control::List(mode, ActivePopover::SettingsMode)),
                line("播放速度", Control::List(format!("{:.2}x", now.speed_percent as f32 / 100.), ActivePopover::SettingsSpeed)),
                line("启动后自动播放", Control::Switch(now.startup_auto_play, HitAction::SetStartupAutoPlay(!now.startup_auto_play))),
                flag("记住播放进度", "keep_position", o.keep_position).note("下次启动时从上次的位置继续"),
                flag("提前加载下一首", "prepare_next", o.prepare_next).note("切到下一首时不用等待"),
                flag("双击歌曲才播放", "double_click", o.double_click).note("避免误点。只影响鼠标，手指点按仍是一下就播放"),
                flag("手动选歌后重新随机", "fresh_shuffle", o.fresh_shuffle).note("随机播放会放完整个歌单再重复，开启后每次选歌都重新开始"),
                flag("定时停止前播完当前歌曲", "finish_song", o.finish_song).note("时间到了也先把这首歌放完"),
                flag("输出设备断开时暂停", "stop_on_unplug", o.stop_on_unplug).note("关闭时改用系统默认设备继续播放"),
                flag("播放时阻止电脑睡眠", "keep_awake", o.keep_awake).note("屏幕仍然可以关闭"),
            ]).into_iter().chain(kept(snap)).collect(),
        },
        Group { title: "无法播放时", lines: trouble },
        record(snap),
    ];
    if let Some(wanted) = mpv_wanted(&snap.mpv) {
        all[0].lines.insert(1, wanted);
    }
    if let Some(mpv) = mpv(snap) {
        all.insert(1, mpv);
    }
    all
}

/// Changes the user's own theme while looking at it.
fn theme_editor(snap: &KernelSnapshot) -> Option<Group> {
    use lx_contract::AppearanceAction::*;
    let (a, th) = (&snap.appearance, &snap.theme);
    let now = a.themes.iter().find(|t| t.id == a.active && t.own)?;
    let e = &a.edited;
    let part = |name: &str, key: &'static str, full: &'static str, color: &str| {
        let own = e[key].is_string();
        let mut all = vec![
            (if own { color.to_owned() } else { "选择…".into() }, HitAction::Later(PostAction::LyricColor(full))),
            ("颜色代码…".into(), HitAction::Later(PostAction::LyricCode(full))),
        ];
        if own {
            all.push(("自动".into(), run(themes::edit(json!({ key: null })))));
        }
        line(name, Control::Buttons(all))
    };
    let slide = |value: u64, kind| Control::Slide(value as f32 / 100., 0., format!("{value}%"), kind);
    let mut lines = vec![
        line("名称", button(&now.name, HitAction::Later(PostAction::ThemeName))),
        line("深色", Control::Switch(th.dark, run(themes::edit(json!({ "dark": !th.dark }))))),
        line("主题色", Control::Color("theme.accent", e["accent"].as_str().unwrap_or_default().to_uppercase())),
        line("　颜色代码", button(&th.accent.to_uppercase(), HitAction::Later(PostAction::LyricCode("theme.accent")))),
        line("界面染色", slide(e["tint"].as_u64().unwrap_or(0), Slide::ThemeTint)).note("背景带多少主题色"),
        part("背景颜色", "bg_canvas", "theme.bg_canvas", &th.bg_canvas),
        part("侧栏颜色", "bg_sidebar", "theme.bg_sidebar", &th.bg_sidebar),
        part("文字颜色", "text_primary", "theme.text_primary", &th.text_primary),
    ];
    lines.push(line("自带歌词页颜色", Control::Switch(e["lyric"].is_object(), run(themes::edit(json!({ "lyric": !e["lyric"].is_object() }))))).note("打开后，「设置 › 歌词」里的背景、文字颜色、透明度和模糊存进这个主题，换主题时一起换"));
    let mut picture = vec![("选择…".to_string(), HitAction::Later(PostAction::ThemePicture))];
    if now.picture {
        picture.push(("移除".into(), run(themes::act(Picture { path: String::new() }))));
    }
    lines.push(line("背景", Control::Buttons(picture)).note(if now.picture && motion::trouble() { "Windows 放不了这个视频，请换成 H.264 编码的 MP4" } else { "可以用图片、GIF 动图和视频。视频没有声音，看不见时自动暂停；关闭「动画」后停住不动" }));
    if now.picture {
        lines.push(line("背景遮盖", slide(th.dim.into(), Slide::ThemeDim)).note("越高文字越清楚"));
    }
    lines.push(line("删除这个主题", button("删除…", HitAction::Later(PostAction::ThemeRemove))));
    Some(Group { title: "编辑主题", lines })
}

fn look(snap: &KernelSnapshot, width: i32) -> Vec<Group> {
    use lx_contract::AppearanceAction::*;
    let a = &snap.appearance;
    let halves = a.follow.then(|| (a.light.clone(), a.dark.clone()));
    let mut groups = vec![Group { title: "主题", lines: vec![
        line("跟随系统深浅色", Control::Switch(a.follow, run(themes::act(Follow { on: !a.follow })))).note(if a.follow { "分别选择一个浅色主题和一个深色主题" } else { "Windows 切换深浅色时，自动更换主题" }),
        line("", Control::Themes(a.themes.clone(), a.active.clone(), halves, themes::height(a.themes.len(), width))),
        line("新建主题", button("新建", run(themes::act(New { name: String::new() })))).note("以正在使用的主题为起点，改动立即可见"),
    ] }];
    groups.extend(theme_editor(snap));
    let sizes = [(15, "小"), (16, "标准"), (18, "大")].map(|(n, name)| (name.to_string(), snap.layout.font_size == n, HitAction::FontSize(n)));
    let presets = snap.presets.iter().map(|preset| {
        let control = button(if preset.id == snap.active_preset { "恢复" } else { "应用" }, HitAction::ApplyPreset(preset.id.clone()));
        line(&preset.name, control).note(&preset.description)
    });
    groups.extend([
        covered(snap),
        Group { title: "文字", lines: vec![
            line("界面语言", Control::Choice(snap.plugins.iter().filter(|p| p.manifest.group.id() == "language").map(|p| (p.manifest.name.clone(), p.active, run(KernelCommand::ActivatePlugin { plugin_id: p.manifest.id.clone() }))).collect())),
            line("字体", button(&font_shown(snap), HitAction::Later(PostAction::PlayerFont))).note("可以选已安装的任意字体，也可以导入字体文件，导入的字体是插件"),
            line("字号", Control::Choice(sizes.into())),
            line("字重", Control::Choice([(300, "细"), (400, "标准"), (500, "中"), (600, "粗")].map(|(n, name)| (name.to_string(), snap.layout.font_weight == n, run(KernelCommand::Layout { action: LayoutAction::Set { layout: json!({ "font_weight": n }) } }))).into())).note("字体没有这一档时，用最接近的"),
        ] },
        Group { title: "预设", lines: presets.collect() },
    ]);
    groups
}

/// What the layout says about covers and colours, and which one is in use.
fn covered(snap: &KernelSnapshot) -> Group {
    let l = &snap.layout;
    let set = |key: &str, value: serde_json::Value| run(KernelCommand::Layout { action: LayoutAction::Set { layout: json!({ key: value }) } });
    let mut tints = vec![(0, "关"), (30, "淡"), (60, "标准"), (90, "浓")];
    let own = format!("{}%", l.cover_tint);
    if tints.iter().all(|t| t.0 != l.cover_tint) {
        tints.push((l.cover_tint, &own));
    }
    let icons = [("", "跟随主题"), ("quiet", "灰色")];
    let mut inks: Vec<_> = icons.iter().map(|(id, name)| (name.to_string(), l.icons == *id, set("icons", json!(id)))).collect();
    inks.push(("自定义…".into(), icons.iter().all(|i| i.0 != l.icons), HitAction::Later(PostAction::LyricColor("icons"))));
    let parts = lx_contract::ROW_PARTS.iter().map(|(id, name)| {
        let on = l.row_parts.iter().any(|p| p == id);
        let rest: Vec<_> = l.row_parts.iter().filter(|p| p != id).cloned().chain((!on).then(|| id.to_string())).collect();
        (name.to_string(), on, set("row_parts", json!(rest)))
    });
    Group { title: "界面样式", lines: vec![
        line("布局", button(&active(snap, "layout"), HitAction::Later(PostAction::LayoutPresets))).note("每套布局都记得自己的设置，随时可以换回来"),
        line("调整布局", button("开始", HitAction::Arrange(true))).note("拖动界面上的部件，松开就保存。可以存成多套预设"),
        line("封面颜色", Control::Choice(tints.iter().map(|(n, name)| (name.to_string(), *n == l.cover_tint, set("cover_tint", json!(n)))).collect())).note("主页和歌单的顶部带上封面的颜色。车机上不显示，避免滑动变慢"),
        line("歌单顶部", Control::Choice([("cover", "大封面"), ("plain", "一行标题")].map(|(id, name)| (name.to_string(), l.list_header == id, set("list_header", json!(id)))).into())),
        line("图标颜色", Control::Choice(inks)),
        line("收起侧边栏", Control::Switch(l.sidebar_hidden, set("sidebar_hidden", json!(!l.sidebar_hidden)))).note("点页面边上的小箭头也可以收起和展开"),
        line("侧边栏显示歌单封面", Control::Switch(l.list_covers, set("list_covers", json!(!l.list_covers)))),
        line("歌曲行显示", Control::Choice(parts.collect())),
        flag("显示歌曲的平台", "show_platform", snap.options.show_platform).note("在歌曲列表里标出来自哪个平台"),
        flag("动画", "animations", snap.options.animations).note("关闭后页面直接到位，也更省电"),
    ] }
}
/// Everything about lyrics in the player itself.
fn lyrics(snap: &KernelSnapshot) -> Vec<Group> {
    let choose = |key: &str, now: &str, items: &[(&str, &str)]| Control::Choice(items.iter().map(|(id, name)| (name.to_string(), *id == now, run(tray::options(json!({ key: id }))))).collect());
    let percent = |key: &str, now: u16, all: &[u16]| Control::Choice(all.iter().map(|n| (format!("{n}%"), *n == now, run(tray::options(json!({ key: n }))))).collect());
    let mut views = vec![("scroll", "滚动"), ("flow", "流动"), ("steps", "阶梯"), ("tilt", "倾诉")];
    if snap.sing.enabled {
        views.push(("sing", "K 歌"));
    }
    let l = &snap.layout;
    let set = |change: serde_json::Value| run(KernelCommand::Layout { action: LayoutAction::Set { layout: change } });
    let pick = |key: &str, now: &str, usual: &str, own: &str, start: &str| {
        let start = if now.is_empty() { start } else { now };
        Control::Choice(vec![(usual.into(), now.is_empty(), set(json!({ key: "" }))), (own.into(), !now.is_empty(), set(json!({ key: start })))])
    };
    // Below the choice, so that nobody has to leave the settings to see what a colour does.
    let tones = |ink: bool, now: &str| {
        if now.is_empty() {
            return vec![];
        }
        let [hue, much, bright] = tone(ink, now);
        let part = |i, at: f32, value: String| Control::Slide(at, 0., value, slide::Slide::LyricTone(ink, i));
        vec![
            line("　颜色代码", button(now, HitAction::Later(PostAction::LyricCode(tone_key(ink))))),
            line("　色相", part(0, hue / 360., format!("{hue:.0}°"))),
            line("　饱和度", part(1, much, format!("{:.0}%", much * 100.))),
            line("　明度", part(2, bright, format!("{:.0}%", bright * 100.))),
        ]
    };
    let mut colours = vec![line("背景", pick("lyric_back", &l.lyric_back, "跟随封面", "统一颜色", "#26304A")).note("统一颜色用在所有歌曲上，动效歌词和 K 歌也一样")];
    colours.extend(tones(false, &l.lyric_back));
    if !l.lyric_back.is_empty() {
        let slide = |value: u32, kind| Control::Slide(value as f32 / 100., 0., format!("{value}%"), kind);
        if snap.theme.picture.is_empty() {
            colours.push(line("　背景透明度", Control::Nothing).note("先在「外观」里选一张背景图片，这里才能透出来"));
        } else {
            colours.push(line("　背景透明度", slide(l.lyric_clear, slide::Slide::LyricClear)).note("透出「外观」里选的背景图片"));
        }
        if l.lyric_through(&snap.theme) {
            colours.push(line("　背景图片模糊", slide(l.lyric_blur, slide::Slide::LyricBlur)).note("动图和视频不模糊"));
        }
    }
    let start = if l.lyric_back.is_empty() { "#FFFFFF" } else { lx_contract::ink_on(&l.lyric_back) };
    colours.push(line("文字颜色", pick("lyric_ink", &l.lyric_ink, "自动", "自定义", start)).note("自动会按背景选白字或黑字。其他句和译文比正在唱的一句淡"));
    colours.extend(tones(true, &l.lyric_ink));
    if snap.appearance.edited["lyric"].is_object() {
        colours.insert(0, line("颜色存在主题里", Control::Nothing).note("下面的颜色只属于正在使用的主题，换主题时一起换"));
    }
    if !(l.lyric_back.is_empty() && l.lyric_ink.is_empty()) {
        // Above the sliders: below them it would lie outside a small window.
        colours.insert(0, line("", Control::Sample(Box::new(snap.clone()))));
        colours.push(line("歌词页的颜色", button("恢复默认", set(json!({ "lyric_back": "", "lyric_ink": "", "lyric_clear": 0, "lyric_blur": 40 })))));
    }
    let mut page = vec![
        line("显示方式", choose("lyric_view", &snap.options.lyric_view, &views)).note("滚动显示整首歌词，流动、阶梯、倾诉每次演一句，K 歌显示音高和下一句的开始时间"),
        line("歌词页字号", Control::Choice([70u16, 85, 100, 120, 140, 170, 200].map(|n| (format!("{n}%"), n == snap.options.lyric_size, run(tray::options(json!({ "lyric_size": n }))))).into())),
        line("对齐", choose("lyric_align", &snap.options.lyric_align, &[("left", "靠左"), ("center", "居中"), ("right", "靠右")])),
        flag("逐字点亮", "lyric_words", snap.options.lyric_words).note("关闭后整行一起点亮"),
        flag("火花", "lyric_sparks", snap.options.lyric_sparks).note("每个字唱出时向四周散开，滚动时不显示"),
        line("频谱", Control::Switch(plugin(snap, bars::ID), HitAction::TogglePlugin(bars::ID.into()))).note("在歌词页随音乐起伏"),
        flag("歌词页屏幕常亮", "lyric_awake", snap.options.lyric_awake).note("打开歌词页并且正在播放时，屏幕不自动关闭。会多用一些电"),
        flag("显示歌曲总时长", "lyric_length", snap.options.lyric_length).note("歌词页进度条右边显示歌曲一共多长，关闭时显示还剩多久。点那个时间也能切换"),
        flag("启动时全屏显示歌词", "start_full", snap.options.start_full),
    ];
    page.splice(1..1, colours);
    vec![
        Group { title: "歌词页", lines: page },
        Group { title: "歌词内容", lines: vec![
            flag("显示繁体字", "traditional", snap.options.traditional),
            flag("罗马音放在译文上方", "swap_lyrics", snap.options.swap_lyrics),
            line("歌词时间每次移动", button(&format!("{} 秒", lx_contract::seconds(snap.options.lyric_step.into(), false)), HitAction::Later(PostAction::LyricSteps))).note("歌词页「时间」里每按一次，歌词提前或延后多少"),
        ] },
        Group { title: "K 歌", lines: vec![
            line("K 歌下方的字", percent("sing_words", snap.options.sing_words, &[60, 80, 100, 125, 150, 200, 250])).note("音高条下面那排字，直播歌词也用这个大小"),
            line("音高区高度", percent("sing_band", snap.options.sing_band, &[40, 60, 80, 100, 125, 150, 200])).note("K 歌和直播歌词里音高条占的高度"),
        ] },
    ]
}
fn font_shown(snap: &KernelSnapshot) -> String {
    let font = &snap.theme.font;
    snap.appearance.fonts.iter().find(|f| f.family == *font).map_or(if font.is_empty() { "跟随主题" } else { font }, |f| &f.name).into()
}
fn island(snap: &KernelSnapshot) -> Group {
    let on = plugin(snap, island::ID);
    let mut lines = vec![line("显示歌词岛", Control::Switch(on, HitAction::TogglePlugin(island::ID.into()))).note("屏幕顶部的黑色胶囊，鼠标停留时展开成迷你播放器")];
    if on {
        lines.push(flag("保持展开", "island_open", snap.options.island_open));
        if snap.options.island_place.is_some() {
            lines.push(line("位置", button("放回屏幕顶部", run(tray::options(json!({ "island_place": null }))))));
        }
    }
    Group { title: "歌词岛", lines }
}

fn desktop(snap: &KernelSnapshot, web: Option<&str>) -> Vec<Group> {
    let id = "lyrics.desktop-overlay";
    if !plugin(snap, id) {
        return vec![Group { title: "桌面歌词", lines: vec![line("桌面歌词插件已停用", button("启用插件", HitAction::TogglePlugin(id.into())))] }, island(snap)];
    }
    let d = &snap.desktop_lyric;
    let set = |key: &str, value: serde_json::Value| run(desk::set(json!({ key: value })));
    let flag = |name: &str, key: &str, on: bool| line(name, Control::Switch(on, set(key, json!(!on))));
    let pick = |key: &str, now: &str, items: &[(&str, &str)]| Control::Choice(items.iter().map(|(id, name)| (name.to_string(), *id == now, set(key, json!(id)))).collect());
    let slide = |now: u16, low: u16, high: u16, unit: &str, kind| Control::Slide((now.saturating_sub(low)) as f32 / (high - low) as f32, 0., format!("{now}{unit}"), kind);
    let split = d.mode != "single";
    vec![
        Group {
            title: "桌面歌词",
            lines: vec![
                line("显示桌面歌词", Control::Switch(snap.playback.desktop_lyrics_open, HitAction::ToggleDesktopLyrics)),
                line("显示方式", pick("mode", &d.mode, &desk::MODES)),
                line("排列方向", Control::Choice([("横排", false), ("竖排", true)].map(|(name, on)| (name.into(), d.vertical == on, run(desk::set(json!({ "vertical": on, "place": null }))))).into())),
                line("对齐", pick("align", &d.align, &[("left", "靠左"), ("center", if split { "左右错开" } else { "居中" }), ("right", "靠右")])),
                flag("逐字点亮", "words", d.words),
            ],
        },
        Group {
            title: "样式",
            lines: vec![
                line("字体", button(if d.font.is_empty() { "跟随主题" } else { &d.font }, HitAction::Later(PostAction::LyricFont))),
                line("字号", slide(d.size, 12, 96, "", Slide::LyricSize)),
                line("行距", slide(d.gap, 0, 80, "", Slide::LyricGap)),
                line("不透明度", slide(d.opacity as u16, 10, 100, "%", Slide::LyricOpacity)),
                line("已唱颜色", Control::Color("played", d.played.clone())),
                line("未唱颜色", Control::Color("color", d.color.clone())),
                line("阴影颜色", Control::Color("shadow", d.shadow.clone())),
            ],
        },
        Group {
            title: "窗口",
            lines: vec![
                flag("锁定歌词", "locked", d.locked).note("鼠标穿透。把鼠标移到歌词上，点出现的锁即可解锁"),
                flag("总在其他窗口之上", "on_top", d.on_top),
                flag("自动刷新置顶", "raise", d.raise).note("置顶后仍被某些程序遮挡时开启"),
                flag("不能拖出屏幕", "inside", d.inside),
                flag("有程序全屏时隐藏", "fullscreen_hide", d.fullscreen_hide),
                flag("暂停时变淡", "pause_fade", d.pause_fade),
                flag("暂停时隐藏", "pause_hide", d.pause_hide).note("继续播放时再出现"),
                flag("锁定后鼠标移入时变淡", "hover_fade", d.hover_fade),
                flag("在任务栏显示", "taskbar", d.taskbar).note("录屏软件找不到歌词窗口时开启"),
                line("恢复默认", Control::Buttons(vec![
                    ("窗口位置".into(), run(KernelCommand::DesktopLyric { action: lx_contract::DesktopLyricAction::ResetWindow })),
                    ("全部设置".into(), run(KernelCommand::DesktopLyric { action: lx_contract::DesktopLyricAction::Reset })),
                ])),
            ],
        },
        Group {
            title: "直播",
            lines: vec![
                line("背景", Control::Choice(lx_contract::overlay::BACKDROPS.iter().map(|(hex, name)| (name.to_string(), d.backdrop.eq_ignore_ascii_case(hex), set("backdrop", json!(hex)))).chain([("自定义…".to_string(), lx_contract::overlay::BACKDROPS.iter().all(|b| !d.backdrop.eq_ignore_ascii_case(b.0)), HitAction::Later(PostAction::LyricColor("backdrop")))]).collect()))
                    .note("录屏软件抠像时选一种纯色。显示方式选「直播」时和歌词页的 K 歌一样，窗口可以被录屏软件找到"),
                line("OBS 浏览器源", match web {
                    Some(web) => button("复制地址", HitAction::Later(PostAction::CopyText(format!("{}/live", web.trim_end_matches('/'))))),
                    None => button("网页服务没有运行", HitAction::SwitchPage("settings".into())),
                }).note("在 OBS 里添加「浏览器」来源并填入地址，背景透明，不用显示歌词窗口。字体、字号和颜色跟随上面的设置"),
            ],
        },
        island(snap),
    ]
}

/// Recording the voice and the music, which a button of the live lyrics starts as well.
fn record(snap: &KernelSnapshot) -> Group {
    use lx_contract::RecordAction;
    let (r, id) = (&snap.record, "lyrics.recorder");
    if !r.enabled {
        return Group { title: "录音", lines: vec![line("录音插件已停用", button("启用插件", HitAction::TogglePlugin(id.into())))] };
    }
    lx_runtime::recognize::want_microphones();
    let s = &r.settings;
    let act = |action| run(KernelCommand::Record { action });
    let mut place = vec![("更改…".to_string(), HitAction::Later(PostAction::RecordPlace)), ("打开".to_string(), act(RecordAction::Reveal))];
    if !s.folder.is_empty() {
        place.push(("恢复默认".into(), run(record_set(json!({ "folder": "" })))));
    }
    let slide = |now: u16, high: u16, unit: &str, kind| Control::Slide(now as f32 / high as f32, 0., format!("{now}{unit}"), kind);
    let format = snap.transfers.formats.iter().find(|f| f.id == s.format).map_or(s.format.as_str(), |f| &f.name);
    let mut lines = vec![
        line("录音", button(if r.on { "停止录音" } else { "开始录音" }, act(RecordAction::Toggle))).note(match (r.time(), r.error.as_str()) {
            (Some(time), _) => format!("正在录音 {time}"),
            (None, "") => "录下麦克风的人声、播放器的声音，或者两者都录。直播歌词和 K 歌里也有录音按钮".into(),
            (None, e) => e.into(),
        }),
        line("录什么", Control::Choice(lx_contract::RECORDS.iter().map(|(id, name)| (name.to_string(), s.what == *id, run(record_set(json!({ "what": id }))))).collect())).note("录的是原始声音，不降噪，也不加效果。外放时麦克风会把歌再录一遍，戴耳机唱最清楚"),
        line("麦克风", Control::Mic(
            vec![
                (format!("{} ▾", if r.microphone().is_empty() { "跟随系统" } else { r.microphone() }), HitAction::Later(PostAction::MicMenu)),
                if r.testing { ("停止".into(), act(RecordAction::Test { on: false })) } else { ("试音".into(), act(RecordAction::Test { on: true })) },
            ],
            r.testing || r.on,
        )).note(if r.testing { "对着麦克风说话，绿条会跟着动" } else { "录音、K 歌的音高和听歌识曲都用这一个" }),
        line("音乐来自", Control::Choice(lx_contract::RECORD_SOURCES.iter().map(|(id, name)| (name.to_string(), s.source == *id, run(record_set(json!({ "source": id }))))).collect())).note("只有播放器时，其他程序的声音不会录进去。在浏览器网页里发声时要选电脑的全部声音"),
        line("格式", button(format, HitAction::Later(PostAction::RecordFormat))).note("FLAC、ALAC 和 WAV 是无损的，MP3 和 AAC 文件更小"),
        line("保存位置", Control::Buttons(place)).note(&r.folder),
    ];
    if s.what == "voice" {
        lines.remove(3);
    }
    if s.what != "music" {
        lines.push(line("人声音量", slide(s.voice, 300, "%", Slide::RecordVoice)));
    }
    if s.what != "voice" {
        lines.push(line("音乐音量", slide(s.music, 300, "%", Slide::RecordMusic)));
        if s.what != "music" {
            lines.push(line("人声提前", slide(s.ahead, 500, " 毫秒", Slide::RecordAhead)).note("录出来人声比伴奏慢时调大，用蓝牙耳机时常常需要"));
        }
    }
    Group { title: "录音", lines }
}
pub(super) fn record_set(settings: serde_json::Value) -> KernelCommand {
    KernelCommand::Record { action: lx_contract::RecordAction::Set { settings } }
}
fn mic_items(r: &lx_contract::RecordDto) -> Vec<tray::Item> {
    r.microphones(&|text| language::say(text).into_owned()).into_iter().map(|(id, name)| tray::Item::Mark(name, r.settings.mic == id, HitAction::Run(record_set(json!({ "mic": id }))))).collect()
}
/// The microphone for recordings and for the pitch.
pub(super) unsafe fn mic_menu(h: HWND) {
    let Some(snap) = transfers::snapshot() else { return };
    lx_runtime::recognize::find_microphones();
    let (mut items, on) = (mic_items(&snap.record), snap.record.testing);
    items.extend([tray::Item::Line, tray::Item::Do(if on { "停止试音" } else { "试音" }.into(), HitAction::Run(KernelCommand::Record { action: lx_contract::RecordAction::Test { on: !on } }))]);
    tray::choose(h, items);
}
/// What to record, right beside the button that does it.
pub(super) unsafe fn record_menu(h: HWND) {
    use tray::Item;
    let Some(snap) = transfers::snapshot() else { return };
    let s = &snap.record.settings;
    let mark = |key: &str, now: &str, id: &str, name: &str| Item::Mark(name.into(), now == id, HitAction::Run(record_set(json!({ key: id }))));
    let mut items: Vec<Item> = lx_contract::RECORDS.iter().map(|(id, name)| mark("what", &s.what, id, name)).collect();
    items.extend([Item::Line, Item::Sub("格式".into(), snap.transfers.formats.iter().filter(|f| f.usable || f.id == s.format).map(|f| mark("format", &s.format, &f.id, &f.name)).collect())]);
    if s.what != "music" {
        lx_runtime::recognize::find_microphones();
        items.push(Item::Sub("麦克风".into(), mic_items(&snap.record)));
    }
    if s.what != "voice" {
        items.push(Item::Sub("音乐来自".into(), lx_contract::RECORD_SOURCES.iter().map(|(id, name)| mark("source", &s.source, id, name)).collect()));
    }
    items.push(Item::Do("打开录音所在位置".into(), HitAction::Run(KernelCommand::Record { action: lx_contract::RecordAction::Reveal })));
    tray::choose(h, items);
}
pub(super) unsafe fn record_place(h: HWND) {
    if let Some(folder) = kit::pick_folder(h, "选择录音的保存位置") {
        tray::run(h, record_set(json!({ "folder": folder })));
    }
}

fn shortcuts(snap: &KernelSnapshot) -> Vec<Group> {
    use lx_contract::{HotkeyAction, HotkeyScope::*};
    if !plugin(snap, hotkeys::ID) {
        return vec![Group { title: "快捷键", lines: vec![line("快捷键插件已停用", button("启用插件", HitAction::TogglePlugin(hotkeys::ID.into())))] }];
    }
    let keys = &snap.hotkeys;
    let act = |action| run(KernelCommand::Hotkeys { action });
    let mut groups = vec![Group {
        title: "开关",
        lines: vec![
            line("窗口内快捷键", Control::Switch(keys.local_on, act(HotkeyAction::Enable { scope: Local, on: !keys.local_on }))),
            line("全局快捷键", Control::Switch(keys.global_on, act(HotkeyAction::Enable { scope: Global, on: !keys.global_on }))).note("在其他程序里也能使用"),
            if system::has_card() {
                line("键盘上的播放键", Control::Nothing).note("由系统媒体面板处理，可在「常规」中关闭面板后单独设置")
            } else {
                line("键盘上的播放键", Control::Switch(keys.media, act(HotkeyAction::Media { on: !keys.media })))
            },
        ],
    }];
    for title in ["播放", "桌面歌词", "窗口"] {
        let lines = keys.list.iter().filter(|k| k.group == title).map(|k| {
            let row = line(&k.name, Control::Keys(k.clone(), keys.local_on, keys.global_on));
            if k.taken { row.note("全局快捷键已被其他程序占用") } else { row }
        });
        groups.push(Group { title, lines: lines.collect() });
    }
    groups.push(Group { title: "修改", lines: vec![line("恢复默认快捷键", button("恢复默认", act(HotkeyAction::Reset))).note("点按上面的按键框，再按下新的按键。Delete 清除，Esc 取消。")] });
    groups
}

fn download(snap: &KernelSnapshot) -> Vec<Group> {
    let (loads, turns) = ("integration.downloader", "dsp.wav-converter");
    if !plugin(snap, loads) {
        return vec![Group { title: "下载", lines: vec![line("下载中心插件已停用", button("启用插件", HitAction::TogglePlugin(loads.into())))] }];
    }
    let d = &snap.transfers.settings;
    let set = |key: &str, value: serde_json::Value| run(transfers::set(json!({ key: value })));
    let flag = |name: &str, key: &str, on: bool| line(name, Control::Switch(on, set(key, json!(!on))));
    let mut place = vec![("更改…".to_string(), HitAction::Later(PostAction::DownloadPlace)), ("打开".to_string(), HitAction::Later(PostAction::OpenFolder(PathBuf::from(&snap.downloads_dir))))];
    if !d.folder.is_empty() {
        place.push(("恢复默认".into(), set("folder", json!(""))));
    }
    let names = ["歌名 - 歌手", "歌手 - 歌名", "歌名"];
    let mut naming: Vec<_> = names.iter().map(|n| (n.to_string(), d.name == *n, set("name", json!(n)))).collect();
    naming.push(("自定义…".into(), !names.contains(&d.name.as_str()), HitAction::Later(PostAction::DownloadName)));
    let count = (1..=6u8).map(|n| (n.to_string(), d.parallel == n, set("parallel", json!(n)))).collect();
    // What else goes in shows once the lyrics themselves do.
    let kinds = |title: &str, prefix: &str, note: &str, on: [bool; 4]| {
        let mut all = vec![flag(title, &format!("{prefix}_lyrics"), on[0]).note(note)];
        if on[0] {
            for (name, key, note, on) in [
                ("　包含翻译", "translation", "外语歌词下面加上中文翻译", on[1]),
                ("　包含罗马音", "roman", "标出日语、韩语、粤语等歌词的读音", on[2]),
                ("　包含逐字歌词", "words", "用 LX Music 播放时能逐字点亮", on[3]),
            ] {
                all.push(flag(name, &format!("{prefix}_{key}"), on).note(note));
            }
        }
        all
    };
    let mut inside = vec![flag("嵌入封面", "picture", d.picture).note("封面图片存进歌曲文件里，在其他播放器、手机和车机上也能看到")];
    inside.extend(kinds("嵌入歌词", "tag", "歌词存进歌曲文件里，支持的播放器能直接显示", [d.tag_lyrics, d.tag_translation, d.tag_roman, d.tag_words]));
    let mut beside = kinds("同时保存歌词文件", "file", "在歌曲旁边存一个同名的 .lrc 文件，给不显示内嵌歌词的播放器用", [d.file_lyrics, d.file_translation, d.file_roman, d.file_words]);
    if d.file_lyrics {
        let codes = [("UTF-8", false), ("GBK", true)].map(|(name, on)| (name.to_string(), d.gbk == on, set("gbk", json!(on))));
        beside.push(line("歌词文件编码", Control::Choice(codes.into())).note("某些设备上中文乱码时选择 GBK"));
    }
    let mut after = vec![];
    if plugin(snap, turns) {
        after.push(flag("下载无损歌曲后转换格式", "convert", d.convert).note("例如把 FLAC 转成 MP3，文件更小"));
        if d.convert {
            let name = snap.transfers.formats.iter().find(|f| f.id == d.format).map_or(d.format.as_str(), |f| &f.name);
            after.push(line("目标格式", button(name, HitAction::Later(PostAction::DownloadFormat))));
            after.push(flag("转换成功后删除原文件", "delete_source", d.delete_source).note("只留下转换后的文件"));
        }
    } else {
        after.push(line("音频格式转换插件已停用", button("启用插件", HitAction::TogglePlugin(turns.into()))));
    }
    vec![
        Group {
            title: "保存",
            lines: vec![
                line("下载目录", Control::Buttons(place)).note(&snap.downloads_dir),
                flag("按歌单分文件夹", "by_list", d.by_list).note("每个歌单的歌曲放进一个同名文件夹"),
                line("文件命名", Control::Choice(naming)).note(format!("例如：{}", lx_runtime::download::example(&d.name))),
                flag("跳过同名文件", "skip_existing", d.skip_existing).note("关闭后会覆盖原有文件"),
            ],
        },
        Group {
            title: "下载",
            lines: vec![
                line("同时下载", Control::Choice(count)).note("数量过多可能会被音源限制"),
                flag("自动换源", "other_source", d.other_source).note("原平台无法下载时，用其他平台的同一首歌"),
            ],
        },
        Group { title: "写进歌曲文件的内容", lines: inside },
        Group { title: "歌词文件", lines: beside },
        Group { title: "格式转换", lines: after },
    ]
}

pub(super) unsafe fn proxy(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let fields = vec![form::Field::new("主机:端口", &snap.options.proxy, form::Kind::Text)];
    let check = |all: &[String]| lx_runtime::net::tidy_proxy(&all[0]).map(|_| ()).map_err(|e| e.to_string());
    if let Some(proxy) = form::show(h, "HTTP 代理", "例如 127.0.0.1:7890。清空后不使用代理。", "确定", fields, &check).and_then(|mut all| all.pop()) {
        let on = !proxy.trim().is_empty();
        tray::run(h, tray::options(json!({ "proxy": proxy, "proxy_on": on })));
    }
}

pub(super) unsafe fn song_index(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let o = &snap.options;
    let fields = vec![
        form::Field::new("列表地址", &o.song_index, form::Kind::Text),
        form::Field::new(if o.song_index_token { "访问令牌（留空沿用已保存的）" } else { "访问令牌（公开的地址不用填）" }, "", form::Kind::Secret),
    ];
    let check = |all: &[String]| lx_runtime::song_index::check(&all[0], &all[1]).map(|_| ()).map_err(|e| e.to_string());
    let note = "列表是一个 JSON 文件，格式与原版的 GitCode 音乐索引相同，歌曲路径从它所在的位置算起。清空地址后不再使用。";
    if let Some(all) = form::show(h, "歌曲索引", note, "确定", fields, &check) {
        let token = Some(all[1].trim().to_string()).filter(|t| !t.is_empty());
        tray::run(h, KernelCommand::Options { action: lx_contract::OptionsAction::Index { url: all[0].clone(), token } });
    }
}

pub(super) unsafe fn save_lists(h: HWND) {
    let filter = "洛雪歌单 (*.lxmc)\0*.lxmc\0JSON (*.json)\0*.json\0文本 (*.txt)\0*.txt\0表格 (*.csv)\0*.csv\0\0";
    if let Some(path) = pick_file_named(h, "导出全部歌单", filter, true, "lxmc", "LX Music 歌单.lxmc") {
        lists::save(h, &path, KernelCommand::ExportBackup { target_path: path.clone() });
    }
}
pub(super) unsafe fn save_settings(h: HWND) {
    if let Some(path) = pick_file_named(h, "导出设置", "设置 (*.json)\0*.json\0\0", true, "json", "LX Music 设置.json") {
        lists::save(h, &path, KernelCommand::Moving { action: lx_contract::MovingAction::SaveSettings { path: path.clone() } });
    }
}
pub(super) unsafe fn move_in(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let folder = if snap.original_dir.is_empty() {
        match kit::pick_folder(h, "选择原版 LX Music 的数据文件夹") {
            Some(folder) => folder,
            None => return,
        }
    } else {
        String::new()
    };
    let fields = lx_contract::PARTS.map(|(_, name)| form::Field::new(name, "1", form::Kind::Switch)).into();
    let check = |all: &[String]| if all.iter().any(|v| v == "1") { Result::Ok(()) } else { Err("请至少选择一项".to_string()) };
    let note = "已有的歌单会保留，只补充新的歌曲。原版的数据不会改动。";
    if let Some(all) = form::show(h, "从原版 LX Music 导入", note, "导入", fields, &check) {
        let parts = lx_contract::PARTS.iter().zip(all).filter(|(_, on)| on == "1").map(|((id, _), _)| id.to_string()).collect();
        tray::run(h, KernelCommand::Moving { action: lx_contract::MovingAction::Original { folder, parts } });
    }
}
pub(super) unsafe fn api_port(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let fields = vec![form::Field::new("1024 到 65535", snap.options.api_port.to_string(), form::Kind::Text)];
    let port = |all: &[String]| all[0].trim().parse::<u16>().ok().filter(|p| *p >= 1024);
    let check = |all: &[String]| port(all).map(|_| ()).ok_or("请填写 1024 到 65535 之间的数字".to_string());
    if let Some(all) = form::show(h, "开放 API 端口", "原版使用 23330。", "确定", fields, &check) {
        tray::run(h, tray::options(json!({ "api_port": port(&all) })));
    }
}
pub(super) unsafe fn mpv_path(h: HWND) {
    if let Some(path) = pick_single_file(h, "选择 MPV 程序", "MPV\0mpv.exe;mpv.com\0", false, "exe") {
        tray::run(h, tray::options(json!({ "mpv_path": path })));
    }
}
pub(super) unsafe fn mpv_args(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let split = |all: &str| all.lines().map(str::to_string).collect::<Vec<_>>();
    let fields = vec![form::Field::new("每行一个参数", snap.options.mpv_args.join("\r\n"), form::Kind::Lines)];
    let check = |all: &[String]| lx_runtime::mpv::check_args(&split(&all[0])).map(|_| ());
    let note = "例如 --audio-buffer=0.5 或 --audio-channels=stereo。只接受声音输出和缓冲相关的参数。";
    if let Some(text) = form::show(h, "MPV 启动参数", note, "确定", fields, &check).and_then(|mut all| all.pop()) {
        tray::run(h, tray::options(json!({ "mpv_args": split(&text) })));
    }
}
/// Fetching MPV, as long as there is none.
fn mpv_wanted(m: &lx_contract::MpvDto) -> Option<Line> {
    if m.found {
        return None;
    }
    Some(if m.installing {
        line("MPV", button("取消", run(KernelCommand::Mpv { action: lx_contract::MpvAction::Stop }))).note(&m.note)
    } else if m.megabytes == 0 {
        line("MPV", Control::Nothing).note(&m.offer)
    } else {
        let what = if m.failed { "重试" } else { "下载安装…" };
        line("MPV", button(what, HitAction::ActivatePlugin(lx_contract::MPV_ENGINE.into()))).note(if m.note.is_empty() { "另一个播放引擎，能独占输出设备、指定采样率，也用来播放 MV" } else { &m.note })
    })
}
/// Its engine was chosen and there is no MPV.
pub(super) unsafe fn install_mpv(h: HWND, then_use: bool) {
    let Some(m) = picked::state().map(|snap| snap.mpv) else { return };
    if m.installing {
        return;
    }
    if m.megabytes == 0 {
        form::show(h, "没有找到 MPV", &m.offer, "好", vec![], &|_| Result::Ok(()));
    } else if form::show(h, "没有找到 MPV，要现在安装吗？", &m.offer, "下载安装", vec![], &|_| Result::Ok(())).is_some() {
        tray::run(h, KernelCommand::Mpv { action: lx_contract::MpvAction::Install { then_use } });
    }
}
/// Only while MPV is the engine, others have nothing to set.
fn mpv(snap: &KernelSnapshot) -> Option<Group> {
    let o = &snap.options;
    if !snap.playback.active_engine.contains("MPV") {
        return None;
    }
    let mut place = vec![("选择…".to_string(), HitAction::Later(PostAction::MpvPath))];
    if !o.mpv_path.is_empty() {
        place.insert(0, ("自动查找".into(), HitAction::Run(tray::options(json!({ "mpv_path": "" })))));
    }
    let rates = [(0, "跟随歌曲"), (44100, "44.1k"), (48000, "48k"), (96000, "96k"), (192000, "192k")];
    Some(Group {
        title: "MPV",
        lines: vec![
            flag("原样输出", "mpv_pure", o.mpv_pure).note("不使用音效和音量均衡"),
            flag("独占输出设备", "mpv_exclusive", o.mpv_exclusive).note("播放时其他程序没有声音"),
            line("采样率", Control::Choice(rates.map(|(hz, name)| (name.to_string(), o.mpv_rate == hz, HitAction::Run(tray::options(json!({ "mpv_rate": hz }))))).into())),
            line("启动参数", button(&if o.mpv_args.is_empty() { "填写…".to_string() } else { format!("{} 个", o.mpv_args.len()) }, HitAction::Later(PostAction::MpvArgs))),
            line("程序位置", Control::Buttons(place)).note(if o.mpv_path.is_empty() { "自动找到的 MPV" } else { &o.mpv_path }),
        ],
    })
}

const HOME: &str = "https://github.com/xinzhihong-ship-it/lx-music-desktop-enhanced";
fn link(snap: &KernelSnapshot, web: Option<&str>) -> Vec<Group> {
    let mut reach = vec![match web {
        Some(url) => line("网页版", button("在浏览器中打开", HitAction::OpenWebUrl(url.into()))).note(url),
        None => line("网页版", Control::Nothing).note("启动时加 --web 开启"),
    }];
    reach.push(line("MCP", Control::Switch(snap.mcp_enabled, HitAction::TogglePlugin("integration.mcp-server".into()))).note("让 AI 助手搜歌、播放和修改设置"));
    if plugin(snap, instance::ID) {
        reach.push(flag("打开 lxmusic:// 链接", "links", snap.options.links).note("点击网页里的链接时搜索、打开歌单或播放"));
    }
    let o = &snap.options;
    let mut api = vec![];
    if plugin(snap, "integration.open-api") {
        let state = &snap.open_api;
        let note = if !state.error.is_empty() { state.error.clone() } else if state.addresses.is_empty() { "供直播歌词等第三方程序读取播放状态和控制播放。开启后任何网页都能使用".into() } else { state.addresses.join("　") };
        api.push(flag("开放 API 端口", "api_on", o.api_on).note(note));
        if o.api_on {
            api.push(flag("局域网内的设备也能使用", "api_lan", o.api_lan));
            api.push(line("端口", button(&o.api_port.to_string(), HitAction::Later(PostAction::ApiPort))));
        }
    }
    let network = vec![
        flag("使用代理", "proxy_on", o.proxy_on).note("关闭时按系统设置连接。局域网内的地址不经过代理"),
        line("代理地址", button(if o.proxy.is_empty() { "填写…" } else { &o.proxy }, HitAction::Later(PostAction::Proxy))),
    ];
    let mut keep = vec![];
    if plugin(snap, "integration.webdav-sync") {
        keep.push(line("导入备份", button("选择文件…", HitAction::ImportBackupPicker)).note("歌单或设置，也可以是原版导出的文件"));
        keep.push(line("导出", Control::Buttons(vec![("歌单…".into(), HitAction::ExportBackupPicker), ("设置…".into(), HitAction::Later(PostAction::SaveSettings))])).note("歌单可以存成 LXMC、JSON、文本或表格"));
    }
    if plugin(snap, "library.legacy-lxdb-ro") {
        let note = if snap.original_dir.is_empty() { "没有在这台电脑上找到，可以选择它的文件夹" } else { &snap.original_dir };
        keep.push(line("从原版 LX Music 导入", button("导入…", HitAction::Later(PostAction::MoveIn))).note(note));
    }
    keep.push(line("设备同步与 WebDAV", button("打开", HitAction::SwitchPage("sync".into()))));
    if let Some(dir) = lx_runtime::store::path().ok().and_then(|p| p.parent().map(PathBuf::from)) {
        let note = dir.display().to_string();
        keep.push(line("数据文件夹", button("打开", HitAction::Later(PostAction::OpenFolder(dir)))).note(note));
    }
    vec![
        Group { title: "连接", lines: reach },
        Group { title: "开放 API", lines: api },
        Group { title: "网络", lines: network },
        Group { title: "数据", lines: keep },
    ]
}
/// The program itself: how it starts, lists, the search, updates.
fn general(snap: &KernelSnapshot) -> Vec<Group> {
    let choose = |key: &str, now: &str, items: &[(&str, &str)]| Control::Choice(items.iter().map(|(id, name)| (name.to_string(), *id == now, run(tray::options(json!({ key: id }))))).collect());
    let o = &snap.options;
    let mut lists = vec![
        line("新添加的歌曲", Control::Choice([("放在顶部", true), ("放在底部", false)].map(|(name, on)| {
            (name.to_string(), snap.lists.add_first == on, HitAction::Run(KernelCommand::Lists { action: lx_contract::ListsAction::AddFirst { on } }))
        }).into())),
        flag("试听的歌自动加入「试听列表」", "keep_tried", o.keep_tried).note("在搜索、排行榜和歌单广场里点歌播放时"),
    ];
    if plugin(snap, "library.dislike-list") {
        let count = if snap.disliked_count > 0 { format!("{} 条", snap.disliked_count) } else { "没有规则".into() };
        lists.push(line("不喜欢的歌曲", button("编辑…", HitAction::Later(PostAction::EditDislikes))).note(count));
    }
    let site = |name: &str, page: &str| (name.to_string(), HitAction::OpenWebUrl(format!("{HOME}{page}")));
    let mut sites = vec![site("项目主页", ""), site("反馈问题", "/issues")];
    if !snap.update.enabled {
        sites.insert(1, site("下载新版本", "/releases"));
    }
    let mut news = updates(snap);
    news.push(line("插件中心", button("打开", HitAction::SwitchPage("plugins".into()))).note(&snap.plugins_dir));
    let about = vec![
        line(concat!("LX Music 原生版 ", env!("CARGO_PKG_VERSION")), Control::Buttons(sites)).note(format!("预览版 · Apache License 2.0 · 内存占用 {:.0} MB", process_memory_mib())),
        line("声明", Control::Nothing).note("非官方的个人分支，与 LX Music 原作者无关。播放器本身不提供音频、歌词和封面，代码由 AI 编程助手完成。"),
    ];
    let mut files = Vec::new();
    if plugin(snap, instance::ID) {
        files.push(flag("用 LX Music 打开歌曲文件", "files", snap.options.files).note("在资源管理器里双击歌曲就能播放，右键的「打开方式」里也有"));
        if snap.options.files {
            files.push(line("默认播放器", button("打开系统设置", HitAction::OpenWebUrl(instance::DEFAULTS.into()))).note("Windows 规定默认程序只能由你自己选：在打开的页面里把歌曲选成 LX Music"));
        }
    }
    vec![
        Group { title: "启动与窗口", lines: vec![
            line("启动方式", choose("start_in", &snap.options.start_in, &[("", "每次询问"), ("window", "应用窗口"), ("browser", "网页")])).note("网页在浏览器里打开，程序留在托盘"),
        ]
        .into_iter()
        .chain(files)
        .chain([
            flag("关闭窗口时收到托盘", "close_to_tray", snap.options.close_to_tray).note("继续在后台播放，从托盘图标打开或退出"),
            flag("窗口打开时也显示托盘图标", "tray_always", snap.options.tray_always),
            line("托盘图标", choose("tray_icon", &snap.options.tray_icon, &[("app", "软件图标"), ("origin", "原版绿色"), ("white", "白色"), ("black", "黑色"), ("auto", "跟随系统深浅")])),
            flag("在任务栏图标上显示进度", "taskbar_progress", snap.options.taskbar_progress),
            flag("在系统媒体面板中显示", "media_card", snap.options.media_card),
        ])
        .collect() },
        Group { title: "歌单", lines: lists },
        Group { title: "搜索", lines: vec![
            line("搜索记录", number("history", o.history, &[(0, "不保存"), (12, "12 条"), (30, "30 条"), (50, "50 条")])),
            flag("显示热门搜索", "hot_search", o.hot_search),
            flag("打开搜索页时定位到搜索框", "focus_search", o.focus_search),
            flag("离开搜索页时清空搜索框", "clear_search", o.clear_search),
        ] },
        Group { title: "更新与插件", lines: news },
        Group { title: "关于", lines: about },
    ]
}

/// Whether there is a new version, and what to do about it.
fn updates(snap: &KernelSnapshot) -> Vec<Line> {
    use lx_contract::UpdateAction as Act;
    let u = &snap.update;
    if !u.enabled {
        return Vec::new();
    }
    let run = |label: &str, action| (label.to_string(), HitAction::Run(KernelCommand::Update { action }));
    let page = || ("打开发布页".to_string(), HitAction::OpenWebUrl(if u.page.starts_with("https://") { u.page.clone() } else { format!("{HOME}/releases") }));
    let size = if u.megabytes > 0 { format!(" · {} MB", u.megabytes) } else { String::new() };
    let (note, buttons) = match u.state.as_str() {
        "checking" => ("正在检查…".to_string(), vec![]),
        "latest" => (format!("{} · 已经是最新版本", u.now), vec![run("检查更新", Act::Check)]),
        "unpublished" => (format!("{} · 还没有发布可以自动更新的版本", u.now), vec![run("检查更新", Act::Check), page()]),
        "found" if u.kind.is_empty() => (format!("有新版本：{}", u.title), vec![page()]),
        "found" => (format!("有新版本：{}{size}", u.title), vec![run("下载并安装", Act::Download), page()]),
        "loading" => (format!("正在下载 {} · {}%", u.title, u.percent), vec![run("取消", Act::Cancel)]),
        "ready" => (format!("{} 已经下载好", u.title), vec![run("重启并更新", Act::Install)]),
        "failed" => (u.note.clone(), vec![run("重试", if u.title.is_empty() { Act::Check } else { Act::Download }), page()]),
        _ => (u.now.clone(), vec![run("检查更新", Act::Check)]),
    };
    let mut lines = vec![line("软件更新", Control::Buttons(buttons)).note(note)];
    if u.state == "found" && !u.how.is_empty() {
        lines.push(line("怎么更新", Control::Nothing).note(u.how.clone()));
    }
    if matches!(u.state.as_str(), "found" | "loading" | "ready") && !u.notes.is_empty() {
        lines.push(line("更新内容", Control::Nothing).note(u.notes.replace('\n', " · ")));
    }
    let ways = [("auto", "自动下载"), ("tell", "先问我"), ("off", "不检查")];
    lines.push(line("有新版本时", Control::Choice(ways.iter().map(|(id, name)| (name.to_string(), *id == snap.options.update, HitAction::Run(tray::options(json!({ "update": id }))))).collect())).note(if u.how.is_empty() { "自动下载的在退出时装好。走插件市场的线路，国内国外都能下，核对过签名和校验值才会安装" } else { "这里只提醒，不会自己下载" }));
    if plugin(snap, "source.lx-sandbox") {
        lines.push(line("音源有新版本时", Control::Choice(market::SOURCE_NEWS.iter().map(|(id, name)| (name.to_string(), *id == snap.options.source_update, HitAction::Run(tray::options(json!({ "source_update": id }))))).collect())).note("每 12 小时到导入音源的网址查一次。音源的服务器说脚本太旧时，马上查"));
    }
    if plugin(snap, lx_contract::MARKET) {
        lines.push(line("插件有新版本时", Control::Choice(market::NEWS.iter().map(|(id, name)| (name.to_string(), *id == snap.options.plugin_update, HitAction::Run(tray::options(json!({ "plugin_update": id }))))).collect())).note("启动时查一次，以后每 3 小时查一次。新版本要更多权限时，总会先问你"));
        lines.push(line("下载线路", Control::Buttons(vec![("管理…".into(), market::later(market::Do::OpenLines))])).note("GitHub 连不上时换用的镜像站，可以自己添加和测速"));
    }
    lines
}

/// Shows a section from elsewhere, such as from the lyrics above the desktop.
pub(super) unsafe fn open(h: HWND, tab: &'static str) {
    STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            st.settings_tab = tab;
            st.settings_find.clear();
            st.page = "settings".into();
            st.prev_page = st.page.clone();
            st.scroll_y = 0;
        }
    });
    tray::show(h);
    InvalidateRect(h, null(), 0);
}

pub(super) fn layout(change: serde_json::Value) -> KernelCommand {
    KernelCommand::Layout { action: LayoutAction::Set { layout: change } }
}
pub(super) fn tone_key(ink: bool) -> &'static str {
    if ink { "lyric_ink" } else { "lyric_back" }
}
thread_local! {
    /// Hue, saturation and brightness behind and of the words, with the colour they make. A grey has no hue: without
    /// this the sliders would jump on the way through one.
    static TONES: std::cell::RefCell<[(String, [f32; 3]); 2]> = Default::default();
}
/// The parts of the colour in use.
fn tone(ink: bool, now: &str) -> [f32; 3] {
    TONES.with_borrow_mut(|t| {
        let t = &mut t[ink as usize];
        if !t.0.eq_ignore_ascii_case(now) {
            *t = (now.into(), lx_contract::to_hsv(now));
        }
        t.1
    })
}
/// Those parts with one of them at another place of its slider.
pub(super) fn turned(ink: bool, part: usize, ratio: f32) -> [f32; 3] {
    let mut hsv = TONES.with_borrow(|t| t[ink as usize].1);
    // 360 would be the red of 0 again, and the knob would jump there.
    hsv[part] = if part == 0 { (ratio * 360.).round().min(359.) } else { (ratio * 100.).round() / 100. };
    hsv
}
/// The slider was moved there.
pub(super) fn turn(ink: bool, part: usize, ratio: f32) {
    let hsv = turned(ink, part, ratio);
    TONES.with_borrow_mut(|t| t[ink as usize] = (lx_contract::from_hsv(hsv), hsv));
}
/// Asks for the code of a colour of the lyrics page or of the theme.
pub(super) unsafe fn code(h: HWND, key: &'static str) {
    if let Some(key) = key.strip_prefix("theme.") {
        return themes::code(h, key);
    }
    let Some(kernel) = tray::kernel() else { return };
    let l = kernel.lock().unwrap().active_layout();
    let old = if key == "lyric_ink" { l.lyric_ink } else { l.lyric_back };
    let Some(text) = form::ask(h, "颜色代码", &old) else { return };
    match lx_contract::read_hex(&text) {
        Some(hex) => tray::run(h, layout(json!({ key: hex }))),
        None => tray::run(h, layout(json!({ key: text }))),
    }
}

pub(super) unsafe fn color(h: HWND, key: &'static str) {
    if let Some(key) = key.strip_prefix("theme.") {
        return themes::color(h, key);
    }
    let Some(kernel) = tray::kernel() else { return };
    if key == "icons" {
        let old = kernel.lock().unwrap().active_layout().icons;
        if let Some(hex) = desk::pick_color(h, if old == "quiet" { "" } else { &old }) {
            tray::run(h, KernelCommand::Layout { action: LayoutAction::Set { layout: json!({ key: hex }) } });
        }
        return;
    }
    if let Some(key) = key.strip_prefix("page.") {
        let l = kernel.lock().unwrap().active_layout();
        if let Some(hex) = desk::pick_color(h, if key == "lyric_ink" { &l.lyric_ink } else { &l.lyric_back }) {
            tray::run(h, layout(json!({ key: hex })));
        }
        return;
    }
    let d = kernel.lock().unwrap().snapshot("Win32").desktop_lyric;
    let old = match key {
        "played" => d.played,
        "shadow" => d.shadow,
        "backdrop" => d.backdrop,
        _ => d.color,
    };
    if let Some(hex) = desk::pick_color(h, &old) {
        tray::run(h, desk::set(json!({ key: hex })));
    }
}

/// All fonts of this computer: those that came as files, those with Chinese characters, then the others.
pub(super) unsafe fn font(h: HWND, lyric: bool) {
    let Some((list, now)) = tray::kernel().map(|k| {
        let mut k = k.lock().unwrap();
        let snap = k.snapshot("Win32");
        (k.fonts(), if lyric { snap.desktop_lyric.font.clone() } else { snap.theme.font.clone() })
    }) else { return };
    let choose = |family: &str| if lyric { desk::set(json!({ "font": family })) } else { KernelCommand::Font { action: FontAction::Use { family: family.into() } } };
    let row = |f: &FontDto| tray::Item::Mark(f.name.clone(), f.family == now, HitAction::Run(choose(&f.family)));
    let (own, system): (Vec<_>, Vec<_>) = list().into_iter().partition(|f| !f.plugin.is_empty());
    let (chinese, other): (Vec<_>, Vec<_>) = system.into_iter().partition(|f| f.chinese);
    let mut items = vec![tray::Item::Mark("跟随主题".into(), now.is_empty(), HitAction::Run(choose(""))), tray::Item::Do("导入字体文件…".into(), HitAction::Later(PostAction::FontFile(lyric)))];
    if !own.is_empty() {
        items.push(tray::Item::Line);
        items.extend(own.iter().map(row));
    }
    items.push(tray::Item::Line);
    items.extend(chinese.iter().map(row));
    items.push(tray::Item::Sub("西文和其他字体".into(), other.iter().map(row).collect()));
    tray::choose(h, items);
}
pub(super) unsafe fn font_file(h: HWND, lyric: bool) {
    let Some(path) = pick_file_named(h, "导入字体文件", "字体文件 (*.ttf;*.otf;*.ttc)\0*.ttf;*.otf;*.ttc\0\0", false, "ttf", "") else { return };
    let own = || tray::kernel().map(|k| k.lock().unwrap().snapshot("Win32").appearance.fonts.clone()).unwrap_or_default();
    let before = own();
    tray::run(h, KernelCommand::Font { action: FontAction::Import { path, apply: !lyric } });
    if let Some(new) = own().iter().find(|f| lyric && !before.contains(f)) {
        tray::run(h, desk::set(json!({ "font": new.family })));
    }
}

#[test]
fn everything_is_where_the_shared_map_says() {
    let snap = KernelSnapshot::default();
    for (tab, name, groups) in TABS {
        let shown = match tab {
            "play" => play(&snap),
            "lyrics" => lyrics(&snap),
            "desktop" => desktop(&snap, None),
            "look" => look(&snap, 800),
            "download" => download(&snap),
            "keys" => shortcuts(&snap),
            "link" => link(&snap, None),
            _ => general(&snap),
        };
        let mut left = groups.iter();
        for group in shown.iter().filter(|g| !g.lines.is_empty()) {
            // A plugin that is off shows its own name, with the button that turns it on.
            assert!(left.any(|g| *g == group.title) || group.title == name, "{name}: {} is not there, or out of order", group.title);
        }
    }
}
