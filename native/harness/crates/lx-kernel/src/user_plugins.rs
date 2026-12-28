//! User-editable disk plugin discovery, seeding, scaffolding, and live hot-reload.

use crate::security::is_safe_plugin_relpath;
use lx_contract::{Permission, PluginGroup, PluginManifest, PluginRuntime};
use std::fs;
use std::path::{Path, PathBuf};

pub const GUIDE_FILE: &str = "插件开发说明.md";

/// Ensure the user `plugins/` directory exists and seed starter editable plugins
/// if they don't exist yet (so the user immediately has real editable files to tweak).
pub fn ensure_starter_user_plugins(plugins_dir: &Path) -> Result<(), String> {
    let subdirs = [
        "themes",
        "layouts",
        "sources",
        "audio",
        "integrations",
    ];
    for d in subdirs {
        fs::create_dir_all(plugins_dir.join(d)).map_err(|e| e.to_string())?;
    }
    // The guide of this version, whatever an older one left there.
    let guide = plugins_dir.join(GUIDE_FILE);
    if fs::read_to_string(&guide).ok().as_deref() != Some(lx_contract::PLUGIN_GUIDE) {
        fs::write(&guide, lx_contract::PLUGIN_GUIDE).map_err(|e| e.to_string())?;
    }

    // 1. User-editable Theme Plugin: Aurora Studio (Dark Cyan/Emerald)
    let aurora_path = plugins_dir.join("themes/aurora-studio.plugin.json");
    if !aurora_path.exists() {
        let content = serde_json::to_string_pretty(&serde_json::json!({
            "id": "user.theme.aurora-studio",
            "name": "极光工作室",
            "version": "1.0.0",
            "group": "theme",
            "runtime": "declarative-file",
            "author": "User Editable",
            "description": "保存在 plugins/themes/aurora-studio.plugin.json，修改色值保存即可热重载生效。",
            "provides": ["ui.theme"],
            "permissions": [{ "kind": "pure" }],
            "platforms": ["windows", "macos", "linux", "web", "docker", "android", "ios"],
            "editable": true,
            "config": {
                "dark": true,
                "bg_canvas": "#0B1116",
                "bg_sidebar": "#0F171E",
                "bg_surface": "#15212B",
                "bg_surface_hover": "#1C2C39",
                "bg_footer": "#0E151B",
                "border": "#233645",
                "text_primary": "#EAF4F8",
                "text_secondary": "#A7C0CE",
                "text_muted": "#6D8898",
                "accent": "#2DD4BF",
                "accent_soft": "#133B3A",
                "accent_text": "#06201E",
                "radius_px": 14,
                "font_family": "Microsoft YaHei UI, Inter, system-ui, sans-serif"
            }
        }))
        .unwrap();
        let _ = fs::write(&aurora_path, content);
    }

    // 2. User-editable Theme Plugin: Paper Ink (Warm Minimalist Light)
    let paper_path = plugins_dir.join("themes/paper-ink.plugin.json");
    if !paper_path.exists() {
        let content = serde_json::to_string_pretty(&serde_json::json!({
            "id": "theme.paper-ink",
            "name": "纸墨宣白",
            "version": "1.0.0",
            "group": "theme",
            "runtime": "declarative-file",
            "author": "User Editable",
            "description": "极简纸感浅色主题，编辑 plugins/themes/paper-ink.plugin.json 可自由改配色和圆角。",
            "provides": ["ui.theme"],
            "permissions": [{ "kind": "pure" }],
            "platforms": ["windows", "macos", "linux", "web", "docker", "android", "ios"],
            "editable": true,
            "config": {
                "dark": false,
                "bg_canvas": "#F8F6F1",
                "bg_sidebar": "#F0ECE3",
                "bg_surface": "#FFFDF9",
                "bg_surface_hover": "#ECE6DA",
                "bg_footer": "#FBF9F4",
                "border": "#E3DCD0",
                "text_primary": "#1E1C1A",
                "text_secondary": "#57524A",
                "text_muted": "#8A8377",
                "accent": "#C85A32",
                "accent_soft": "#F6E2D9",
                "accent_text": "#FFFFFF",
                "radius_px": 10,
                "font_family": "Microsoft YaHei UI, Georgia, system-ui, sans-serif"
            }
        }))
        .unwrap();
        let _ = fs::write(&paper_path, content);
    }

    // 3. User-editable Layout Plugin
    let layout_path = plugins_dir.join("layouts/wide-studio.plugin.json");
    if !layout_path.exists() {
        let content = serde_json::to_string_pretty(&serde_json::json!({
            "id": "user.layout.wide-studio",
            "name": "宽屏工作台布局",
            "version": "1.0.0",
            "group": "layout",
            "runtime": "declarative-file",
            "author": "User Editable",
            "description": "更宽的插件目录侧栏和紧凑歌单行高，可直接修改数值即时调整界面骨架。",
            "provides": ["ui.layout"],
            "permissions": [{ "kind": "pure" }],
            "platforms": ["windows", "macos", "linux", "web", "android", "ios"],
            "editable": true,
            "config": {
                "sidebar_width": 276,
                "footer_height": 80,
                "row_height": 46,
                "show_plugin_badges": true,
                "show_inspector": true,
                "density": "compact"
            }
        }))
        .unwrap();
        let _ = fs::write(&layout_path, content);
    }

    Ok(())
}

/// Scan `plugins/` recursively for `*.plugin.json` manifests.
/// Those that cannot be read come with the reason.
pub fn scan_user_plugins(plugins_dir: &Path) -> (Vec<PluginManifest>, Vec<(String, String)>) {
    let mut found = Vec::new();
    let mut warnings = Vec::new();
    walk_dir(plugins_dir, plugins_dir, &mut found, &mut warnings);
    found.sort_by(|a, b| a.id.cmp(&b.id));
    (found, warnings)
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    found: &mut Vec<PluginManifest>,
    warnings: &mut Vec<(String, String)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            walk_dir(root, &path, found, warnings);
        } else if path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.ends_with(".plugin.json"))
        {
            match fs::read_to_string(&path) {
                Ok(raw) => match serde_json::from_str::<PluginManifest>(&raw) {
                    // An example of older versions that did nothing.
                    Ok(m) if m.id == "user.source.lx-custom-demo" && m.config["script_file"].is_null() => {}
                    Ok(mut manifest) => {
                        manifest.editable = true;
                        manifest.source_path = Some(rel);
                        found.push(manifest);
                    }
                    Err(e) => warnings.push((rel, crate::config::explain(&e))),
                },
                Err(e) => warnings.push((rel, format!("无法读取：{e}"))),
            }
        }
    }
}

pub fn read_user_plugin_file(plugins_dir: &Path, rel_path: &str) -> Result<String, String> {
    if !is_safe_plugin_relpath(rel_path) {
        return Err("拒绝访问插件目录之外的路径".into());
    }
    let full = plugins_dir.join(rel_path);
    fs::read_to_string(&full).map_err(|e| format!("读取失败: {}", e))
}

pub fn write_user_plugin_file(
    plugins_dir: &Path,
    rel_path: &str,
    content: &str,
) -> Result<PathBuf, String> {
    if !is_safe_plugin_relpath(rel_path) {
        return Err("拒绝写入插件目录之外的路径".into());
    }
    if rel_path.ends_with(".plugin.json") {
        let _: PluginManifest =
            serde_json::from_str(content).map_err(|e| crate::config::explain(&e))?;
    }
    let full = plugins_dir.join(rel_path);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&full, content).map_err(|e| format!("写入失败: {}", e))?;
    Ok(full)
}

/// Generate a brand new user-editable plugin template in the chosen group!
/// Eight letters and digits that come by chance.
fn word() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut n = std::collections::hash_map::RandomState::new().build_hasher().finish();
    // Begins with a letter, so it never looks like a number.
    (0..8).map(|i| { let of = if i == 0 { 26 } else { 36 }; let c = b"abcdefghijklmnopqrstuvwxyz0123456789"[(n % of) as usize] as char; n /= of; c }).collect()
}
pub fn scaffold_user_plugin(
    plugins_dir: &Path,
    group_id: &str,
    slug: &str,
    name: &str,
    starter: &str,
) -> Result<(String, String), String> {
    // A name nobody else has: plugins of different people come together in one market.
    let fresh = if slug.is_empty() { format!("my-{}", word()) } else { String::new() };
    let clean_slug: String = if slug.is_empty() { &fresh } else { slug }
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean_slug.is_empty() {
        return Err("插件标识只能包含字母、数字、连字符或下划线".into());
    }
    let group = PluginGroup::from_id(group_id);
    let (folder, runtime, perms, provides, config) = match group {
        PluginGroup::Theme => (
            "themes",
            PluginRuntime::DeclarativeFile,
            vec![Permission::Pure],
            vec!["ui.theme".into()],
            serde_json::json!({
                "dark": true,
                "bg_canvas": "#101218",
                "bg_sidebar": "#151821",
                "bg_surface": "#1C202C",
                "bg_surface_hover": "#252B3B",
                "bg_footer": "#13161F",
                "border": "#2B3244",
                "text_primary": "#F2F4F8",
                "text_secondary": "#B2BCD0",
                "text_muted": "#7A8499",
                "accent": "#6366F1",
                "accent_soft": "#242754",
                "accent_text": "#FFFFFF",
                "radius_px": 12,
                "font_family": "Microsoft YaHei UI, Inter, system-ui, sans-serif"
            }),
        ),
        PluginGroup::Layout => (
            "layouts",
            PluginRuntime::DeclarativeFile,
            vec![Permission::Pure],
            vec!["ui.layout".into()],
            serde_json::json!({
                "sidebar_width": 240,
                "footer_height": 74,
                "row_height": 50,
                "show_plugin_badges": true,
                "show_inspector": true,
                "density": "comfortable"
            }),
        ),
        PluginGroup::Source => (
            "sources",
            PluginRuntime::SandboxedScript,
            vec![Permission::NetDomains(vec!["api.my-source.example".into()])],
            vec!["media.source.lx".into()],
            serde_json::json!({
                "lx_api_version": "2.0",
                "script_file": format!("sources/{clean_slug}.js"),
                "import_source": { "type": "local" }
            }),
        ),
        PluginGroup::Language => (
            "languages",
            PluginRuntime::DeclarativeFile,
            vec![Permission::Pure],
            vec!["ui.language".into()],
            serde_json::json!({ "base": "en-us", "strings": { "主页": "Home", "已选 {} 首": "{} songs selected" } }),
        ),
        PluginGroup::Font => (
            "fonts",
            PluginRuntime::DeclarativeFile,
            vec![Permission::Pure],
            vec!["ui.font".into()],
            serde_json::json!({ "font_family": "LXGW WenKai, 霞鹜文楷" }),
        ),
        PluginGroup::AudioEngine => (
            "scripts",
            PluginRuntime::SandboxedScript,
            vec![Permission::Programs(vec!["mpv".into()])],
            vec!["audio.decode.all".into()],
            serde_json::json!({ "script_file": format!("scripts/{clean_slug}.js") }),
        ),
        PluginGroup::VideoEngine => (
            "scripts",
            PluginRuntime::SandboxedScript,
            vec![Permission::Programs(vec!["mpv".into()])],
            vec!["video.engine".into()],
            serde_json::json!({ "script_file": format!("scripts/{clean_slug}.js") }),
        ),
        PluginGroup::VideoPlayer => (
            "scripts",
            PluginRuntime::SandboxedScript,
            vec![Permission::Pure],
            vec!["video.player".into()],
            serde_json::json!({ "script_file": format!("scripts/{clean_slug}.js") }),
        ),
        // Everything else is a script that hears the player and may ask it for things.
        _ => (
            "scripts",
            PluginRuntime::SandboxedScript,
            vec![Permission::NetDomains(vec![])],
            vec!["player.script".into()],
            serde_json::json!({ "script_file": format!("scripts/{clean_slug}.js") }),
        ),
    };

    // Only there can a program draw into the window of the player.
    let drawn = group == PluginGroup::VideoEngine;
    let rel_path = format!("{}/{}.plugin.json", folder, clean_slug);
    let plugin_id = format!("user.{}.{}", group.id(), clean_slug);
    let manifest = PluginManifest {
        id: plugin_id.clone(),
        name: if name.trim().is_empty() {
            clean_slug.clone()
        } else {
            name.trim().to_string()
        },
        version: "0.1.0".into(),
        group,
        runtime,
        author: "User".into(),
        description: if folder == "languages" { "写在 strings 里的译文优先，其余沿用 base 指定的语言。".into() } else if folder == "fonts" { "font_family 是字体名称，可以写几个，用逗号分开。".into() } else { format!("用户新建插件，保存于 plugins/{}", rel_path) },
        provides,
        requires: vec![],
        permissions: perms,
        platforms: if drawn { vec!["windows".into(), "linux".into()] } else { ["windows", "macos", "linux", "web", "docker", "android", "ios"].map(String::from).to_vec() },
        editable: true,
        source_path: Some(rel_path.clone()),
        config,
    };

    if let Some(script) = manifest.config["script_file"].as_str() {
        if !plugins_dir.join(script).exists() {
            let code = match (&manifest.group, starter) {
                (PluginGroup::Source, _) => include_str!("source-template.js"),
                (PluginGroup::AudioEngine, _) => include_str!("engine-template.js"),
                (PluginGroup::VideoEngine, _) => include_str!("video-engine-template.js"),
                (PluginGroup::VideoPlayer, _) => include_str!("video-player-template.js"),
                (_, "") => include_str!("script-template.js"),
                (_, "page") => include_str!("starters/page.js"),
                (_, "shelf") => include_str!("starters/shelf.js"),
                (_, "change") => include_str!("starters/change.js"),
                (_, "platform") => include_str!("starters/platform.js"),
                (_, "mode") => include_str!("starters/mode.js"),
                (_, "command") => include_str!("starters/command.js"),
                _ => return Err(format!("没有「{starter}」这种开头")),
            };
            // The name also stands in quotes there.
            let title = serde_json::to_string(&manifest.name).unwrap_or_default();
            let title = title[1..title.len() - 1].replace('\'', "\\'");
            let code = code.replace("{{NAME}}", &manifest.name.replace("*/", "")).replace("{{TITLE}}", &title).replace("{{SLUG}}", &clean_slug);
            write_user_plugin_file(plugins_dir, script, &code)?;
        }
    }
    let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    write_user_plugin_file(plugins_dir, &rel_path, &json)?;
    Ok((plugin_id, rel_path))
}

/// The fields of the comment every LX source script starts with, with the limits of the original.
pub fn script_header(raw: &str) -> Result<Vec<(String, String)>, String> {
    let text = raw.trim_start_matches('\u{feff}').trim_start();
    if text.is_empty() {
        return Err("音源内容为空".into());
    }
    if text.starts_with('<') {
        return Err("这是网页，不是音源脚本。GitHub 链接请使用 Raw 原始文件地址".into());
    }
    let head = text.strip_prefix("/*").and_then(|t| Some(t.split_once("*/")?.0));
    let head = head.ok_or("无效的音源脚本：开头缺少说明注释")?;
    let mut out = Vec::new();
    for line in head.lines() {
        let line = line.trim().trim_start_matches('*').trim_start();
        let Some((key, value)) = line.strip_prefix('@').and_then(|l| l.split_once(char::is_whitespace)) else { continue };
        let limit = match key {
            "name" => 24,
            "description" | "version" => 36,
            "author" => 56,
            "homepage" => 1024,
            _ => continue,
        };
        let value = value.trim();
        let mut short: String = value.chars().take(limit).collect();
        if value.chars().count() > limit {
            short.push('…');
        }
        if !short.is_empty() {
            out.push((key.to_string(), short));
        }
    }
    Ok(out)
}

/// Moves a file of a plugin out of the way instead of deleting it.
pub fn remove_user_plugin_file(plugins_dir: &Path, rel_path: &str) -> Result<(), String> {
    if !is_safe_plugin_relpath(rel_path) {
        return Err("拒绝访问插件目录之外的路径".into());
    }
    let full = plugins_dir.join(rel_path);
    if !full.is_file() {
        return Ok(());
    }
    let bin = plugins_dir.join(".removed");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let name = full.file_name().and_then(|n| n.to_str()).unwrap_or("plugin");
    // Another ending, so that it is not loaded again.
    fs::rename(&full, bin.join(format!("{stamp}-{name}.bak"))).map_err(|e| format!("删除失败：{e}"))
}
