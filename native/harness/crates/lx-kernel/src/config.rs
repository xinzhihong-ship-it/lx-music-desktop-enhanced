//! The files of the built-in plugins in `overrides/`. Their settings are those of the player: what
//! the user writes there is taken over, and what changes elsewhere is written into the file.
use super::*;
use serde_json::{Map, Value};

/// Names that files of earlier versions had and that never did anything.
const OLD: [&str; 27] = [
    "wal_mode", "page_size", "read_only", "depth", "backend", "protocol", "bit_depth", "rooms", "range", "crash_isolation", "platform", "charts", "platforms",
    "timeout_ms", "word_by_word", "click_through", "http_endpoint", "stdio_command", "allow_plugin_editing", "allow_layout_editing", "loopback_only", "scheme",
    "lxmc", "json", "minimize_to_tray", "note", "comment",
];

pub(super) fn has_settings(group: &PluginGroup) -> bool {
    !matches!(group, PluginGroup::Theme | PluginGroup::Layout | PluginGroup::Language | PluginGroup::Font)
}
pub(super) fn file_name(plugin_id: &str) -> String {
    let safe: String = plugin_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    format!("overrides/{safe}.plugin.json")
}

impl Kernel {
    /// Built-in plugins whose settings the runtime keeps.
    pub(super) fn is_module(&self, id: &str) -> bool {
        self.runtime.is_some() && self.builtin_manifests.iter().any(|m| m.id == id && has_settings(&m.group))
    }
    /// The factory settings, known once the runtime is there.
    pub(super) fn learn_usual(&mut self) {
        let Some(rt) = &self.runtime else { return };
        for m in self.builtin_manifests.iter_mut().filter(|m| has_settings(&m.group)) {
            m.config = rt.usual_config(&m.id);
        }
    }

    /// Takes over what the user changed in the file `m` came from. Nothing changes if any of it is wrong.
    pub(super) fn take_edits(&mut self, m: &PluginManifest) -> Result<(), String> {
        let id = &m.id;
        let written = m.config.as_object().ok_or("config 要写成 { } 的形式")?;
        let Some(rt) = self.runtime.as_mut() else { return Ok(()) };
        let now = rt.config(id);
        // A file from elsewhere: what differs from the factory settings was changed by someone.
        let usual = rt.usual_config(id);
        let base = self.agreed.get(id).unwrap_or(&usual);
        let edits: Map<String, Value> = written
            .iter()
            .filter(|(k, v)| base.get(k) != Some(v) && now.get(k) != Some(v))
            .filter(|(k, _)| usual.get(k).is_some() || !OLD.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if edits.is_empty() {
            return Ok(());
        }
        let gate = GateView { records: &self.records, allowed: &self.allowed, plugins_dir: &self.plugins_dir };
        rt.configure(id, &edits, &gate)
    }

    /// Reads the files again after one of them changed.
    pub(super) fn take_files(&mut self) {
        if !self.settled || self.runtime.is_none() {
            return;
        }
        let ours: Vec<PluginManifest> = self.records.values().filter(|r| r.manifest.source_path.is_some() && self.is_module(&r.manifest.id)).map(|r| r.manifest.clone()).collect();
        self.problems.retain(|_, (syntax, _)| *syntax);
        for m in &ours {
            // The whole file could not be read: this is the copy in the program.
            if self.problems.contains_key(&m.id) {
                continue;
            }
            if let Err(why) = self.take_edits(m) {
                self.log(format!("{} 的设置有错：{why}", m.name));
                self.problems.insert(m.id.clone(), (false, why));
            }
        }
        self.follow_settings();
        if let Some((id, (_, why))) = self.problems.first_key_value() {
            let name = self.records.get(id).map_or(id.as_str(), |r| r.manifest.name.as_str());
            self.kernel_notice = Some((format!("「{name}」的文件有错，仍用原来的设置：{why}"), std::time::Instant::now()));
        }
    }

    /// Shows the settings as they are now in the records, and in the files there are.
    pub(super) fn follow_settings(&mut self) {
        let Some(rt) = &self.runtime else { return };
        let mut changed = Vec::new();
        for b in self.builtin_manifests.iter().filter(|m| has_settings(&m.group)) {
            let Some(rec) = self.records.get(&b.id) else { continue };
            let mut now = rt.config(&b.id);
            // Unknown while the plugin is off: what it was stays.
            if let (Some(now), Some(before)) = (now.as_object_mut(), self.agreed.get(&b.id).or(Some(&b.config)).and_then(Value::as_object)) {
                for (key, _) in b.config.as_object().into_iter().flatten() {
                    if !now.contains_key(key) {
                        now.insert(key.clone(), before.get(key).cloned().unwrap_or_default());
                    }
                }
            }
            let problem = self.problems.get(&b.id).map(|p| p.1.clone()).unwrap_or_default();
            let edited = now != b.config || rec.manifest.name != b.name || rec.manifest.description != b.description;
            if rec.manifest.config != now || rec.problem != problem || rec.is_overridden != edited || rec.manifest.source_path.is_some() && self.agreed.get(&b.id) != Some(&now) {
                changed.push((b.id.clone(), now, problem, edited));
            }
        }
        if changed.is_empty() {
            return;
        }
        let mut wrote = false;
        for (id, now, problem, edited) in changed {
            let wrong = !problem.is_empty();
            let Some(rec) = self.records.get_mut(&id) else { continue };
            (rec.manifest.config, rec.problem, rec.is_overridden) = (now.clone(), problem, edited);
            if wrong || rec.manifest.source_path.is_none() {
                // A file with a mistake stays as the user wrote it until it is right.
                continue;
            }
            let m = rec.manifest.clone();
            match self.write_module(&m) {
                Ok(()) => {
                    self.agreed.insert(id, now);
                    wrote = true;
                }
                Err(e) => self.log(format!("无法更新 {}：{e}", m.name)),
            }
        }
        if wrote {
            self.write_choices();
            self.last_plugins_fingerprint = compute_dir_fingerprint(&self.plugins_dir);
        }
    }

    /// The file of a built-in plugin, with a line about every setting.
    pub(super) fn write_module(&self, m: &PluginManifest) -> Result<(), String> {
        let rel = m.source_path.as_deref().ok_or("没有文件")?;
        let mut all = serde_json::to_value(m).map_err(|e| e.to_string())?;
        if let (Some(rt), Some(all)) = (&self.runtime, all.as_object_mut()) {
            all.insert("config_help".into(), rt.config_help(&m.id));
        }
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        if user_plugins::read_user_plugin_file(&self.plugins_dir, rel).is_ok_and(|old| old == text) {
            return Ok(());
        }
        user_plugins::write_user_plugin_file(&self.plugins_dir, rel, &text).map(drop)
    }

    /// Checks a file of a built-in plugin before it is saved, and takes over its settings.
    pub(super) fn check_file(&mut self, rel: &str, content: &str) -> Result<(), String> {
        if !rel.replace('\\', "/").starts_with("overrides/") || !rel.ends_with(".plugin.json") {
            return Ok(());
        }
        let m: PluginManifest = serde_json::from_str(content).map_err(|e| explain(&e))?;
        if file_name(&m.id) != rel.replace('\\', "/") {
            return Err("内置插件的 id 不能改".into());
        }
        if self.is_module(&m.id) {
            self.take_edits(&m)?;
        }
        Ok(())
    }

    pub(super) fn reset_module(&mut self, id: &str) -> Result<(), String> {
        let Some(rt) = self.runtime.as_mut() else { return Ok(()) };
        let (usual, now) = (rt.usual_config(id), rt.config(id));
        let edits: Map<String, Value> = usual.as_object().into_iter().flatten().filter(|(k, v)| now.get(k.as_str()).is_some_and(|n| n != *v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !edits.is_empty() {
            let gate = GateView { records: &self.records, allowed: &self.allowed, plugins_dir: &self.plugins_dir };
            rt.configure(id, &edits, &gate)?;
        }
        self.agreed.remove(id);
        self.problems.remove(id);
        Ok(())
    }
}

/// Where a file is wrong, in words.
pub(super) fn explain(e: &serde_json::Error) -> String {
    let text = e.to_string();
    let text = text.split(" at line ").next().unwrap_or_default();
    let why = match text {
        "trailing comma" => "多了一个逗号".into(),
        "expected `,` or `}`" | "expected `,` or `]`" => "少了逗号或括号".into(),
        "expected value" | "key must be a string" => "这里的写法不对，文字要用双引号".into(),
        "EOF while parsing an object" | "EOF while parsing a list" | "EOF while parsing a string" | "EOF while parsing a value" => "文件不完整，少了括号或引号".into(),
        t if t.starts_with("missing field") => format!("缺少 {}", t.split('`').nth(1).unwrap_or_default()),
        t => t.to_owned(),
    };
    if e.line() == 0 { why } else { format!("第 {} 行第 {} 列：{why}", e.line(), e.column()) }
}
