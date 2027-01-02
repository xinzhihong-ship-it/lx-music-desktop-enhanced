//! Official plugins come with the player, but nobody has to keep them. One that is uninstalled is gone from
//! every list and does nothing. Since its code is part of the program, it is back at once, also without a network.
use super::*;

/// The player is silent without it: another engine needs a program or a browser.
const ENGINE: &str = "audio.rust-native";

impl Kernel {
    pub(super) fn can_go(&self, id: &str) -> Result<(), String> {
        let rec = self.records.get(id).filter(|r| r.built_in).ok_or("插件不存在")?;
        let group = &rec.manifest.group;
        if id == ENGINE {
            return Err(format!("「{}」要留着，没有它播放器就没有声音", rec.manifest.name));
        }
        let other = |r: &PluginRecord| r.manifest.group == *group && r.manifest.id != id && !matches!(r.security, SecurityLevel::Blocked(_));
        if group.is_exclusive() && !self.records.values().any(other) {
            return Err(format!("「{}」分类里至少要留一个插件", group.label_zh()));
        }
        Ok(())
    }
    /// Out of the lists. Files the user edited stay where they are.
    pub(super) fn put_away(&mut self, id: &str) {
        let Some(mut rec) = self.records.remove(id) else { return };
        if let Some(own) = self.builtin_manifests.iter().find(|m| m.id == id) {
            rec.manifest = own.clone();
        }
        (rec.enabled, rec.active, rec.is_overridden) = (false, false, false);
        rec.problem.clear();
        rec.asks.clear();
        self.uninstalled.insert(id.into(), rec);
    }
    pub(super) fn uninstall_official(&mut self, id: &str) -> Result<String, String> {
        self.can_go(id)?;
        let name = self.records[id].manifest.name.clone();
        // It ends its work the way it does when it is switched off.
        if self.records[id].enabled && !self.records[id].manifest.group.is_exclusive() {
            self.toggle_plugin(id);
            self.poll_runtime();
        }
        self.put_away(id);
        self.fill_groups(Vec::new());
        self.theme_chosen();
        self.save_choices();
        self.poll_runtime();
        self.log(format!("已卸载官方插件: {id}"));
        let news = format!("已卸载「{name}」，在插件市场里可以随时装回来");
        self.set_notice(news.clone());
        Ok(news)
    }
    /// It works again right away, unless only one of its kind can be in use.
    pub(super) fn install_official(&mut self, id: &str) -> Result<String, String> {
        let rec = self.uninstalled.remove(id).ok_or("插件不存在")?;
        self.reload_user_plugins();
        let exclusive = rec.manifest.group.is_exclusive();
        if !exclusive {
            self.activate_plugin(id);
        }
        self.save_choices();
        self.poll_runtime();
        self.log(format!("已装回官方插件: {id}"));
        let news = format!("已安装「{}」{}", rec.manifest.name, if exclusive { "，选用后生效" } else { "" });
        self.set_notice(news.clone());
        Ok(news)
    }
    /// The package of an official plugin says which one it is; the plugin itself is in the program.
    /// `None` if this is a package like any other.
    pub(super) fn official_package(&mut self, files: &[lx_contract::PackageFile]) -> Option<Result<String, String>> {
        #[derive(serde::Deserialize)]
        struct Id {
            id: String,
        }
        let read = |f: &lx_contract::PackageFile| serde_json::from_slice::<Id>(f.data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&f.data)).ok();
        let ids: Vec<String> = files.iter().filter(|f| f.path.ends_with(".plugin.json")).filter_map(read).map(|m| m.id).collect();
        // Changes of an official plugin do not come in packages.
        if ids.is_empty() || files.iter().any(|f| f.path.starts_with("overrides/")) || !ids.iter().all(|id| self.builtin_ids.contains(id)) {
            return None;
        }
        let gone: Vec<String> = ids.iter().filter(|id| self.uninstalled.contains_key(*id)).cloned().collect();
        let mut news = "这个官方插件已经安装了".to_owned();
        for id in gone {
            match self.install_official(&id) {
                Ok(said) => news = said,
                Err(e) => return Some(Err(e)),
            }
        }
        self.set_notice(news.clone());
        Some(Ok(news))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Two;
    impl PluginBundle for Two {
        fn manifests(&self) -> Vec<PluginManifest> {
            let one = |id: &str, group| PluginManifest {
                id: id.into(), name: id.into(), version: "1.0.0".into(), group, runtime: lx_contract::PluginRuntime::NativeBuiltin, author: "LX Official".into(), description: String::new(),
                provides: vec![], requires: vec![], permissions: vec![lx_contract::Permission::Pure], platforms: vec![], editable: true, source_path: None, config: serde_json::json!({}),
            };
            vec![one("theme.a", PluginGroup::Theme), one("theme.b", PluginGroup::Theme), one("dsp.x", PluginGroup::AudioDsp), one(ENGINE, PluginGroup::AudioEngine), one("audio.other", PluginGroup::AudioEngine)]
        }
    }
    fn start(dir: &Path) -> Kernel {
        let mut k = Kernel::new(dir.into());
        k.mount_bundle(&Two);
        k.reload_user_plugins();
        k.restore_choices();
        k
    }

    struct Looks;
    impl PluginBundle for Looks {
        fn manifests(&self) -> Vec<PluginManifest> {
            let mut one = Two.manifests().swap_remove(0);
            (one.group, one.config) = (PluginGroup::Layout, serde_json::to_value(LayoutTokens::default()).unwrap());
            let layouts = [COVERS, "layout.apple-music", "layout.classic-bottom"].map(|id| PluginManifest { id: id.into(), name: id.into(), ..one.clone() });
            layouts.into_iter().chain(Two.manifests().into_iter().take(1)).collect()
        }
    }
    /// A player from before the look with covers that could not be given it yet.
    fn older(name: &str, files: &[(&str, serde_json::Value)]) -> (PathBuf, impl Fn() -> Kernel) {
        let dir = std::env::temp_dir().join(format!("lx-look-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("overrides")).unwrap();
        for (path, what) in files {
            std::fs::write(dir.join(path), what.to_string()).unwrap();
        }
        let at = dir.clone();
        (dir, move || {
            let mut k = Kernel::new(at.clone());
            k.mount_bundle(&Looks);
            k.reload_user_plugins();
            k.restore_choices();
            k
        })
    }
    #[test]
    fn a_layout_that_is_chosen_stays_however_it_was_chosen() {
        let ways: [(&str, fn(&mut Kernel)); 4] = [
            ("activate", |k| { k.dispatch(KernelCommand::ActivatePlugin { plugin_id: "layout.classic-bottom".into() }).unwrap(); }),
            ("toggle", |k| { k.dispatch(KernelCommand::TogglePlugin { plugin_id: "layout.classic-bottom".into() }).unwrap(); }),
            ("back", |k| {
                k.put_away("layout.classic-bottom");
                k.dispatch(KernelCommand::ActivatePlugin { plugin_id: "layout.classic-bottom".into() }).unwrap();
            }),
            ("save", |k| { k.dispatch(KernelCommand::Layout { action: lx_contract::LayoutAction::Save { name: "我的".into() } }).unwrap(); }),
        ];
        for (name, choose) in ways {
            let (dir, start) = older(name, &[]);
            let mut k = start();
            k.activate_plugin("layout.apple-music");
            // As after a start on which the new look could not be written.
            k.old_look = true;
            choose(&mut k);
            let chosen = k.active_layout_id();
            assert_ne!(chosen, COVERS);
            assert_eq!(start().active_layout_id(), chosen, "{name}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    #[test]
    fn one_entry_takes_the_place_of_charts_and_playlists() {
        for (shown, want) in [([true, false], true), ([false, true], true), ([false, false], false)] {
            let items = serde_json::json!([{ "id": "library", "label": "曲库", "visible": true }, { "id": "home", "label": "主页", "visible": true },
                { "id": "songlist", "label": "歌单广场", "visible": shown[0] }, { "id": "charts", "label": "排行榜", "visible": shown[1] }]);
            let (dir, start) = older("found", &[]);
            let mut k = start();
            k.activate_plugin("layout.apple-music");
            let mut config = serde_json::to_value(lx_contract::LayoutTokens::default()).unwrap();
            config["sidebar_items"] = items;
            k.records.get_mut("layout.apple-music").unwrap().manifest.config = config;
            let sides = k.active_layout().sidebar_items;
            let of = |id: &str| sides.iter().position(|i| i.id == id).unwrap();
            // Right after the first page, wherever that stands, and the two are no entries of their own any more.
            assert_eq!((of("library"), of("discover"), sides[of("discover")].visible), (0, of("home") + 1, want));
            assert!(!sides[of("songlist")].visible && !sides[of("charts")].visible);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    #[test]
    fn a_layout_that_is_no_longer_the_usual_one_does_not_say_so() {
        let named = |name: &str| {
            let mut m = Looks.manifests().swap_remove(1);
            m.name = name.into();
            ("overrides/layout-apple-music.plugin.json", serde_json::to_value(m).unwrap())
        };
        for (file, shown) in [("layout.apple-music（默认）", "layout.apple-music"), ("我的（默认）", "我的（默认）"), ("我的", "我的")] {
            let (dir, start) = older("name", &[named(file)]);
            assert_eq!(start().records["layout.apple-music"].manifest.name, shown);
            let _ = std::fs::remove_dir_all(&dir);
        }
        // Only layouts were ever called so: another name with it is the user's.
        let mut theme = Two.manifests().swap_remove(0);
        theme.name += "（默认）";
        let (dir, start) = older("theme", &[("overrides/theme-a.plugin.json", serde_json::to_value(theme).unwrap())]);
        assert_eq!(start().records["theme.a"].manifest.name, "theme.a（默认）");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_official_plugin_goes_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("lx-official-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut k = start(&dir);
        let remove = |k: &mut Kernel, id: &str| k.dispatch(KernelCommand::RemoveUserPlugin { plugin_id: id.into() });
        k.activate_plugin("theme.a");
        remove(&mut k, "theme.a").unwrap();
        assert!(!k.records.contains_key("theme.a") && k.records["theme.b"].active, "another one takes its place");
        assert!(remove(&mut k, "theme.b").unwrap_err().contains("至少要留一个"));
        assert!(remove(&mut k, ENGINE).is_err() && remove(&mut k, "nobody").is_err());
        remove(&mut k, "dsp.x").unwrap();
        k.reload_user_plugins();
        assert!(!k.records.contains_key("dsp.x"), "reading the files again does not bring it back");

        let mut k = start(&dir);
        assert_eq!(k.uninstalled.keys().collect::<Vec<_>>(), ["dsp.x", "theme.a"], "nor does a new start");
        // From the market it works at once; of the themes one is chosen.
        k.dispatch(KernelCommand::Market { action: lx_contract::MarketAction::Install { id: "dsp.x".into() } }).unwrap();
        k.dispatch(KernelCommand::Market { action: lx_contract::MarketAction::Install { id: "theme.a".into() } }).unwrap();
        assert!(k.records["dsp.x"].enabled && !k.records["theme.a"].active && k.uninstalled.is_empty());
        // A switch somewhere else brings it back as well.
        remove(&mut k, "dsp.x").unwrap();
        k.dispatch(KernelCommand::TogglePlugin { plugin_id: "dsp.x".into() }).unwrap();
        assert!(k.records["dsp.x"].enabled);
        // So does its package. One with other plugins is a package like any other.
        remove(&mut k, "dsp.x").unwrap();
        let file = |id: &str| lx_contract::PackageFile { path: format!("a/{id}.plugin.json"), data: format!("{{\"id\":\"{id}\"}}").into_bytes() };
        assert!(k.official_package(&[file("dsp.x"), file("user.a.b")]).is_none() && k.official_package(&[]).is_none());
        k.official_package(&[file("dsp.x")]).unwrap().unwrap();
        assert!(k.records["dsp.x"].enabled);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
