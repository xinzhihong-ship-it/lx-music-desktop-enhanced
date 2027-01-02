//! Which theme is in use, themes of the user's own, and the pictures behind the window.
use super::*;
use lx_contract::{edit_theme, simple, theme_of, AppearanceAction, AppearanceDto, ThemeCardDto};
use serde_json::Value;

/// Kept with the choice of plugins.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub(crate) struct Halves {
    pub follow: bool,
    pub light: String,
    pub dark: String,
}
impl Default for Halves {
    fn default() -> Self {
        Self { follow: false, light: "theme.apple-light".into(), dark: "theme.apple-dark".into() }
    }
}
const PICTURE_LIMIT: u64 = 40 * 1024 * 1024;
const FILM_LIMIT: u64 = 300 * 1024 * 1024;

/// Whether a file begins like the videos that can stand behind the window.
fn is_film(path: &str) -> std::io::Result<bool> {
    let mut head = [0; 12];
    std::io::Read::read_exact(&mut std::fs::File::open(path)?, &mut head)?;
    Ok(head[4..8] == *b"ftyp" || head[..4] == [0x1A, 0x45, 0xDF, 0xA3])
}

impl Kernel {
    fn theme(&self, id: &str) -> Option<&PluginRecord> {
        self.records.get(id).filter(|r| r.manifest.group == PluginGroup::Theme && !matches!(r.security, SecurityLevel::Blocked(_)))
    }
    fn active_theme_id(&self) -> String {
        self.records.values().find(|r| r.manifest.group == PluginGroup::Theme && r.active).map(|r| r.manifest.id.clone()).unwrap_or_default()
    }
    fn own_theme(&self, id: &str) -> Option<&PluginRecord> {
        self.theme(id).filter(|r| !self.builtin_ids.contains(id) && r.manifest.source_path.is_some())
    }
    pub fn active_theme(&self) -> ThemeTokens {
        self.dressed(self.theme(&self.active_theme_id()).and_then(|r| theme_of(&r.manifest.config)).unwrap_or_default())
    }
    /// The colours of the lyrics page, if the theme in use has its own.
    pub(crate) fn theme_lyric(&self) -> Option<lx_contract::LyricLook> {
        theme_of(&self.theme(&self.active_theme_id())?.manifest.config)?.lyric
    }
    pub(crate) fn keep_theme_lyric(&mut self, look: lx_contract::LyricLook) -> Result<(), String> {
        self.change_appearance(AppearanceAction::Edit { theme: serde_json::json!({ "lyric": look }) }).map(drop)
    }
    pub(crate) fn appearance(&self) -> AppearanceDto {
        let of = |id: &str| self.theme(id).and_then(|r| theme_of(&r.manifest.config)).unwrap_or_default();
        // A browser that follows its own system takes these from the half it shows, whatever is in use here.
        let usual = self.kept_layout().lyric_look();
        let half = |id: &str| {
            let theme = self.dressed(of(id));
            ThemeTokens { lyric: Some(theme.lyric.clone().unwrap_or_else(|| usual.clone())), ..theme }
        };
        let active = self.active_theme_id();
        let mut themes: Vec<ThemeCardDto> = self.records.values().filter(|r| self.theme(&r.manifest.id).is_some()).filter_map(|r| {
            let t = theme_of(&r.manifest.config)?;
            Some(ThemeCardDto {
                id: r.manifest.id.clone(),
                name: r.manifest.name.clone(),
                dark: t.dark,
                canvas: t.bg_canvas,
                sidebar: t.bg_sidebar,
                accent: t.accent,
                picture: !t.picture.is_empty(),
                own: self.own_theme(&r.manifest.id).is_some(),
            })
        }).collect();
        // The official ones in the order they are listed, then the user's.
        let place = |id: &str| self.builtin_manifests.iter().position(|m| m.id == id).unwrap_or(usize::MAX);
        themes.sort_by_key(|t| place(&t.id));
        AppearanceDto {
            follow: self.halves.follow,
            light_theme: half(&self.halves.light),
            dark_theme: half(&self.halves.dark),
            fonts: self.own_fonts(),
            light: self.halves.light.clone(),
            dark: self.halves.dark.clone(),
            themes: Arc::new(themes),
            edited: self.own_theme(&active).map(|r| simple(&of(&active), &r.manifest.config)).unwrap_or_default(),
            active,
        }
    }
    /// The theme becomes the choice for its half.
    fn remember_theme(&mut self, id: &str) {
        let Some(theme) = self.theme(id).and_then(|r| theme_of(&r.manifest.config)) else { return };
        *if theme.dark { &mut self.halves.dark } else { &mut self.halves.light } = id.to_owned();
    }
    /// After another theme was activated in whatever way.
    pub(crate) fn theme_chosen(&mut self) {
        let id = self.active_theme_id();
        self.remember_theme(&id);
        self.settle_theme();
    }
    /// Light or dark as the system has it.
    pub(crate) fn settle_theme(&mut self) {
        let now = self.active_theme().dark;
        let dark = self.system_dark.unwrap_or(now);
        if !self.halves.follow || dark == now {
            return;
        }
        let id = if dark { &self.halves.dark } else { &self.halves.light }.clone();
        if self.theme(&id).is_some() {
            self.activate_plugin(&id);
        }
    }
    /// The picture of a theme as a file of its own.
    pub fn theme_picture(&self, id: &str) -> Option<Vec<u8>> {
        let picture = self.theme(id)?.manifest.config["picture"].as_str()?.to_owned();
        match picture.strip_prefix("builtin:") {
            Some(name) => self.runtime.as_ref()?.asset(name).map(<[u8]>::to_vec),
            None if security::is_safe_plugin_relpath(&picture) => std::fs::read(self.plugins_dir.join(picture)).ok(),
            None => None,
        }
    }
    /// The file of a background that moves.
    pub fn theme_film(&self, id: &str) -> Option<(std::path::PathBuf, &'static str)> {
        let picture = self.theme(id)?.manifest.config["picture"].as_str()?;
        let mime = lx_contract::moving(picture)?.1;
        security::is_safe_plugin_relpath(picture).then(|| (self.plugins_dir.join(picture), mime))
    }
    /// The first frame of a background that moves, as a file.
    pub fn theme_still(&self, id: &str) -> Option<Vec<u8>> {
        self.runtime.as_ref()?.picture(&self.theme_picture(id)?)
    }
    fn write_theme(&mut self, id: &str, change: impl FnOnce(&mut PluginManifest) -> Result<(), String>) -> Result<(), String> {
        let mut manifest = self.own_theme(id).ok_or("官方主题不能直接修改，请先新建一个主题")?.manifest.clone();
        change(&mut manifest)?;
        let rel = manifest.source_path.clone().ok_or("主题没有文件")?;
        let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        user_plugins::write_user_plugin_file(&self.plugins_dir, &rel, &json)?;
        if let Some(record) = self.records.get_mut(id) {
            record.manifest = manifest;
        }
        self.last_plugins_fingerprint = compute_dir_fingerprint(&self.plugins_dir);
        Ok(())
    }
    pub(crate) fn change_appearance(&mut self, action: AppearanceAction) -> Result<String, String> {
        let active = self.active_theme_id();
        let mut news = String::from("ok");
        match action {
            AppearanceAction::System { dark } => {
                if self.system_dark.replace(dark) != Some(dark) {
                    self.settle_theme();
                }
                return Ok(news);
            }
            AppearanceAction::Use { id } => {
                self.theme(&id).ok_or("没有这个主题")?;
                self.remember_theme(&id);
                if self.halves.follow {
                    // The other half is chosen without showing it.
                    let dark = self.system_dark.unwrap_or(self.active_theme().dark);
                    let shown = if dark { &self.halves.dark } else { &self.halves.light }.clone();
                    self.activate_plugin(&shown);
                } else {
                    self.activate_plugin(&id);
                }
            }
            AppearanceAction::Follow { on } => {
                self.halves.follow = on;
                self.settle_theme();
            }
            AppearanceAction::New { name } => {
                let config = simple(&self.active_theme(), self.theme(&active).map_or(&Value::Null, |r| &r.manifest.config));
                let n = self.records.values().filter(|r| r.manifest.id.starts_with("user.theme.my-")).count() + 1;
                let name = Some(name.trim()).filter(|n| !n.is_empty()).map_or_else(|| format!("我的主题 {n}"), |n| n.chars().take(24).collect());
                let (id, _) = user_plugins::scaffold_user_plugin(&self.plugins_dir, "theme", "", &name, "")?;
                self.reload_user_plugins();
                self.write_theme(&id, |m| {
                    m.config = config;
                    Ok(())
                })?;
                self.activate_plugin(&id);
                self.remember_theme(&id);
                news = format!("已新建「{name}」");
            }
            AppearanceAction::Edit { mut theme } => {
                // On begins with what is on screen, off leaves the lyrics page to the layout again.
                match theme.get("lyric").and_then(Value::as_bool) {
                    Some(true) => theme["lyric"] = serde_json::to_value(self.active_layout().lyric_look()).map_err(|e| e.to_string())?,
                    Some(false) => theme["lyric"] = Value::Null,
                    None => {}
                }
                let now = self.active_theme();
                let before = now.dark;
                // A theme that names every colour leaves nothing to work out from these.
                let derives = theme.as_object().is_some_and(|t| t.iter().any(|(k, v)| v.is_null() && k != "lyric" || k == "tint" || k == "dark"));
                self.write_theme(&active, |m| {
                    let mut config = if derives && m.config.get("text_muted").is_some() { simple(&now, &m.config) } else { m.config.clone() };
                    edit_theme(&mut config, &theme)?;
                    m.config = config;
                    Ok(())
                })?;
                if self.active_theme().dark != before {
                    let back = if before { &mut self.halves.dark } else { &mut self.halves.light };
                    if *back == active {
                        *back = if before { Halves::default().dark } else { Halves::default().light };
                    }
                    // Following the system would take the theme away from under the editor.
                    if std::mem::take(&mut self.halves.follow) {
                        news = "已停止跟随系统深浅色".into();
                    }
                }
                self.remember_theme(&active);
            }
            AppearanceAction::Rename { name } => {
                let name: String = name.trim().chars().take(24).collect();
                if name.is_empty() {
                    return Err("请输入主题名称".into());
                }
                self.write_theme(&active, |m| {
                    m.name = name;
                    Ok(())
                })?;
            }
            AppearanceAction::Picture { path } => {
                self.own_theme(&active).ok_or("官方主题不能直接修改，请先新建一个主题")?;
                let picture = if path.trim().is_empty() {
                    None
                } else {
                    let trouble = |e: std::io::Error| format!("无法读取这个文件: {e}");
                    let size = std::fs::metadata(&path).map_err(trouble)?.len();
                    let film = lx_contract::moving(&path).filter(|m| m.1.starts_with("video/")).map(|m| m.0);
                    let (raw, ending) = if let Some(ending) = film {
                        if size > FILM_LIMIT {
                            return Err("视频不能超过 300 MB".into());
                        }
                        if !is_film(&path).map_err(trouble)? {
                            return Err("无法打开这个视频，请使用 MP4、WebM 或 MOV".into());
                        }
                        (None, ending)
                    } else {
                        if size > PICTURE_LIMIT {
                            return Err("图片不能超过 40 MB".into());
                        }
                        let raw = std::fs::read(&path).map_err(trouble)?;
                        let runtime = self.runtime.as_ref().ok_or("无法处理图片")?;
                        let still = runtime.picture(&raw).ok_or("无法打开这张图片，请使用 JPG、PNG、WebP 或 GIF")?;
                        // Frames stay as they are.
                        runtime.frames(&raw).map_or((Some(still), "jpg"), |ending| (Some(raw), ending))
                    };
                    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                    let rel = format!("themes/pictures/{}-{stamp}.{ending}", active.rsplit('.').next().unwrap_or("theme"));
                    let full = self.plugins_dir.join(&rel);
                    std::fs::create_dir_all(full.parent().unwrap_or(&self.plugins_dir)).and_then(|()| match raw {
                        Some(raw) => std::fs::write(&full, raw),
                        None => std::fs::copy(&path, &full).map(drop),
                    }).map_err(|e| format!("无法保存背景: {e}"))?;
                    Some(rel)
                };
                let old = self.records.get(&active).and_then(|r| r.manifest.config["picture"].as_str()).map(str::to_owned);
                self.write_theme(&active, |m| {
                    match picture {
                        Some(rel) => m.config["picture"] = rel.into(),
                        None => {
                            m.config.as_object_mut().map(|c| c.remove("picture"));
                        }
                    }
                    Ok(())
                })?;
                self.drop_picture(old);
            }
            AppearanceAction::Remove { id } => {
                let manifest = self.own_theme(&id).ok_or("官方主题不能删除")?.manifest.clone();
                user_plugins::remove_user_plugin_file(&self.plugins_dir, manifest.source_path.as_deref().unwrap_or_default())?;
                self.reload_user_plugins();
                self.drop_picture(manifest.config["picture"].as_str().map(str::to_owned));
                for (half, usual) in [(&mut self.halves.light, Halves::default().light), (&mut self.halves.dark, Halves::default().dark)] {
                    if *half == id {
                        *half = usual;
                    }
                }
                if active == id {
                    let next = if manifest.config["dark"] == true { &self.halves.dark } else { &self.halves.light }.clone();
                    self.activate_plugin(&next);
                }
                news = format!("已删除「{}」，文件保留在插件目录的 .removed 文件夹", manifest.name);
            }
        }
        // The choice also shows where no plugin changed.
        let _ = &mut *self.records;
        self.save_choices();
        if news != "ok" {
            self.set_notice(news.clone());
        }
        Ok(news)
    }
    /// A picture no theme uses any more goes where removed plugins go.
    fn drop_picture(&mut self, picture: Option<String>) {
        let Some(rel) = picture.filter(|p| p.starts_with("themes/pictures/")) else { return };
        if !self.records.values().any(|r| r.manifest.config["picture"].as_str() == Some(&rel)) {
            let _ = user_plugins::remove_user_plugin_file(&self.plugins_dir, &rel);
        }
    }
}
