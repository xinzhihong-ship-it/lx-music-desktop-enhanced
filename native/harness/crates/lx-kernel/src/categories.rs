//! Groups the user makes in the plugin centre. They only sort what is shown: a plugin in one stays in
//! its own group and works as before.
use crate::{Kernel, PluginRecord};
use lx_contract::{CategoryAction, PluginCategory, PluginGroup, SidebarGroupSummary};

const LONGEST: usize = 24;

/// Plugins of the player stay where they are described, and sources have a page of their own.
fn movable(rec: &PluginRecord) -> bool {
    !rec.built_in && rec.manifest.group != PluginGroup::Source
}

impl Kernel {
    pub(crate) fn change_categories(&mut self, action: CategoryAction) -> Result<String, String> {
        let message = match action {
            CategoryAction::New { name, plugins } => {
                let name = self.free_name(&name, "")?;
                let n = (1..).find(|n| !self.categories.iter().any(|c| c.id == format!("my:{n}"))).unwrap_or(1);
                let plugins = plugins.into_iter().filter(|p| self.records.contains_key(p)).collect();
                self.categories.push(PluginCategory { id: format!("my:{n}"), name: name.clone(), plugins });
                format!("已新建分类「{name}」")
            }
            CategoryAction::Rename { id, name } => {
                let name = self.free_name(&name, &id)?;
                self.category(&id)?.name = name;
                "ok".into()
            }
            CategoryAction::Remove { id } => {
                let name = self.category(&id)?.name.clone();
                self.categories.retain(|c| c.id != id);
                format!("已删除分类「{name}」，里面的插件不受影响")
            }
            CategoryAction::Put { id, plugin_id, on } => {
                if on && !self.records.contains_key(&plugin_id) {
                    return Err("插件不存在".into());
                }
                let inside = &mut self.category(&id)?.plugins;
                inside.retain(|p| *p != plugin_id);
                if on {
                    inside.push(plugin_id);
                }
                "ok".into()
            }
            CategoryAction::Move { plugin_id, to } => {
                let rec = self.records.get(&plugin_id).ok_or("插件不存在")?;
                if !movable(rec) {
                    return Err("内置插件和音源留在原来的分类里".into());
                }
                let (name, own) = (rec.manifest.name.clone(), rec.manifest.group.id());
                if to.is_empty() || to == own {
                    self.places.remove(&plugin_id);
                } else {
                    let there = self.views().groups.iter().any(|g| g.id == to && !g.own);
                    if !there || to == PluginGroup::Source.id() {
                        return Err("不能移到这个分类".into());
                    }
                    self.places.insert(plugin_id.clone(), to);
                }
                let place = PluginGroup::from_id(&self.place_of(&self.records[&plugin_id])).label_zh();
                format!("「{name}」已移到「{place}」")
            }
        };
        self.save_choices();
        Ok(message)
    }
    /// The group a plugin is shown in: the one the user moved it to, or its own.
    pub(crate) fn place_of(&self, rec: &PluginRecord) -> String {
        self.places.get(&rec.manifest.id).filter(|_| movable(rec)).cloned().unwrap_or_else(|| rec.manifest.group.id())
    }
    fn category(&mut self, id: &str) -> Result<&mut PluginCategory, String> {
        self.categories.iter_mut().find(|c| c.id == id).ok_or_else(|| "分类不存在".into())
    }
    /// The name without blanks around it, unless another group has it already.
    fn free_name(&self, name: &str, own: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("请填写分类名称".into());
        }
        if name.chars().count() > LONGEST {
            return Err(format!("分类名称最多 {LONGEST} 个字"));
        }
        if self.views().groups.iter().any(|g| g.label == name && g.id != own) {
            return Err(format!("已经有「{name}」这个分类了"));
        }
        Ok(name.into())
    }
    /// As they stand below the groups of the player. Plugins that are gone are left out, not forgotten.
    pub(crate) fn own_groups(&self) -> impl Iterator<Item = SidebarGroupSummary> + '_ {
        self.categories.iter().map(|c| {
            let inside: Vec<_> = c.plugins.iter().filter_map(|id| self.records.get(id)).collect();
            SidebarGroupSummary {
                id: c.id.clone(),
                label: c.name.clone(),
                short_label: c.name.clone(),
                exclusive: false,
                total_count: inside.len(),
                enabled_count: inside.iter().filter(|r| r.enabled).count(),
                active_names: inside.iter().filter(|r| r.active).map(|r| r.manifest.name.clone()).collect(),
                own: true,
                plugins: inside.iter().map(|r| r.manifest.id.clone()).collect(),
            }
        })
    }
}
