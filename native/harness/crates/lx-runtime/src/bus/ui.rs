//! What plugins add to the interface: entries and changes, looks, and pages, which are asked for while
//! somebody looks at them. Kept as the plugins sent it; whoever shows it gives it a form.
use super::{ask, change, takes, PATIENCE, STARTING};
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// What one plugin has in the interface.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub plugin: String,
    pub entries: Value,
    pub changes: Value,
    pub style: String,
    /// `html` and `height` of its controls for videos.
    pub player: Value,
}
#[derive(Clone, Debug)]
pub struct Page {
    pub id: String,
    pub args: Value,
    /// Name, note and blocks.
    pub data: Value,
    pub error: String,
    pub loading: bool,
    // Private to the host. Page JSON cannot grant itself native capabilities.
    by_owner: bool,
    looked: Instant,
    asked: Instant,
    /// It has changed since it was asked for.
    pub old: bool,
}
#[derive(Default)]
struct Shown {
    parts: Vec<Part>,
    pages: Vec<Page>,
    /// How often a plugin wanted to show a page, and which.
    go: (u64, Value),
}
static SHOWN: Mutex<Shown> = Mutex::new(Shown { parts: Vec::new(), pages: Vec::new(), go: (0, Value::Null) });
const PAGES: usize = 12;
/// So long after the last word somebody still looks at a page.
const WATCHED: Duration = Duration::from_secs(12);

fn shown() -> MutexGuard<'static, Shown> {
    SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}
/// Everything this plugin has in the interface from now on.
pub fn set(part: Part) {
    let mut s = shown();
    if s.parts.contains(&part) {
        return;
    }
    s.parts.retain(|p| p.plugin != part.plugin);
    s.parts.push(part);
    s.parts.sort_by(|a, b| a.plugin.cmp(&b.plugin));
    drop(s);
    change(|_| ());
}
/// A plugin has stopped. Its pages say so when somebody looks again.
pub(super) fn withdraw(plugin: &str) -> bool {
    let mut s = shown();
    let count = s.parts.len() + s.pages.len();
    s.parts.retain(|p| p.plugin != plugin);
    s.pages.retain(|p| owner(&p.id) != plugin);
    count != s.parts.len() + s.pages.len()
}
/// Looks may not load anything: an address in them would tell somebody else what the user does.
pub fn plain_style(css: &str) -> std::result::Result<(), String> {
    if css.len() > 200_000 {
        return Err("样式太长".into());
    }
    // An escape can hide any of the words below. In a text such as an arrow the sign itself does as well.
    if css.contains('\\') {
        return Err("样式里不能用反斜杠，请直接写字符".into());
    }
    let mut left = css.to_ascii_lowercase();
    while let (Some(from), Some(to)) = (left.find("/*"), left.find("*/")) {
        if to < from { break }
        left.replace_range(from..to + 2, "");
    }
    let address = left.split("url(").skip(1).any(|part| !part.trim_start_matches([' ', '\'', '"', '\n', '\t', '\r']).starts_with("data:"));
    if address || ["@import", "image-set", "image(", "src(", "</"].iter().any(|word| left.contains(word)) {
        return Err("样式里不能加载其他地址的内容，图片请用 data:".into());
    }
    Ok(())
}
#[test]
fn looks_load_nothing() {
    for fine in ["", ".a { color: red }", "/* url(x) */ b { background: url( 'data:image/png;base64,AA') }"] {
        assert!(plain_style(fine).is_ok(), "{fine}");
    }
    for bad in ["@import 'x'", "a { background: URL(https://x) }", "a { b: u\\72l(x) }", "a { b: image-set('x' 1x) }", "</style><script>", "a{b:url(/*x*/http://a)}"] {
        assert!(plain_style(bad).is_err(), "{bad}");
    }
}
fn owner(page: &str) -> &str {
    page.rsplit_once('/').map_or(page, |x| x.0)
}
pub fn parts() -> Vec<Part> {
    shown().parts.clone()
}
pub fn pages() -> Vec<Page> {
    shown().pages.clone()
}
#[cfg(any(target_os = "ios", test))]
pub(crate) fn inline_page(id: &str, args: &Value) -> bool {
    fn video(blocks: &Value) -> bool {
        blocks.as_array().is_some_and(|list| list.iter().any(|b| match b["kind"].as_str() {
            Some("html") => b["name"].as_str().is_some_and(|s| s.contains("data-lx-native-video")),
            Some("group") => video(&b["items"]),
            _ => false,
        }))
    }
    shown().pages.iter().find(|p| p.id == id && p.args == *args)
        .is_some_and(|p| p.by_owner && p.error.is_empty() && video(&p.data["blocks"]))
}
pub fn goal() -> (u64, Value) {
    shown().go.clone()
}
pub fn go(page: &str, args: Value) {
    let mut s = shown();
    s.go = (s.go.0 + 1, json!({ "page": page, "args": args }));
    drop(s);
    change(|_| ());
}

/// Somebody looks at a page. It is asked for the first time, and when it is old.
pub fn look(id: &str, args: &Value) {
    let args = if args.is_null() { json!({}) } else { args.clone() };
    let now = Instant::now();
    let mut s = shown();
    let known = s.pages.iter_mut().find(|p| p.id == id && p.args == args);
    let new = known.is_none();
    let wanted = match known {
        Some(page) => {
            page.looked = now;
            let every = page.data["every"].as_f64().filter(|n| *n > 0.).map(|n| Duration::from_secs_f64(n.clamp(1., 86400.)));
            // One that failed is tried again now and then: its plugin may be back.
            let again = page.old || every.is_some_and(|e| page.asked.elapsed() >= e) || !page.error.is_empty() && page.asked.elapsed() > Duration::from_secs(5);
            again && !page.loading
        }
        None => {
            if s.pages.len() >= PAGES {
                let oldest = s.pages.iter().enumerate().min_by_key(|p| p.1.looked).map_or(0, |p| p.0);
                s.pages.remove(oldest);
            }
            s.pages.push(Page { id: id.into(), args: args.clone(), data: Value::Null, error: String::new(), loading: true, by_owner: false, looked: now, asked: now, old: false });
            true
        }
    };
    if !wanted {
        return;
    }
    if let Some(page) = s.pages.iter_mut().find(|p| p.id == id && p.args == args) {
        (page.loading, page.asked, page.old) = (true, now, false);
    }
    drop(s);
    if new {
        change(|_| ());
    }
    let id = id.to_owned();
    std::thread::spawn(move || {
        let name = format!("page:{id}");
        let end = Instant::now() + Duration::from_secs(5);
        while STARTING.load(Ordering::Relaxed) > 0 && !takes(&name, &args) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut by_owner = false;
        let said = super::ask_from(&name, &args, PATIENCE, |plugin| by_owner = plugin == owner(&id))
            .unwrap_or_else(|| Err("没有这个页面，提供它的插件可能停用了".into()));
        let mut s = shown();
        let Some(page) = s.pages.iter_mut().find(|p| p.id == id && p.args == args) else { return };
        page.loading = false;
        page.by_owner = by_owner;
        match said {
            Ok(data) => (page.data, page.error) = (data, String::new()),
            Err(e) => page.error = e.trim_start_matches(super::SETTLED).to_owned(),
        }
        let again = page.old;
        drop(s);
        change(|_| ());
        if again {
            look(&id, &args);
        }
    });
}
/// The pages of a plugin have something new: all of them, or the one with this id.
pub fn refresh(plugin: &str, id: &str) {
    let (mut now, mut known) = (Vec::new(), true);
    for page in shown().pages.iter_mut().filter(|p| owner(&p.id) == plugin && (id.is_empty() || p.id == id)) {
        known &= std::mem::replace(&mut page.old, true) || page.loading;
        if page.looked.elapsed() < WATCHED {
            now.push((page.id.clone(), page.args.clone(), page.looked));
        }
    }
    if !known {
        change(|_| ());
    }
    for (id, args, looked) in now {
        look(&id, &args);
        // That was not the user.
        if let Some(page) = shown().pages.iter_mut().find(|p| p.id == id && p.args == args) {
            page.looked = looked;
        }
    }
}
/// The user pressed or set something of a plugin. `run` is `plugin#function`.
pub fn press(run: &str, mut args: Value) -> std::result::Result<(), String> {
    let (plugin, function) = run.split_once('#').ok_or("这个按钮没有写它做什么")?;
    args["run"] = function.into();
    let (plugin, name) = (plugin.to_owned(), format!("press:{plugin}"));
    if !takes(&name, &args) {
        return Err("提供它的插件没有运行".into());
    }
    // They reach the plugin in the order in which they were pressed.
    let (begun, begins) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = begun.send(());
        let said = ask(&name, &args, PATIENCE);
        // First of all: a page it leads to may still show what was before.
        refresh(&plugin, "");
        match said {
            Some(Ok(said)) => {
                if let Some(text) = said["text"].as_str().filter(|t| !t.trim().is_empty()) {
                    crate::scripts::tell_user(text);
                }
                if let Some(page) = said["page"].as_str().filter(|p| !p.is_empty()) {
                    go(page, said["args"].clone());
                }
            }
            Some(Err(e)) => crate::scripts::tell_user(e.trim_start_matches(super::SETTLED)),
            None => {}
        }
    });
    let _ = begins.recv();
    Ok(())
}
