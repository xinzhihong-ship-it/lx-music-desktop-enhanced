//! What the plugins of the user add to the window and change in it. Every text that is drawn passes here,
//! so whatever is added to the player later can be changed as well; the lists the window is made of
//! (sidebar, settings, menus, bars) ask here before they are drawn.
use super::kit::*;
use super::*;
use lx_contract::ui::{fits, way, ActDto, BlockDto, ChangeDto, ControlDto, EntryDto, PageDto, UiAction, UiDto};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// What a click does.
#[derive(Clone, Default)]
pub(super) enum Goal {
    #[default]
    Nothing,
    Act(ActDto),
    /// A command of the player, and where in it the value goes.
    Set(Value, String),
    /// What the button did before.
    Same(Box<HitAction>),
}
#[derive(Clone)]
pub(super) enum Do {
    Act(Goal, Value),
    /// Asks for the value first.
    Ask(ControlDto, Goal),
    Songs { title: String, songs: Vec<Value>, index: Option<usize> },
    Tab(String),
    Back,
}
/// The songs or the list a menu is about.
#[derive(Clone, Default)]
pub(super) struct About {
    pub tracks: Vec<String>,
    pub list: String,
}
/// Everything the plugins want from one thing.
#[derive(Clone, Default)]
pub(super) struct Said {
    pub hide: bool,
    pub name: Option<String>,
    pub note: Option<String>,
    pub before: String,
    pub after: String,
    pub control: Option<ControlDto>,
    pub act: ActDto,
}
impl Said {
    fn goal(&self) -> Option<Do> {
        match &self.control {
            Some(c) if !c.act.is_empty() => Some(ask(c, Goal::Act(c.act.clone()))),
            _ if !self.act.is_empty() => Some(Do::Act(Goal::Act(self.act.clone()), Value::Null)),
            _ => None,
        }
    }
}
fn ask(c: &ControlDto, goal: Goal) -> Do {
    match c.kind.as_str() {
        "button" => Do::Act(goal, Value::Null),
        "switch" => Do::Act(goal, json!(!truth(&c.value))),
        _ => Do::Ask(c.clone(), goal),
    }
}

#[derive(Default)]
struct Own {
    ui: UiDto,
    around: Vec<String>,
    /// Those of a menu that is open while the window is drawn below it.
    aside: Vec<String>,
    /// Texts whose click is another one now, and those that are gone.
    clicks: Vec<(RECT, Option<Do>)>,
    /// Those with a slider on this picture.
    sliders: Vec<(ControlDto, Goal)>,
    args: Value,
    trail: Vec<(String, Value)>,
    looked: Option<Instant>,
    go: Option<u64>,
    /// When the user last pressed something of a plugin.
    pressed: Option<Instant>,
    about: About,
}
thread_local! {
    static OWN: RefCell<Own> = RefCell::default();
    static CHANGES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn with<T>(f: impl FnOnce(&mut Own) -> T) -> T {
    OWN.with(|o| f(&mut o.borrow_mut()))
}
/// Started with `--safe`: the window as it was made, to put a plugin right that spoils it.
fn safe() -> bool {
    static SAFE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::args().any(|a| a == "--safe"));
    *SAFE
}
fn truth(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty() && s != "false" && s != "0",
        Value::Number(n) => n.as_f64() != Some(0.),
        _ => false,
    }
}
fn shown(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

// ---- What is changed ----

fn page_names(page: &str) -> &'static [&'static str] {
    match page {
        "home" => &["主页"],
        "songlist" => &["歌单广场"],
        "charts" => &["排行榜"],
        "library" => &["歌单", "我的曲库"],
        "shelf" => &["我的曲库"],
        "search" => &["搜索"],
        "accounts" => &["平台音乐"],
        "downloads" => &["下载管理"],
        "effects" => &["音效"],
        "recognize" => &["听歌识曲"],
        "sync" => &["设备同步"],
        "sources" => &["音源"],
        "settings" => &["设置"],
        "lyrics" => &["歌词", "歌词页"],
        "plugins" => &["插件中心"],
        _ => &[],
    }
}
/// A new picture begins.
pub(super) fn begin(st: &mut UiState, snap: &KernelSnapshot) {
    let go = with(|o| {
        o.aside = std::mem::take(&mut o.around);
        o.clicks.clear();
        o.sliders.clear();
        if safe() {
            return None;
        }
        o.ui = snap.ui.clone();
        embedded::choose(snap);
        CHANGES.set(!o.ui.changes.is_empty());
        let first = o.go.is_none();
        if o.go.replace(o.ui.go) == Some(o.ui.go) || first {
            return None;
        }
        // Only somebody who just did something with a plugin is taken to its page.
        o.pressed.filter(|t| t.elapsed() < Duration::from_secs(20)).map(|_| o.ui.go_to.clone())
    });
    if let Some(to) = go.filter(|g| !g.page.is_empty()) {
        open(st, &to.page, to.args, false);
    }
    if st.page.starts_with("own:") {
        look(st, false);
    }
}
/// What is drawn until the guard goes stands in these.
pub(super) struct Inside(usize);
impl Drop for Inside {
    fn drop(&mut self) {
        with(|o| o.around.truncate(self.0));
    }
}
pub(super) fn inside(names: &[&str]) -> Inside {
    with(|o| {
        let before = o.around.len();
        o.around.extend(names.iter().map(|n| n.to_string()));
        Inside(before)
    })
}
pub(super) fn on_page(page: &str) -> Inside {
    let guard = inside(page_names(page));
    with(|o| o.around.push(page.into()));
    guard
}
/// A name without the marks the window puts around it.
fn bare(text: &str) -> &str {
    text.trim().trim_end_matches(['▾', '›', '…']).trim_end().trim_start_matches(['▶', '●', '✓', '+', '⏱']).trim()
}
fn wanted(changes: &[ChangeDto], around: &[String], text: &str) -> Option<Said> {
    let mut said: Option<Said> = None;
    let around: Vec<&str> = around.iter().map(String::as_str).collect();
    for c in changes.iter().filter(|c| c.means(text, &around) || c.means(bare(text), &around)) {
        let s = said.get_or_insert_default();
        s.hide |= c.hide;
        for (to, from) in [(&mut s.name, &c.name), (&mut s.note, &c.note)] {
            if from.is_some() {
                to.clone_from(from);
            }
        }
        for (to, from) in [(&mut s.before, &c.before), (&mut s.after, &c.after)] {
            if !from.is_empty() {
                to.clone_from(from);
            }
        }
        if let Some(control) = c.controls.first() {
            s.control = Some(control.clone());
        }
        if !c.act.is_empty() {
            s.act = c.act.clone();
        }
    }
    // The way to the plugins stays: there everything can be put right again.
    if text == "插件中心" {
        said.iter_mut().for_each(|s| s.hide = false);
    }
    said
}
/// What the plugins want from the thing with this name at the place that is being drawn.
pub(super) fn said(name: &str) -> Option<Said> {
    if !CHANGES.get() || name.is_empty() {
        return None;
    }
    OWN.with(|o| o.try_borrow().ok().and_then(|o| if o.around.iter().any(|a| a == "plugins") { None } else { wanted(&o.ui.changes, &o.around, name) }))
}
pub(super) fn hidden(name: &str) -> bool {
    said(name).is_some_and(|s| s.hide)
}
/// The new name of a text, with the marks of the old one.
pub(super) fn renamed(text: &str) -> Option<String> {
    let new = said(text)?.name?;
    let name = bare(text);
    Some(if name.is_empty() { new } else { text.replacen(name, &new, 1) })
}
/// A text is about to be drawn in `r`. False when it is not to be.
pub(super) fn drawn(r: &RECT, text: &str) -> bool {
    let Some(said) = said(text) else { return true };
    let goal = said.goal();
    if said.hide || goal.is_some() {
        with(|o| o.clicks.push((*r, if said.hide { None } else { goal })));
    }
    !said.hide
}
/// The picture is complete: what was pressed there before does what the plugins say.
pub(super) fn finish(hits: &mut Vec<HitBox>) {
    with(|o| o.around = std::mem::take(&mut o.aside));
    if !CHANGES.get() {
        return;
    }
    let (clicks, commands) = with(|o| (std::mem::take(&mut o.clicks), o.ui.changes.iter().filter(|c| c.what.starts_with("command:")).cloned().collect::<Vec<_>>()));
    for (r, new) in clicks {
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let size = |h: &HitBox| i64::from(h.rect.right - h.rect.left) * i64::from(h.rect.bottom - h.rect.top);
        let at = hits.iter().enumerate().filter(|(_, h)| pt_in(&h.rect, x, y)).min_by_key(|(_, h)| size(h)).map(|(i, _)| i);
        match (at, new) {
            (Some(at), Some(new)) => hits[at].action = later(new),
            (Some(at), None) => hits[at].action = HitAction::Nothing,
            (None, Some(new)) => hits.push(HitBox { rect: r, action: later(new) }),
            _ => {}
        }
    }
    if commands.is_empty() {
        return;
    }
    for hit in hits {
        let Some(name) = command(&hit.action).and_then(|c| c["cmd"].as_str().map(str::to_owned)) else { continue };
        for c in commands.iter().filter(|c| c.means_command(&name)) {
            if c.hide {
                hit.action = HitAction::Nothing;
            } else if !c.act.is_empty() {
                hit.action = later(Do::Act(Goal::Act(c.act.clone()), Value::Null));
            }
        }
    }
}
pub(super) fn later(what: Do) -> HitAction {
    HitAction::Later(PostAction::Own(Box::new(what)))
}
/// The command behind a click, as plugins write it.
fn command(action: &HitAction) -> Option<Value> {
    let cmd = match action {
        HitAction::Run(cmd) | HitAction::RunOn(cmd, _) | HitAction::PickCategory(cmd) => return serde_json::to_value(cmd).ok(),
        HitAction::TogglePlay => KernelCommand::TogglePlay,
        HitAction::PrevTrack => KernelCommand::PrevTrack,
        HitAction::NextTrack => KernelCommand::NextTrack,
        HitAction::ToggleLyricTrans => KernelCommand::ToggleLyricTranslation,
        HitAction::ToggleLyricRoman => KernelCommand::ToggleLyricRoman,
        HitAction::ToggleDesktopLyrics => KernelCommand::ToggleDesktopLyrics,
        HitAction::TogglePlugin(id) => KernelCommand::TogglePlugin { plugin_id: id.clone() },
        HitAction::ToggleLike(id) => KernelCommand::ToggleLike { track_id: id.clone() },
        HitAction::PlayTrack(id) => KernelCommand::PlayTrack { track_id: id.clone() },
        HitAction::SetAutoSkipOnError(enabled) => KernelCommand::SetAutoSkipOnError { enabled: *enabled },
        HitAction::SetStartupAutoPlay(enabled) => KernelCommand::SetStartupAutoPlay { enabled: *enabled },
        HitAction::SetSpeed(speed_percent) => KernelCommand::SetSpeed { speed_percent: *speed_percent },
        HitAction::SetPlaybackMode(index) => KernelCommand::SetPlaybackMode { index: *index },
        HitAction::SetPreferredQuality(quality) => KernelCommand::SetPreferredQuality { quality: quality.clone() },
        HitAction::FontSize(n) => build_layout_cmd(|p| p.font_size = Some(*n)),
        _ => return None,
    };
    serde_json::to_value(cmd).ok()
}
/// Where two commands of the same kind differ.
fn difference(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.iter().find_map(|(k, v)| difference(v, y.get(k)?, &format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")))),
        _ if a != b => Some(at.into()),
        _ => None,
    }
}
fn flag(v: &Value, at: &str) -> Option<String> {
    match v {
        Value::Bool(_) => Some(at.into()),
        Value::Object(all) => all.iter().find_map(|(k, v)| flag(v, &format!("{at}/{k}"))),
        _ => None,
    }
}
/// How a control of the player is set: found by looking at what its choices do. And what it is at now.
pub(super) fn setter(choices: &[(bool, HitAction)]) -> Option<(Goal, Value)> {
    let all: Vec<(bool, Value)> = choices.iter().filter_map(|(on, a)| Some((*on, command(a)?))).collect();
    let (_, first) = all.first()?;
    if let [(on, cmd)] = all.as_slice() {
        return Some((Goal::Set(cmd.clone(), flag(cmd, "")?), json!(on)));
    }
    let at = all.iter().skip(1).find_map(|(_, c)| difference(first, c, ""))?;
    let now = all.iter().find(|c| c.0).and_then(|c| c.1.pointer(&at).cloned()).unwrap_or_default();
    Some((Goal::Set(first.clone(), at), now))
}
/// The value as the command wants it.
fn put(cmd: &Value, at: &str, value: &Value) -> Value {
    let mut cmd = cmd.clone();
    if let Some(place) = cmd.pointer_mut(at) {
        let text = shown(value);
        *place = match place {
            Value::Bool(_) => json!(truth(value)),
            Value::Number(_) => text.trim().parse::<i64>().map(|n| json!(n)).or_else(|_| text.trim().parse::<f64>().map(|n| json!(n))).unwrap_or_else(|_| value.clone()),
            Value::String(_) => json!(text),
            _ => value.clone(),
        };
    }
    cmd
}

/// Puts what stands in a list where the plugins want it.
pub(super) fn arrange<T>(all: &mut Vec<T>, name: impl Fn(&T) -> String) {
    if !CHANGES.get() {
        return;
    }
    all.retain(|item| !hidden(&name(item)));
    for i in 0..all.len() {
        let Some(said) = said(&name(&all[i])) else { continue };
        let (next, before) = if said.before.is_empty() { (&said.after, false) } else { (&said.before, true) };
        if next.is_empty() {
            continue;
        }
        let me = name(&all[i]);
        let item = all.remove(i);
        match all.iter().position(|x| fits(next, &name(x))) {
            Some(at) => all.insert(if before { at } else { at + 1 }, item),
            None => all.insert(i, item),
        }
        debug_assert!(all.iter().any(|x| name(x) == me));
    }
}
/// The place of a new entry in a list: beside the neighbour it names, or at the end.
fn place<T>(e: &EntryDto, all: &[T], name: impl Fn(&T) -> String) -> usize {
    let (next, before) = if e.before.is_empty() { (&e.after, false) } else { (&e.before, true) };
    all.iter().position(|x| !next.is_empty() && fits(next, &name(x))).map_or(all.len(), |at| if before { at } else { at + 1 })
}

// ---- What is new ----

fn place_of(at: &str) -> Option<&'static str> {
    [("side", &["侧栏", "侧边栏"][..]), ("foot", &["左下角", "侧栏底部"]), ("bar", &["播放栏"]), ("lyrics", &["歌词", "歌词页"]), ("home", &["主页"]), ("song", &["歌曲菜单"]), ("list", &["歌单菜单"])]
        .into_iter()
        .find(|(id, names)| at == *id || names.contains(&at))
        .map(|p| p.0)
}
fn entries(place: &str) -> Vec<EntryDto> {
    with(|o| o.ui.entries.iter().filter(|e| place_of(&e.at) == Some(place)).cloned().collect())
}
fn does(b: &BlockDto) -> Do {
    match b.controls.first() {
        Some(c) if b.act.is_empty() => ask(c, Goal::Act(c.act.clone())),
        _ => Do::Act(Goal::Act(b.act.clone()), Value::Null),
    }
}

/// One line of the sidebar.
#[derive(Clone)]
pub(super) struct Nav {
    pub id: String,
    pub label: String,
    pub badge: String,
    pub visible: bool,
    pub icon: Picture,
    pub action: HitAction,
    pub on: bool,
}
#[derive(Clone)]
pub(super) enum Picture {
    Own(String),
    Usual(AppleIcon),
}
impl Picture {
    pub unsafe fn draw(&self, dc: HDC, g: *mut GpGraphics, font: HFONT, x: i32, y: i32, size: i32, color: u32) {
        match self {
            _ if g.is_null() => {}
            Picture::Usual(icon) => draw_apple_icon(g, x as f32, y as f32, size as f32, *icon, color),
            Picture::Own(name) => sign(dc, g, font, name, rc(x - size * 2 / 3, y - size * 2 / 3, size * 4 / 3, size * 4 / 3), color),
        }
    }
}
/// A picture by the name of a menu entry, by its SVG path, or a letter.
unsafe fn sign(dc: HDC, g: *mut GpGraphics, font: HFONT, name: &str, r: RECT, color: u32) {
    let size = (r.right - r.left) as f32;
    let path = name.len() > 5 && name.starts_with(['M', 'm']) && name.chars().all(|c| c.is_ascii_digit() || " ,.-MLHVCSQTAZmlhvcsqtaz".contains(c));
    let known = if path { Some(format!("<path d=\"{name}\"/>")) } else { popup::icon(name).map(str::to_owned) };
    match known {
        Some(svg) => popup::draw_svg(g, &svg, r.left as f32, r.top as f32, size, color),
        None => {
            let letter: String = if name.is_empty() { "•".into() } else { name.chars().take(2).collect() };
            draw_plain(dc, font, RECT { left: r.left - 6, right: r.right + 6, ..r }, &letter, ((color >> 16) & 0xFF) | (color & 0xFF00) | ((color & 0xFF) << 16), CENTER);
        }
    }
}
/// The sidebar or its foot, with what the plugins have to say about it.
pub(super) fn nav(place_id: &str, mut all: Vec<Nav>, page: &str) -> Vec<Nav> {
    let _in = inside(if place_id == "foot" { &["左下角", "侧栏底部", "侧栏", "侧边栏"] } else { &["侧栏", "侧边栏"] });
    // The way to the plugins stays: there everything can be put right again.
    let stays = all.iter().find(|n| n.id == "plugins").cloned();
    arrange(&mut all, |n| n.label.clone());
    if let Some(stays) = stays.filter(|_| all.iter().all(|n| n.id != "plugins")) {
        all.insert(0, stays);
    }
    for e in entries(place_id) {
        let at = place(&e, &all, |n| n.label.clone());
        let on = !e.block.act.page.is_empty() && belongs(page, &e.block.act.page);
        all.insert(at, Nav { id: String::new(), label: e.block.name.clone(), badge: String::new(), visible: true, icon: Picture::Own(e.block.icon.clone()), action: later(does(&e.block)), on });
    }
    for n in &mut all {
        if let Some(said) = said(&n.label) {
            if let Some(goal) = said.goal() {
                n.action = later(goal);
            }
        }
    }
    all
}
fn belongs(page: &str, to: &str) -> bool {
    page.strip_prefix("own:").is_some_and(|id| id == to || with(|o| o.ui.pages.iter().any(|p| p.id == id && p.parent == to)))
}
/// Buttons of the plugins for the player bar or the lyrics page: name and what they do.
pub(super) fn buttons(place: &str) -> Vec<(String, HitAction)> {
    entries(place).iter().map(|e| (e.block.name.clone(), later(does(&e.block)))).collect()
}
/// The entries of a menu. `kind` is `song`, `list` or empty.
pub(super) fn menu_place(kind: &str) -> Inside {
    inside(match kind {
        "song" => &["菜单", "song", "歌曲菜单"][..],
        "list" => &["菜单", "list", "歌单菜单"],
        _ => &["菜单"],
    })
}
pub(super) fn menu(items: Vec<tray::Item>, kind: &str, about: About) -> Vec<tray::Item> {
    use tray::Item;
    fn name(item: &Item) -> String {
        match item {
            Item::Do(n, _) | Item::Mark(n, ..) | Item::Sub(n, _) => n.clone(),
            _ => String::new(),
        }
    }
    fn change(mut items: Vec<Item>) -> Vec<Item> {
        arrange(&mut items, name);
        for item in &mut items {
            let label = name(item);
            if let Some(goal) = said(&label).and_then(|s| s.goal()) {
                if let Item::Do(_, act) | Item::Mark(_, _, act) = item {
                    *act = later(goal);
                }
            }
            if let Item::Sub(_, inner) = item {
                let _in = inside(&[&label]);
                *inner = change(std::mem::take(inner));
            }
        }
        items
    }
    with(|o| o.about = about);
    let mut items = change(items);
    let mut first = true;
    for e in if kind.is_empty() { Vec::new() } else { entries(kind) } {
        let at = place(&e, &items, name);
        if at == items.len() && std::mem::take(&mut first) && !items.is_empty() {
            items.push(Item::Line);
        }
        let at = at + usize::from(at + 1 == items.len() && matches!(items.last(), Some(Item::Line)));
        items.insert(at.min(items.len()), Item::Do(e.block.name.clone(), later(does(&e.block))));
    }
    items
}
/// What the plugins put into the settings: into this group, after its line with this name, or `None` for a new group.
pub(super) fn settings(tab: &str, groups: &[(String, Vec<String>)]) -> Vec<(Option<(usize, usize)>, BlockDto)> {
    let all = with(|o| o.ui.entries.clone());
    let mut out = Vec::new();
    for e in all.iter().filter(|e| place_of(&e.at).is_none()) {
        let steps = way(&e.at);
        let Some((last, before)) = steps.split_last() else { continue };
        let here = |more: &[&str], steps: &[&str]| steps.iter().all(|s| ["设置", "settings", tab].iter().chain(more).any(|a| fits(s, a)));
        if !before.is_empty() {
            if let Some(g) = groups.iter().position(|(title, _)| fits(last, title) && here(&[], before)) {
                out.push((Some((g, place(e, &groups[g].1, Clone::clone))), e.block.clone()));
                continue;
            }
            if let Some((g, at)) = groups.iter().enumerate().find_map(|(g, (title, lines))| lines.iter().position(|l| fits(last, l) && here(&[title], before)).map(|at| (g, at + 1))) {
                out.push((Some((g, at)), e.block.clone()));
                continue;
            }
        }
        if here(&[], &steps) && steps.iter().any(|s| fits(s, tab)) {
            out.push((None, e.block.clone()));
        }
    }
    out
}

/// A name that lives as long as the program. There are only so many.
pub(super) fn keep(name: &str) -> &'static str {
    thread_local! { static KEPT: RefCell<std::collections::HashSet<&'static str>> = RefCell::default(); }
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.get(name).copied().unwrap_or_else(|| {
            let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
            k.insert(name);
            name
        })
    })
}

// ---- Pages ----

fn page_id(st: &UiState) -> String {
    st.page.strip_prefix("own:").unwrap_or_default().into()
}
/// Tells the plugin that somebody looks at its page.
fn look(st: &mut UiState, now: bool) {
    let page = page_id(st);
    let args = with(|o| {
        if !now && o.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) {
            return None;
        }
        o.looked = Some(Instant::now());
        // The window may have started on this page.
        if o.args.is_null() {
            o.args = json!({});
        }
        Some(o.args.clone())
    });
    if let Some(args) = args {
        let _ = st.kernel.lock().unwrap().execute(KernelCommand::Ui { action: UiAction::Look { page, args } });
    }
}
/// The timer of the window: a page that is looked at stays alive.
pub(super) fn tick(st: &mut UiState) {
    if st.page.starts_with("own:") {
        look(st, false);
    }
}
fn open(st: &mut UiState, id: &str, args: Value, beside: bool) {
    let old = st.page.clone();
    if let Some(page) = id.strip_prefix("lx:") {
        (st.page, st.scroll_y) = (page.into(), 0);
        return;
    }
    with(|o| {
        if beside {
        } else if old.starts_with("own:") && !o.ui.entries.iter().any(|e| e.block.act.page == id) {
            let args = std::mem::take(&mut o.args);
            o.trail.push((old, args));
        } else {
            o.trail.clear();
        }
        o.args = if args.is_null() { json!({}) } else { args };
    });
    (st.page, st.scroll_y) = (format!("own:{id}"), 0);
    st.popover = ActivePopover::None;
    look(st, true);
}
fn back(st: &mut UiState) {
    let (page, args) = with(|o| o.trail.pop()).unwrap_or(("home".into(), json!({})));
    with(|o| o.args = args);
    (st.page, st.scroll_y) = (page, 0);
    if st.page.starts_with("own:") {
        look(st, true);
    }
}

/// Pieces of a page from top to bottom.
enum Piece<'a> {
    Title(&'a BlockDto),
    Text(&'a str),
    Rule,
    Head(&'a BlockDto),
    Card(Vec<&'a BlockDto>),
    Buttons(&'a BlockDto),
    Progress(&'a BlockDto),
    Image(&'a BlockDto),
    Tiles(&'a BlockDto),
    Songs(&'a BlockDto),
    Html(&'a BlockDto),
}
fn pieces<'a>(all: &'a [BlockDto], out: &mut Vec<Piece<'a>>) {
    let mut fresh = true;
    for b in all {
        if b.kind == "row" {
            match out.last_mut() {
                Some(Piece::Card(rows)) if !fresh => rows.push(b),
                _ => out.push(Piece::Card(vec![b])),
            }
            fresh = false;
            continue;
        }
        fresh = true;
        out.push(match b.kind.as_str() {
            "title" => Piece::Title(b),
            "rule" => Piece::Rule,
            "group" => {
                out.push(Piece::Head(b));
                pieces(&b.items, out);
                continue;
            }
            "buttons" => Piece::Buttons(b),
            "progress" => Piece::Progress(b),
            "image" => Piece::Image(b),
            "tiles" => Piece::Tiles(b),
            "songs" => Piece::Songs(b),
            "html" | "video" => Piece::Html(b),
            _ => Piece::Text(&b.name),
        });
    }
}
pub(super) const ROW: i32 = 46;
pub(super) const NOTED: i32 = 60;
pub(super) fn row_height(b: &BlockDto) -> i32 {
    if b.note.is_empty() && b.cover.is_empty() { ROW } else { NOTED }
}
const SONG: i32 = 48;
unsafe fn lines_of(p: &Pane, text: &str) -> Vec<String> {
    let width = p.width() - p.px(8);
    text.lines().flat_map(|l| stage::wrap(l, width, |t| typography::width(p.dc, p.st.fonts[BODY], t)).into_iter().map(|r| l[r.from..r.to].to_owned()).collect::<Vec<_>>()).collect()
}
unsafe fn height(p: &Pane, piece: &Piece) -> i32 {
    match piece {
        Piece::Title(_) => p.px(40),
        Piece::Text(t) => p.px(24) * lines_of(p, t).len() as i32 + p.px(8),
        Piece::Rule => p.px(17),
        Piece::Head(_) => p.px(30),
        Piece::Card(rows) => rows.iter().map(|b| p.px(row_height(b))).sum::<i32>() + p.px(14),
        Piece::Buttons(_) => p.px(42),
        Piece::Progress(_) => p.px(42),
        Piece::Image(b) => if b.cover.is_empty() { 0 } else { p.px(220 + 14) },
        Piece::Tiles(b) => Grid::new(p, b.items.len()).height,
        Piece::Songs(b) => if b.songs.is_empty() { 0 } else { p.px(42 + SONG * b.songs.len() as i32 + 12) },
        // A video without a height of its own takes what the window has to give.
        Piece::Html(b) if b.kind == "video" && b.value <= 0. => (p.area.bottom - p.area.top - p.px(90)).clamp(p.px(240), p.px(900)) + p.px(14),
        Piece::Html(b) => p.px(if b.value > 0. { (b.value as i32).clamp(40, 4096) } else { 320 }) + p.px(14),
    }
}
unsafe fn draw(p: &mut Pane, piece: &Piece, y: i32) {
    let th = p.th;
    let a = rc(p.area.left, y, p.width(), height(p, piece));
    if let Piece::Html(b) = piece {
        let rect = RECT { top: a.top.max(p.area.top), bottom: (a.bottom - p.px(14)).min(p.area.bottom), ..a };
        // As long as the plugin has not answered this is an old drawing.
        let old = b.kind == "video" && with(|o| o.ui.pages.iter().any(|q| p.st.page.strip_prefix("own:") == Some(q.id.as_str()) && q.args == o.args && q.loading));
        let failed = embedded::place(&p.st.page, b, rect, p.st.popover != ActivePopover::None, old);
        if rect.bottom > rect.top {
            let missing = failed && !embedded::runtime();
            let note = if missing { "这台电脑没有 WebView2，网页和视频要用它显示。安装好后会自动继续" } else if failed { "网页组件没有启动成功" } else { "正在准备画面…" };
            p.text(SMALL, if failed { RECT { bottom: rect.top + p.px(28), ..rect } } else { rect }, note, &th.text_secondary, LEFT);
            if failed && rect.bottom - rect.top > p.px(70) {
                let mut x = rect.left;
                let get = missing.then(|| ("下载 WebView2", Tone::Primary, HitAction::OpenWebUrl("https://go.microsoft.com/fwlink/p/?LinkId=2124703".into())));
                for (label, tone, act) in get.into_iter().chain([("重试", Tone::Plain, HitAction::Later(PostAction::WebViewAgain))]) {
                    let w = p.chip_width(label) + p.px(8);
                    p.button(rc(x, rect.top + p.px(34), w, p.px(28)), label, tone, Some(act));
                    x += w + p.px(8);
                }
            }
        }
        return;
    }
    if !p.visible(&a) {
        return;
    }
    match piece {
        Piece::Title(b) => {
            let r = rc(a.left, y + p.px(4), p.width(), p.px(30));
            p.plain(HEADING, r, &b.name, &th.text_primary, LEFT);
            let used = typography::width(p.dc, p.st.fonts[HEADING], &b.name) + p.px(12);
            p.plain(CAPTION, RECT { left: r.left + used, ..r }, &b.note, &th.text_muted, LEFT);
        }
        Piece::Text(t) => {
            for (i, line) in lines_of(p, t).iter().enumerate() {
                p.plain(BODY, rc(a.left, y + p.px(24) * i as i32, p.width(), p.px(24)), line, &th.text_primary, LEFT);
            }
        }
        Piece::Rule => {
            let line = p.hairline();
            p.fill(rc(a.left, y + p.px(8), p.width(), 1), 0, Some(line), None);
        }
        Piece::Head(b) => {
            let r = rc(a.left, y, p.width(), p.px(24));
            p.plain(SMALL, r, &b.name, &th.text_secondary, LEFT);
            let used = typography::width(p.dc, p.st.fonts[SMALL], &b.name) + p.px(10);
            p.plain(CAPTION, RECT { left: r.left + used, ..r }, &b.note, &th.text_muted, LEFT);
        }
        Piece::Card(rows) => {
            let card = rc(a.left, y, p.width(), a.bottom - a.top - p.px(14));
            p.card(card);
            let mut top = y;
            for (i, b) in rows.iter().enumerate() {
                let r = rc(a.left, top, p.width(), p.px(row_height(b)));
                if i > 0 {
                    let line = p.hairline();
                    p.fill(rc(r.left + p.px(16), r.top, r.right - r.left - p.px(16), 1), 0, Some(line), None);
                }
                if p.visible(&r) {
                    row(p, r, b);
                }
                top = r.bottom;
            }
        }
        Piece::Buttons(b) => {
            let mut x = a.left;
            for c in &b.controls {
                let w = p.chip_width(&c.label) + p.px(8);
                p.button(rc(x, y, w, p.px(28)), &c.label, Tone::Plain, (!c.off).then(|| later(ask(c, Goal::Act(c.act.clone())))));
                x += w + p.px(8);
            }
        }
        Piece::Progress(b) => {
            let r = rc(a.left, y, p.width(), p.px(22));
            p.plain(SMALL, r, &b.name, &th.text_primary, LEFT);
            p.plain(CAPTION, r, &b.note, &th.text_muted, RIGHT);
            let bar = rc(a.left, y + p.px(26), p.width(), p.px(5));
            let line = p.hairline();
            p.fill(bar, 2, Some(line), None);
            let done = ((bar.right - bar.left) as f64 * b.value.clamp(0., 1.)) as i32;
            if done > 0 {
                p.fill(RECT { right: bar.left + done, ..bar }, 2, Some(argb(&th.accent, 255)), None);
            }
        }
        Piece::Image(b) => {
            let side = p.px(220);
            p.art(rc(a.left, y, side, side), &b.cover, 0, 10);
            if !b.act.is_empty() {
                p.hit(rc(a.left, y, side, side), later(does(b)));
            }
        }
        Piece::Tiles(b) => {
            let grid = Grid::new(p, b.items.len());
            for (i, t) in b.items.iter().enumerate() {
                let r = grid.cell(p, y, i);
                p.tile(r, &t.cover, i, &t.name, &t.note, later(does(t)));
            }
        }
        Piece::Songs(b) => {
            let songs = |index| later(Do::Songs { title: b.name.clone(), songs: b.songs.clone(), index });
            let w = p.chip_width("播放全部") + p.px(8);
            p.button(rc(a.left, y, w, p.px(28)), "播放全部", Tone::Primary, Some(songs(Some(0))));
            let more = p.chip_width("在曲库中打开") + p.px(8);
            p.button(rc(a.left + w + p.px(8), y, more, p.px(28)), "在曲库中打开", Tone::Plain, Some(songs(None)));
            for (i, song) in b.songs.iter().enumerate() {
                let r = rc(a.left, y + p.px(42 + SONG * i as i32), p.width(), p.px(SONG));
                if !p.visible(&r) {
                    continue;
                }
                if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
                    let fill = p.tint(false);
                    p.fill(r, 12, Some(fill), None);
                }
                let of = |key: &str| song[key].as_str().unwrap_or_default().to_owned();
                p.art(rc(r.left + p.px(6), r.top + p.px(5), p.px(38), p.px(38)), &of("cover"), i, 6);
                let half = (p.width() - p.px(130)) / 2;
                let left = r.left + p.px(56);
                p.plain(BODY, rc(left, r.top + p.px(4), half, p.px(22)), &of("name"), &th.text_primary, LEFT);
                p.plain(CAPTION, rc(left, r.top + p.px(25), half, p.px(18)), &of("singer"), &th.text_muted, LEFT);
                p.plain(CAPTION, rc(left + half + p.px(8), r.top, half - p.px(8), p.px(SONG)), &of("album"), &th.text_muted, LEFT);
                if let Some(sec) = song["duration"].as_f64().filter(|n| *n > 0.) {
                    p.plain(CAPTION, rc(r.right - p.px(70), r.top, p.px(60), p.px(SONG)), &format!("{:02}:{:02}", sec as u64 / 60, sec as u64 % 60), &th.text_muted, RIGHT);
                }
                p.hit(r, songs(Some(i)));
            }
        }
        Piece::Html(_) => unreachable!(),
    }
}
/// One line with a name and its controls at the right, for pages and for the settings.
pub(super) unsafe fn row(p: &mut Pane, r: RECT, b: &BlockDto) {
    let th = p.th;
    let mid = (r.top + r.bottom) / 2;
    let mut left = r.left + p.px(16);
    if !b.act.is_empty() {
        if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
            let fill = p.tint(false);
            p.fill(r, 16, Some(fill), None);
        }
        p.hit(r, later(does(b)));
    }
    if !b.cover.is_empty() {
        let side = p.px(40);
        p.art(rc(left, mid - side / 2, side, side), &b.cover, 0, 6);
        left += side + p.px(12);
    } else if !b.icon.is_empty() && !p.g.is_null() {
        let side = p.px(18);
        sign(p.dc, p.g, p.st.fonts[CAPTION], &b.icon, rc(left, mid - side / 2, side, side), argb(&th.accent, 255));
        left += side + p.px(10);
    }
    let mut edge = r.right - p.px(16);
    if !b.act.is_empty() {
        p.plain(BODY, rc(edge - p.px(14), r.top, p.px(14), r.bottom - r.top), "›", &th.text_muted, RIGHT);
        edge -= p.px(20);
    }
    for c in b.controls.iter().rev() {
        edge = control(p, edge, mid, c, &Goal::Act(c.act.clone())) - p.px(8);
    }
    let text = RECT { left, right: edge - p.px(8), ..r };
    if b.note.is_empty() {
        p.plain(BODY, text, &b.name, &th.text_primary, LEFT);
    } else {
        p.plain(BODY, RECT { top: mid - p.px(21), bottom: mid + p.px(1), ..text }, &b.name, &th.text_primary, LEFT);
        p.plain(CAPTION, RECT { top: mid + p.px(2), bottom: mid + p.px(20), ..text }, &b.note, &th.text_muted, LEFT);
    }
}
/// Draws a control that ends at `right`. Gives where it begins.
pub(super) unsafe fn control(p: &mut Pane, right: i32, mid: i32, c: &ControlDto, goal: &Goal) -> i32 {
    let th = p.th;
    let act = (!c.off).then(|| later(ask(c, goal.clone())));
    let color = if c.off { &th.text_muted } else { &th.text_primary };
    match c.kind.as_str() {
        "switch" => {
            let x = right - p.px(38);
            p.switch(x, mid - p.px(11), truth(&c.value), act.unwrap_or(HitAction::Nothing));
            x
        }
        "slider" => {
            let number = rc(right - p.px(64), mid - p.px(14), p.px(64), p.px(28));
            let span = (c.high - c.low).max(f64::MIN_POSITIVE);
            let index = with(|o| {
                o.sliders.push((c.clone(), goal.clone()));
                o.sliders.len() - 1
            });
            let kind = slide::Slide::Own(index);
            let now = p.st.drag.filter(|d| d.kind == kind).map_or(((shown(&c.value).parse::<f64>().unwrap_or(c.low) - c.low) / span) as f32, |d| d.ratio).clamp(0., 1.);
            p.plain(SMALL, number, &format!("{}{}", shown(&slid(c, now)), c.unit), &th.text_primary, RIGHT);
            let w = p.px(200);
            let x = number.left - p.px(10) - w;
            p.slider(rc(x, mid - p.px(14), w, p.px(28)), now, 0., kind);
            x
        }
        "color" => {
            let hex = shown(&c.value);
            let good = hex.len() == 7 && hex.starts_with('#') && hex[1..].bytes().all(|b| b.is_ascii_hexdigit());
            let r = rc(right - p.px(40), mid - p.px(13), p.px(40), p.px(26));
            let line = p.hairline();
            p.fill(r, 99, Some(argb(if good { &hex } else { "#808080" }, 255)), Some(line));
            p.hit(r, act.unwrap_or(HitAction::Nothing));
            r.left
        }
        "button" => {
            let w = p.chip_width(&c.label);
            p.button(rc(right - w, mid - p.px(14), w, p.px(28)), &c.label, Tone::Plain, act);
            right - w
        }
        kind => {
            let now = shown(&c.value);
            let choice = kind == "choice";
            let label = if choice {
                c.options.iter().find(|(v, _)| *v == now).map_or_else(|| language::say("未选择").into_owned(), |o| o.1.clone())
            } else if now.is_empty() {
                c.hint.clone()
            } else {
                format!("{now}{}", c.unit)
            };
            let w = (typography::width(p.dc, p.st.fonts[SMALL], &label) + p.px(50)).clamp(p.px(if choice { 90 } else { 160 }), p.px(300));
            let r = rc(right - w, mid - p.px(14), w, p.px(28));
            if choice {
                p.select(r, &label, false, color);
            } else {
                let fill = p.tint(p.over(&r));
                p.fill(r, 99, Some(fill), None);
                p.plain(SMALL, RECT { left: r.left + p.px(14), right: r.right - p.px(12), ..r }, &label, if now.is_empty() { &th.text_muted } else { color }, LEFT);
            }
            p.hit(r, act.unwrap_or(HitAction::Nothing));
            r.left
        }
    }
}
/// The value of a slider at a place.
fn slid(c: &ControlDto, ratio: f32) -> Value {
    let step = if c.step > 0. { c.step } else { 1. };
    let n = c.low + (((c.high - c.low) * f64::from(ratio)) / step).round() * step;
    let n = (n.clamp(c.low, c.high.max(c.low)) * 1e6).round() / 1e6;
    if n.fract() == 0. { json!(n as i64) } else { json!(n) }
}
/// What letting go of a slider gives.
pub(super) fn slide_command(index: usize, ratio: f32) -> Option<KernelCommand> {
    let (c, goal) = with(|o| {
        o.pressed = Some(Instant::now());
        o.sliders.get(index).cloned()
    })?;
    let value = slid(&c, ratio);
    match goal {
        Goal::Act(a) if !a.run.is_empty() => Some(KernelCommand::Ui { action: UiAction::Press { run: a.run, value, tracks: Vec::new(), list: String::new() } }),
        Goal::Set(cmd, at) => serde_json::from_value(put(&cmd, &at, &value)).ok(),
        _ => None,
    }
}

pub(super) unsafe fn render(mut p: Pane, _snap: &KernelSnapshot) {
    let id = page_id(p.st);
    let (page, trail, entry) = with(|o| {
        let page = o.ui.pages.iter().find(|q| q.id == id && q.args == o.args).cloned();
        let entry = o.ui.entries.iter().find(|e| e.block.act.page == id).map(|e| e.block.name.clone());
        (page, !o.trail.is_empty(), entry)
    });
    let waits = page.is_none();
    let page = page.unwrap_or(PageDto { name: entry.unwrap_or_default(), loading: true, ..Default::default() });
    if trail {
        let w = p.chip_width("‹ 返回");
        let r = rc(p.area.left, p.area.top + p.px(3), w, p.px(28));
        p.button(r, "‹ 返回", Tone::Plain, Some(later(Do::Back)));
        let a = p.area;
        p.area.left += w + p.px(12);
        p.header(&page.name, &page.note);
        p.area.left = a.left;
    } else {
        p.header(&page.name, &page.note);
    }
    if page.tabs.len() > 1 {
        let first = page.tabs[0].0.clone();
        let tabs: Vec<_> = page.tabs.iter().map(|(t, name)| (name.clone(), *t == page.id || *t == first && page.parent.is_empty(), later(Do::Tab(t.clone())))).collect();
        let (x, y) = (p.area.left, p.area.top);
        p.segments(x, y, &tabs);
        p.area.top += p.px(44);
    }
    let th = p.th;
    let waiting = waits || page.loading && page.blocks.is_empty();
    for (text, on) in [(page.error.as_str(), !page.error.is_empty()), ("正在加载…", waiting && page.error.is_empty())] {
        if on {
            let r = rc(p.area.left, p.area.top, p.width(), p.px(30));
            p.text(SMALL, r, text, &th.text_secondary, LEFT);
            p.area.top += p.px(36);
        }
    }
    let mut all = Vec::new();
    pieces(&page.blocks, &mut all);
    let total: i32 = all.iter().map(|x| height(&p, x)).sum();
    let mut y = p.scroll(total + p.px(12));
    for piece in &all {
        draw(&mut p, piece, y);
        y += height(&p, piece);
    }
    p.end_scroll();
}
/// Blocks the plugins put on a page of the player: a strip at its foot, so that the page scrolls above it.
/// Takes the room from `area`.
pub(super) unsafe fn strip(dc: HDC, g: *mut GpGraphics, st: &mut UiState, snap: &KernelSnapshot, area: &mut RECT) {
    let page = st.page.clone();
    if matches!(page.as_str(), "settings" | "plugins" | "lyrics") || page.starts_with("own:") {
        return;
    }
    let blocks: Vec<BlockDto> = with(|o| {
        let here = |e: &EntryDto| match place_of(&e.at) {
            Some("home") => page == "home",
            Some(_) => false,
            None => way(&e.at).iter().all(|s| page_names(&page).iter().any(|n| fits(s, n)) || *s == page),
        };
        o.ui.entries.iter().filter(|e| here(e)).map(|e| e.block.clone()).collect()
    });
    if blocks.is_empty() {
        return;
    }
    let mut p = Pane::new(dc, g, st, snap, *area);
    let mut all = Vec::new();
    pieces(&blocks, &mut all);
    let total: i32 = all.iter().map(|x| height(&p, x)).sum::<i32>().min(p.px(260));
    let mut y = area.bottom - total;
    p.area.top = y;
    area.bottom = y - p.px(6);
    p.clip_to(RECT { top: y, bottom: y + total, ..*area });
    for piece in &all {
        draw(&mut p, piece, y);
        y += height(&p, piece);
    }
    p.end_scroll();
}

// ---- Doing it ----

fn state<T>(f: impl FnOnce(&mut UiState) -> T) -> Option<T> {
    STATE.with(|c| c.try_borrow_mut().ok()?.as_mut().map(f))
}
pub(super) unsafe fn run(h: HWND, what: Do) {
    let about = with(|o| {
        o.pressed = Some(Instant::now());
        std::mem::take(&mut o.about)
    });
    match what {
        Do::Act(goal, value) => reach(h, goal, value, about),
        Do::Ask(c, goal) => {
            let now = shown(&c.value);
            match c.kind.as_str() {
                "choice" => {
                    let items = c.options.iter().map(|(v, name)| tray::Item::Mark(name.clone(), *v == now, later(Do::Act(goal.clone(), json!(v))))).collect();
                    let mut actions = Vec::new();
                    // Not through `tray::choose`, which would ask the plugins about their own menu.
                    let rows = tray::rows(items, &mut actions);
                    let id = popup::show(h, rows);
                    if let Some(HitAction::Later(PostAction::Own(next))) = id.checked_sub(1).and_then(|i| actions.into_iter().nth(i)) {
                        run(h, *next);
                    }
                }
                "color" => {
                    if let Some(hex) = desk::pick_color(h, &now) {
                        reach(h, goal, json!(hex), about);
                    }
                }
                _ => {
                    let number = c.number || c.kind == "slider";
                    let check = |all: &[String]| if number && all[0].trim().parse::<f64>().is_err() { Err("请输入数字".to_string()) } else { Result::Ok(()) };
                    let title = if c.label.is_empty() { "填写" } else { &c.label };
                    if let Some(text) = form::show(h, title, &c.hint, "确定", vec![form::Field::new("", now, form::Kind::Text)], &check).and_then(|mut v| v.pop()) {
                        let value = if number { text.trim().parse::<f64>().map_or(json!(text), |n| json!(n)) } else { json!(text) };
                        reach(h, goal, value, about);
                    }
                }
            }
        }
        Do::Songs { title, songs, index } => {
            let page = state(|st| page_id(st)).unwrap_or_default();
            let title = if title.is_empty() { with(|o| o.ui.pages.iter().find(|p| p.id == page).map(|p| p.name.clone())).unwrap_or_else(|| "歌曲".into()) } else { title };
            tray::run(h, KernelCommand::Ui { action: UiAction::Songs { title, songs, index } });
            if index.is_none() {
                state(|st| (st.page, st.scroll_y) = ("library".into(), 0));
            }
        }
        Do::Tab(id) => {
            let args = with(|o| o.args.clone());
            state(|st| open(st, &id, args, true));
        }
        Do::Back => {
            state(back);
        }
    }
    InvalidateRect(h, null(), 0);
}
unsafe fn reach(h: HWND, goal: Goal, value: Value, about: About) {
    match goal {
        Goal::Nothing => {}
        Goal::Same(action) => tray::act(h, *action),
        Goal::Set(cmd, at) => match serde_json::from_value(put(&cmd, &at, &value)) {
            Result::Ok(cmd) => tray::run(h, cmd),
            Err(e) => {
                if let Some(k) = tray::kernel() {
                    k.lock().unwrap().set_notice(format!("这个值不能用：{e}"));
                }
            }
        },
        Goal::Act(a) if !a.url.is_empty() => run_post_action(h, PostAction::OpenUrl(a.url)),
        Goal::Act(a) if !a.page.is_empty() => _ = state(|st| open(st, &a.page, a.args, false)),
        Goal::Act(a) if !a.run.is_empty() => tray::run(h, KernelCommand::Ui { action: UiAction::Press { run: a.run, value, tracks: about.tracks, list: about.list } }),
        Goal::Act(_) => {}
    }
}

#[test]
fn changes_find_their_things() {
    let change = |v: Value| serde_json::from_value::<ChangeDto>(v).unwrap();
    let all = [change(json!({ "what": "歌词 › 时间", "name": "调时间" })), change(json!({ "what": "播放模式", "hide": true })), change(json!({ "what": "列表循环", "name": "一直放" }))];
    let around = ["歌词".to_string()];
    assert_eq!(wanted(&all, &around, "时间").unwrap().name.as_deref(), Some("调时间"));
    assert!(wanted(&all, &[], "时间").is_none() && wanted(&all, &[], "播放模式").unwrap().hide);
    assert!(wanted(&all, &[], "列表循环 ▾").is_some());
    let set = |n: u16| HitAction::Run(tray::options(json!({ "lyric_size": n })));
    let Some((Goal::Set(cmd, at), now)) = setter(&[(false, set(85)), (true, set(100))]) else { panic!() };
    assert_eq!((at.as_str(), now), ("/action/settings/lyric_size", json!(100)));
    assert_eq!(put(&cmd, &at, &json!("140"))["action"]["settings"]["lyric_size"], json!(140));
    let Some((Goal::Set(cmd, at), now)) = setter(&[(true, HitAction::SetAutoSkipOnError(false))]) else { panic!() };
    assert_eq!((put(&cmd, &at, &json!("true"))["enabled"].clone(), now), (json!(true), json!(true)));
    assert_eq!(slid(&ControlDto { low: 0., high: 1., step: 0.1, ..Default::default() }, 0.33), json!(0.3));
}
