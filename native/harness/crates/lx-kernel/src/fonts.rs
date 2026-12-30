//! The font of the player: that of the theme, one of the system, or a file that came as a plugin.
use super::*;
use lx_contract::{font_list, font_names, is_font_name, FontAction, FontDto, ThemeTokens};
use serde_json::json;
use std::path::PathBuf;

const OF_THEME: &str = "font.follow-theme";
const OF_SYSTEM: &str = "font.system";
const LARGEST: u64 = 120 * 1024 * 1024;

impl Kernel {
    fn font_plugins(&self) -> impl Iterator<Item = &PluginRecord> {
        self.records.values().filter(|r| r.manifest.group == PluginGroup::Font && !matches!(r.security, SecurityLevel::Blocked(_)))
    }
    /// Names of the chosen font, the first one is the one that is shown. None while the theme decides.
    fn font_choice(&self) -> Vec<String> {
        let Some(m) = self.font_plugins().find(|r| r.active).map(|r| &r.manifest) else { return Vec::new() };
        let names = if m.id == OF_SYSTEM { self.system_font.clone() } else { m.config["font_family"].as_str().unwrap_or_default().to_owned() };
        let more = m.config["font_wide"].as_str().unwrap_or_default().to_owned();
        names.split(',').chain(more.split(',')).map(|n| n.trim().trim_matches(['"', '\'']).to_owned()).filter(|n| is_font_name(n)).collect()
    }
    /// The theme with the chosen font in front of its own.
    pub(crate) fn dressed(&self, mut theme: ThemeTokens) -> ThemeTokens {
        let names = self.font_choice();
        theme.font_family = font_list(&names.iter().map(String::as_str).collect::<Vec<_>>(), &theme.font_family);
        theme.font = names.into_iter().next().unwrap_or_default();
        theme
    }
    /// Fonts that came as files.
    pub(crate) fn own_fonts(&self) -> Vec<FontDto> {
        self.font_plugins().filter_map(|r| {
            let m = &r.manifest;
            m.config["font_file"].as_str()?;
            let family = m.config["font_family"].as_str().filter(|n| is_font_name(n))?.to_owned();
            Some(FontDto { family, name: m.name.clone(), chinese: true, plugin: m.id.clone(), variable: m.config["font_variable"] == true })
        }).collect()
    }
    /// For a page, which does not have the font by itself.
    pub fn font_file(&self, id: &str) -> Option<PathBuf> {
        let rel = self.font_plugins().find(|r| r.manifest.id == id)?.manifest.config["font_file"].as_str()?;
        Some(self.plugins_dir.join(rel)).filter(|p| security::is_safe_plugin_relpath(rel) && kind(p).is_some() && p.is_file())
    }
    /// Tells the windows of this program about them.
    pub(crate) fn show_fonts(&self) {
        let Some(runtime) = &self.runtime else { return };
        for path in self.own_fonts().iter().filter_map(|f| self.font_file(&f.plugin)) {
            runtime.font_file(&path, true);
        }
    }
    pub(crate) fn hide_font(&self, id: &str) {
        if let (Some(runtime), Some(path)) = (&self.runtime, self.font_file(id)) {
            runtime.font_file(&path, false);
        }
    }
    /// Takes a moment, so nothing should be locked while it reads.
    pub fn code_reader(&self) -> Option<fn(&[u8]) -> Result<Option<String>, String>> {
        self.runtime.as_ref()?.code_reader()
    }
    /// Lists those of the system too. Takes a moment, so nothing should be locked meanwhile.
    pub fn fonts(&self) -> impl FnOnce() -> Vec<FontDto> {
        let (own, system) = (self.own_fonts(), self.runtime.as_ref().and_then(|r| r.fonts()));
        move || {
            let mut all = own;
            let more = system.map(|list| list()).unwrap_or_default();
            all.extend(more.into_iter().filter(|f| !all.iter().any(|o| o.family == f.family)).collect::<Vec<_>>());
            all
        }
    }
    pub(crate) fn change_font(&mut self, action: FontAction) -> Result<String, String> {
        match action {
            FontAction::Use { family } => {
                let family = family.trim();
                let own = self.own_fonts().into_iter().find(|f| f.family == family).map(|f| f.plugin);
                if family.is_empty() {
                    self.activate_plugin(OF_THEME);
                } else if let Some(id) = own {
                    self.activate_plugin(&id);
                } else {
                    if !is_font_name(family) {
                        return Err("字体名称无效".into());
                    }
                    self.system_font = family.into();
                    self.activate_plugin(OF_SYSTEM);
                }
                self.save_choices();
                Ok("ok".into())
            }
            FontAction::Import { path, apply } => {
                let from = Path::new(&path);
                let ending = kind(from).ok_or("请选择 .ttf、.otf 或 .ttc 字体文件")?;
                let size = std::fs::metadata(from).map_err(|e| format!("读取失败: {e}"))?.len();
                if size > LARGEST {
                    return Err("字体文件超过 120 MB".into());
                }
                let raw = std::fs::read(from).map_err(|e| format!("读取失败: {e}"))?;
                let names = font_names(&raw).ok_or("这个文件不是可用的字体")?;
                // The same file from a time when a font with every weight went by the name of the thinnest.
                if let Some(old) = self.own_fonts().into_iter().find(|f| names.variable && !f.variable && self.font_file(&f.plugin).is_some_and(|p| std::fs::read(p).is_ok_and(|have| have == raw))) {
                    // It stays the same plugin, so whoever uses it goes on with it.
                    let rel = self.records.get(&old.plugin).and_then(|r| r.manifest.source_path.clone()).ok_or("插件不存在")?;
                    let mut manifest: PluginManifest = serde_json::from_slice(&std::fs::read(self.plugins_dir.join(&rel)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                    manifest.name = names.name.clone();
                    manifest.config["font_family"] = json!(names.family);
                    manifest.config["font_wide"] = json!(names.wide);
                    manifest.config["font_variable"] = json!(true);
                    user_plugins::write_user_plugin_file(&self.plugins_dir, &rel, &serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?)?;
                    self.reload_user_plugins();
                }
                if let Some(have) = self.own_fonts().into_iter().find(|f| f.family == names.family) {
                    if apply {
                        self.change_font(FontAction::Use { family: have.family })?;
                    }
                    return Ok(format!("字体「{}」已经导入过", have.name));
                }
                let n = (1..).find(|n| !self.records.contains_key(&format!("user.font.font-{n}")) && !self.plugins_dir.join(format!("fonts/font-{n}.{ending}")).exists()).unwrap_or(1);
                let (id, rel) = user_plugins::scaffold_user_plugin(&self.plugins_dir, "font", &format!("font-{n}"), &names.name, "")?;
                let file = format!("fonts/font-{n}.{ending}");
                std::fs::write(self.plugins_dir.join(&file), &raw).map_err(|e| format!("保存字体失败：{e}"))?;
                let full = self.plugins_dir.join(&rel);
                let mut manifest: PluginManifest = serde_json::from_slice(&std::fs::read(&full).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                manifest.config = json!({ "font_family": names.family, "font_wide": names.wide, "font_file": file });
                if names.variable {
                    manifest.config["font_variable"] = json!(true);
                }
                manifest.description = "从字体文件导入。使用后整个界面都换成它，缺少的字由主题的字体补上。".into();
                user_plugins::write_user_plugin_file(&self.plugins_dir, &rel, &serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?)?;
                self.reload_user_plugins();
                if apply {
                    self.activate_plugin(&id);
                }
                self.save_choices();
                Ok(format!("已导入字体「{}」", names.name))
            }
        }
    }
}
fn kind(path: &Path) -> Option<&'static str> {
    let ending = path.extension()?.to_str()?.to_ascii_lowercase();
    ["ttf", "otf", "ttc"].into_iter().find(|k| *k == ending)
}
