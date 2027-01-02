//! What an AI needs to make a plugin from beginning to end: the guide, a look at its pages, and a check.
//! Creating, editing, packing and removing have tools of their own.
use lx_contract::{KernelCommand, PluginGroup, UiAction, PLUGIN_GUIDE};
use lx_kernel::Kernel;
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Shared = Arc<Mutex<Kernel>>;
pub(crate) const STEPS: &str = "To make a plugin of any kind: 1. read lx_plugin_dev op=guide first and follow it: a plugin is a manifest and one small script run by the player (or JSON alone), never a program, server or web site of its own. 2. lx_create_plugin with the starter that is nearest and a slug of its own that says what it is, never a general one such as test or my-1: the id has to differ from those of all other people. 3. lx_read_plugin_source, then lx_edit_plugin_source for script and manifest (permissions, author, description). 4. lx_plugin_dev op=check until problems is empty. 5. op=look at every page, op=press its controls, op=play its songs. 6. lx_market op=pack makes the package. Tell the user what the player cannot do instead of working around it.";

pub(crate) fn run(kernel: &Shared, args: &Value) -> Result<Value, String> {
    if args.get("list_id").is_some() || args.get("device").is_some() {
        return Err("请用 who 指定设备，用 expected_list_id 核对列表".into());
    }
    // Drawing can take a while. Remember the screen, release the lock, and recheck before acting.
    let mut selected = super::selected(kernel, args)?;
    if args.get("expected_list_id").is_some() {
        super::check_list(args, &selected.snapshot("MCP"))?;
    }
    let who = selected.screen();
    drop(selected);
    let act = |action| {
        let mut k = lx_kernel::seen_existing(kernel, Some(&who))?;
        if args.get("expected_list_id").is_some() {
            super::check_list(args, &k.snapshot("MCP"))?;
        }
        k.execute(KernelCommand::Ui { action })
    };
    let text = |key: &str| args[key].as_str().unwrap_or_default().trim();
    match text("op") {
        "" | "guide" => guide(text("section")),
        "check" => check(kernel, &who, text("plugin_id")),
        "look" if text("page").is_empty() => pages(kernel, &who, text("plugin_id")),
        "look" => look(kernel, &who, &page_of(args), &about(args)),
        "press" => {
            let action = UiAction::Press { run: text("run").to_owned(), value: args["value"].clone(), tracks: vec![], list: String::new() };
            let message = act(action)?;
            if text("page").is_empty() {
                return Ok(json!({ "message": message }));
            }
            // It redraws when the press is done.
            std::thread::sleep(Duration::from_millis(400));
            let page = look(kernel, &who, &page_of(args), &about(args))?;
            let said = lx_kernel::seen_existing(kernel, Some(&who))?.snapshot("MCP").status_message;
            Ok(json!({ "said": said, "page": page }))
        }
        "play" => {
            let page = shown(kernel, &who, &page_of(args), &about(args))?;
            let songs = page["blocks"].as_array().into_iter().flatten().find(|b| b["kind"] == "songs").ok_or("这一页没有歌曲")?["songs"].as_array().cloned().unwrap_or_default();
            let index = args["index"].as_u64().unwrap_or(0) as usize;
            if index >= songs.len() {
                return Err(format!("这一页只有 {} 首", songs.len()));
            }
            let title = page["name"].as_str().unwrap_or_default().to_owned();
            let message = act(UiAction::Songs { title, songs, index: Some(index) })?;
            Ok(json!({ "message": message, "next": "lx_get_state 里的 playback 能看到有没有放出来" }))
        }
        other => Err(format!("没有 {other} 这个操作")),
    }
}

/// `main` of a plugin, or the whole id.
fn page_of(args: &Value) -> String {
    let (page, plugin) = (args["page"].as_str().unwrap_or_default().trim(), args["plugin_id"].as_str().unwrap_or_default().trim());
    if page.contains('/') || plugin.is_empty() { page.into() } else { format!("{plugin}/{page}") }
}
fn about(args: &Value) -> Value {
    if args["args"].is_object() { args["args"].clone() } else { json!({}) }
}

/// Clients cut long answers off, so the guide comes in parts.
fn guide(section: &str) -> Result<Value, String> {
    if section == "all" {
        return Ok(json!({ "guide": PLUGIN_GUIDE }));
    }
    let mut parts: Vec<(&str, String)> = vec![("开头", String::new())];
    let mut code = false;
    for line in PLUGIN_GUIDE.lines() {
        code ^= line.starts_with("```");
        if let (Some(name), false) = (line.strip_prefix("## "), code) {
            parts.push((name, String::new()));
        }
        let part = &mut parts.last_mut().expect("there is one").1;
        part.push_str(line);
        part.push('\n');
    }
    let names: Vec<_> = parts.iter().map(|p| p.0).collect();
    if section.is_empty() {
        return Ok(json!({
            "steps": STEPS, "guide": parts.iter().take(3).map(|p| p.1.as_str()).collect::<String>(), "sections": names,
            "next": "写脚本前至少再读「脚本」「加页面、按钮和菜单」「清单的写法」。自绘视频见「内嵌原生视频」。用 op=guide 加 section，all 是全文。不要向 MCP 传媒体凭据或临时播放地址。",
        }));
    }
    let found = parts.iter().find(|p| p.0 == section).or_else(|| parts.iter().find(|p| p.0.contains(section))).or_else(|| parts.iter().find(|p| p.1.contains(&format!("### {section}"))));
    found.map(|p| json!({ "section": p.0, "guide": p.1 })).ok_or_else(|| format!("没有「{section}」这一节，有：{}", names.join("、")))
}

fn pages(kernel: &Shared, who: &str, plugin: &str) -> Result<Value, String> {
    let ui = lx_kernel::seen_existing(kernel, Some(who))?.snapshot("MCP").ui;
    let own = |id: &str| plugin.is_empty() || id == plugin;
    let entries: Vec<_> = ui.entries.iter().filter(|e| own(&e.plugin)).map(|e| slim(&json!(e))).collect();
    let changes: Vec<_> = ui.changes.iter().filter(|c| own(&c.plugin)).map(|c| slim(&json!(c))).collect();
    Ok(json!({ "entries": entries, "changes": changes, "next": "act.page 是页面的 id，用 op=look 加 page 看它的内容。at: false 的页面不在这里，要写出它的 id" }))
}
fn look(kernel: &Shared, who: &str, page: &str, args: &Value) -> Result<Value, String> {
    shown(kernel, who, page, args).map(|p| slim(&p))
}
/// The page once it is drawn. The kernel is free while the plugin works on it.
fn shown(kernel: &Shared, who: &str, page: &str, args: &Value) -> Result<Value, String> {
    let end = Instant::now() + Duration::from_secs(20);
    let mut asked = None;
    loop {
        if asked.is_none_or(|at: Instant| at.elapsed() > Duration::from_secs(3)) {
            asked = Some(Instant::now());
            lx_kernel::seen_existing(kernel, Some(who))?.execute(KernelCommand::Ui { action: UiAction::Look { page: page.into(), args: args.clone() } })?;
        }
        std::thread::sleep(Duration::from_millis(120));
        let ui = lx_kernel::seen_existing(kernel, Some(who))?.snapshot("MCP").ui;
        if let Some(p) = ui.pages.iter().find(|p| p.id == page && &p.args == args && !p.loading) {
            return if p.error.is_empty() { Ok(json!(p)) } else { Err(format!("这一页出错：{}", p.error)) };
        }
        if Instant::now() > end {
            return Err(format!("等了 20 秒，「{page}」还没有画出来。确认页面的 id，再用 op=check 看日志"));
        }
    }
}
/// Without what is empty: a page has dozens of fields that say nothing.
fn slim(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let sets = map.get("kind").and_then(Value::as_str).is_some_and(|k| ["switch", "choice", "input", "slider", "color"].contains(&k));
            let mut out = serde_json::Map::new();
            for (key, v) in map {
                let v = slim(v);
                let nothing = v.is_null() || v == false || v == "" || v.as_f64() == Some(0.) || v.as_array().is_some_and(Vec::is_empty) || v.as_object().is_some_and(serde_json::Map::is_empty);
                if !nothing || sets && key == "value" {
                    out.insert(key.clone(), v);
                }
            }
            Value::Object(out)
        }
        Value::Array(all) => all.iter().map(slim).collect(),
        v => v.clone(),
    }
}

fn check(kernel: &Shared, who: &str, id: &str) -> Result<Value, String> {
    if id.is_empty() {
        return Err("缺少 plugin_id".into());
    }
    // A script that was just saved starts again first.
    std::thread::sleep(Duration::from_millis(1200));
    let end = Instant::now() + Duration::from_secs(8);
    let snap = loop {
        let snap = lx_kernel::seen_existing(kernel, Some(who))?.snapshot("MCP");
        if Instant::now() > end || !snap.scripts.iter().any(|s| s.id == id && s.state == "starting") {
            break snap;
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    let checked = lx_kernel::seen_existing(kernel, Some(who))?.check_plugin(id)?;
    let script = snap.scripts.iter().find(|s| s.id == id);
    let source = snap.plugins.iter().any(|p| p.manifest.id == id && p.manifest.group == PluginGroup::Source);
    Ok(json!({
        "ok": checked.problems.is_empty(), "problems": checked.problems, "advice": checked.advice, "active": checked.active, "bytes": checked.size, "files": checked.files,
        "state": script.map(|s| &s.state), "does": script.map(|s| &s.does), "log": script.map(|s| &s.log), "actions": script.map(|s| &s.actions),
        "next": if !checked.problems.is_empty() { "改好以后再检查一次" } else if source { "音源的状态和错误在 lx_sources 的 status 里，用它的 test 试每个平台" } else { "用 op=look 看每一页，用 op=press 试每个控件，出错和没有内容的情况也要试" },
    }))
}

pub(crate) fn definition() -> Value {
    json!({
        "name": "lx_plugin_dev",
        "description": format!("Develop plugins for this player. guide is the developer guide (in Chinese): the rules and the names of the sections, with section one of them, or all. check looks at a plugin after an edit: problems must be fixed, advice should be. look without page lists what a plugin adds and changes; with page it draws that page and returns its blocks, act.run is for press and act.page for the next look. press uses a control or button and draws the page again. play plays the songs of a page from index on. {STEPS}"),
        "inputSchema": {
            "type": "object",
            "required": ["op"],
            "properties": {
                "op": { "type": "string", "enum": ["guide", "check", "look", "press", "play"] },
                "section": { "type": "string", "description": "guide: name of a section, or all" },
                "plugin_id": { "type": "string", "description": "check, look: id of the plugin" },
                "page": { "type": "string", "description": "look, press, play: id of a page, with plugin_id or as plugin/id" },
                "args": { "type": "object", "description": "look, press, play: args of the page, as in act.args" },
                "run": { "type": "string", "description": "press: act.run of the control" },
                "value": { "description": "press: the new value of a switch, choice, input, slider or color" },
                "index": { "type": "integer", "description": "play: which song, from 0" }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_guide_comes_in_parts() {
        let first = guide("").unwrap();
        let text = first["guide"].as_str().unwrap();
        assert!(text.contains("怎样才算适配") && !text.contains("## 主题\n"));
        for name in first["sections"].as_array().unwrap() {
            assert!(guide(name.as_str().unwrap()).unwrap()["guide"].as_str().unwrap().len() > 20, "{name}");
        }
        assert_eq!(guide("让 AI 来写").unwrap()["section"], "分享和安装");
        assert!(guide("没有的").is_err());
        assert_eq!(guide("all").unwrap()["guide"], PLUGIN_GUIDE);
    }
    #[test]
    fn empty_fields_go_but_not_values() {
        assert_eq!(slim(&json!({ "a": "", "b": [], "kind": "switch", "value": false, "c": { "d": null }, "e": 1 })), json!({ "kind": "switch", "value": false, "e": 1 }));
    }
}
