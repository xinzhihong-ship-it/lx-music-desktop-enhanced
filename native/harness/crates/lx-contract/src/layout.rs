//! Where every part of the window stands: which places there are, which parts, and what a move changes.
use crate::{LayoutTokens, SidebarNavItem};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The ends and the middle of the playback bar, both ends of the quick bar, the foot of the sidebar,
/// the first page from top to bottom, and what is put away.
pub const LAYOUT_ZONES: [&str; 8] = ["left", "center", "right", "quick-left", "quick-right", "side", "home", "hidden"];
/// Every part that can be moved, its name and where it usually stands. Those of the first page stay there.
pub const LAYOUT_PARTS: [(&str, &str, &str); 16] = [
    ("controls", "播放控制", "left"),
    ("mode", "播放模式", "left"),
    ("speed", "播放速度", "left"),
    ("now", "正在播放", "center"),
    ("quality", "音质", "right"),
    ("lyrics", "桌面歌词", "right"),
    ("volume", "音量", "right"),
    ("queue", "播放列表", "right"),
    ("layout", "布局", "right"),
    ("sound", "音效", "quick-left"),
    ("sleep", "定时停止", "quick-right"),
    ("output", "播放位置", "quick-right"),
    ("mcp", "MCP", "quick-right"),
    ("recent", "最近播放", "home"),
    ("charts", "排行榜", "home"),
    ("songs", "歌曲", "home"),
];
fn usual(part: &str) -> Option<&'static str> {
    LAYOUT_PARTS.iter().find(|p| p.0 == part).map(|p| p.2)
}
fn fits(part: &str, zone: &str) -> bool {
    usual(part).is_some_and(|z| zone == "hidden" || (z == "home") == (zone == "home"))
}

/// What a page or an assistant wants from the layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum LayoutAction {
    /// Some fields of `LayoutTokens`, the others stay.
    Set { layout: serde_json::Value },
    /// Puts a part at this place of a zone, at its end without a place. The zone `free` is anywhere in the
    /// window: `x` and `y` go from 0 (left, top) to 1 (right, bottom).
    Move {
        part: String,
        zone: String,
        #[serde(default)]
        place: Option<usize>,
        #[serde(default)]
        x: f32,
        #[serde(default)]
        y: f32,
    },
    /// Keeps the layout under this name, as a plugin of its own that is used from then on.
    Save { name: String },
    /// Back to how the layout in use came.
    Reset,
}

impl LayoutTokens {
    /// The parts of a zone in their order.
    pub fn zone(&self, zone: &str) -> &[String] {
        self.slots.get(zone).map(Vec::as_slice).unwrap_or_default()
    }
    /// Whether a part is on screen somewhere.
    pub fn shows(&self, part: &str) -> bool {
        self.free.contains_key(part) || LAYOUT_ZONES.iter().any(|z| *z != "hidden" && self.zone(z).iter().any(|p| p == part))
    }
    /// Whatever a file says, every part is in exactly one place afterwards, and new ones where they usually are.
    pub fn settle(&mut self) {
        self.free.retain(|part, _| fits(part, "free"));
        for at in self.free.values_mut() {
            *at = at.map(|v| if v.is_finite() { v.clamp(0., 1.) } else { 0.5 });
        }
        let mut seen: Vec<String> = self.free.keys().cloned().collect();
        let mut slots = BTreeMap::new();
        for zone in LAYOUT_ZONES {
            let mut parts = self.slots.remove(zone).unwrap_or_default();
            parts.retain(|p| {
                let new = fits(p, zone) && !seen.contains(p);
                if new {
                    seen.push(p.clone());
                }
                new
            });
            slots.insert(zone.to_string(), parts);
        }
        for (part, _, zone) in LAYOUT_PARTS {
            if !seen.iter().any(|p| p == part) {
                slots.get_mut(zone).expect("a zone").push(part.into());
            }
        }
        self.slots = slots;
        // Layouts from before said it this way.
        if !self.show_charts_shelf {
            self.put("charts", "hidden", None);
        }
    }
    fn take(&mut self, part: &str) {
        self.free.remove(part);
        self.slots.values_mut().for_each(|parts| parts.retain(|p| p != part));
    }
    fn put(&mut self, part: &str, zone: &str, place: Option<usize>) {
        self.take(part);
        let parts = self.slots.entry(zone.into()).or_default();
        parts.insert(place.unwrap_or(usize::MAX).min(parts.len()), part.into());
    }
    pub fn put_part(&mut self, part: &str, zone: &str, place: Option<usize>, at: [f32; 2]) -> Result<(), String> {
        if usual(part).is_none() {
            return Err(format!("没有「{part}」这个部件"));
        }
        if zone == "free" && fits(part, zone) {
            self.take(part);
            self.free.insert(part.into(), at);
        } else if LAYOUT_ZONES.contains(&zone) && fits(part, zone) {
            self.put(part, zone, place);
        } else {
            return Err("这个部件不能放在那里".into());
        }
        if part == "charts" {
            self.show_charts_shelf = zone != "hidden";
        }
        self.settle();
        Ok(())
    }
    /// Takes over the fields of `change`. What makes no sense is an error, sizes are kept within bounds.
    pub fn with(&self, change: &serde_json::Value) -> Result<Self, String> {
        let change = change.as_object().ok_or("布局应为 JSON 对象")?;
        let mut all = serde_json::to_value(self).map_err(|e| e.to_string())?;
        for (key, value) in change {
            all[key] = value.clone();
        }
        let mut new: Self = serde_json::from_value(all).map_err(|e| format!("布局无效：{e}"))?;
        new.font_size = new.font_size.clamp(15, 18);
        new.font_weight = new.font_weight.clamp(300, 600).div_ceil(100) * 100;
        new.sidebar_width = new.sidebar_width.clamp(180, 320);
        new.row_height = new.row_height.clamp(38, 68);
        new.lists_shift = new.lists_shift.clamp(-900, 2000);
        if !["left", "right"].contains(&new.sidebar_position.as_str()) || !["top", "bottom"].contains(&new.transport_position.as_str()) {
            return Err("侧边栏只能在左侧或右侧，播放栏只能在顶部或底部".into());
        }
        if change.contains_key("slots") && !change.contains_key("show_charts_shelf") {
            new.show_charts_shelf = !new.zone("hidden").iter().any(|p| p == "charts");
        } else if new.show_charts_shelf && !self.show_charts_shelf {
            new.put("charts", "home", Some(1));
        }
        let mut items: Vec<SidebarNavItem> = Vec::new();
        for mut item in std::mem::take(&mut new.sidebar_items) {
            // Only pages there are, each once.
            if let Some(known) = crate::default_sidebar_items().into_iter().find(|i| i.id == item.id && items.iter().all(|o| o.id != i.id)) {
                item.label = match item.label.trim() {
                    "" => known.label,
                    label => label.chars().take(24).collect(),
                };
                items.push(item);
            }
        }
        new.sidebar_items = items;
        new.settle();
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn new() -> LayoutTokens {
        let mut l = LayoutTokens::default();
        l.settle();
        l
    }
    fn count(l: &LayoutTokens) -> usize {
        l.free.len() + l.slots.values().map(Vec::len).sum::<usize>()
    }
    #[test]
    fn every_part_has_one_place() {
        let mut l = new();
        assert_eq!((l.zone("left"), l.zone("home"), count(&l)), (&["controls", "mode", "speed"].map(String::from)[..], &["recent", "charts", "songs"].map(String::from)[..], LAYOUT_PARTS.len()));
        // A file with a part twice, one nobody knows, one of the first page elsewhere, and an older one without some.
        l.slots = [("left".to_string(), ["volume", "volume", "what", "recent"].map(String::from).to_vec()), ("side".into(), vec!["volume".into(), "mode".into()])].into();
        l.free = [("quality".to_string(), [2., f32::NAN]), ("songs".into(), [0., 0.])].into();
        l.settle();
        assert_eq!((l.zone("left"), l.zone("side"), count(&l)), (&["volume", "controls", "speed"].map(String::from)[..], &["mode".to_string()][..], LAYOUT_PARTS.len()));
        assert_eq!((l.free["quality"], l.free.len()), ([1., 0.5], 1));
    }
    #[test]
    fn parts_move() {
        let mut l = new();
        l.put_part("volume", "left", Some(1), [0.; 2]).unwrap();
        assert_eq!(l.zone("left"), ["controls", "volume", "mode", "speed"]);
        l.put_part("volume", "free", None, [0.25, 0.5]).unwrap();
        assert!(l.shows("volume") && !l.zone("left").contains(&"volume".to_string()));
        l.put_part("volume", "hidden", None, [0.; 2]).unwrap();
        assert!(!l.shows("volume"));
        assert!(l.put_part("recent", "left", None, [0.; 2]).is_err() && l.put_part("x", "left", None, [0.; 2]).is_err() && l.put_part("mode", "attic", None, [0.; 2]).is_err());
        l.put_part("charts", "hidden", None, [0.; 2]).unwrap();
        assert!(!l.show_charts_shelf);
        l.put_part("charts", "home", Some(0), [0.; 2]).unwrap();
        assert_eq!((l.zone("home"), l.show_charts_shelf), (&["charts", "recent", "songs"].map(String::from)[..], true));
        assert_eq!(count(&l), LAYOUT_PARTS.len());
    }
    #[test]
    fn changes_are_checked() {
        let l = new();
        let set = |v| l.with(&v);
        assert_eq!((l.font_weight, set(json!({ "font_weight": 500 })).unwrap().font_weight, set(json!({ "font_weight": 1 })).unwrap().font_weight), (400, 500, 300));
        assert_eq!((l.lists_shift, set(json!({ "lists_shift": -40 })).unwrap().lists_shift, set(json!({ "lists_shift": 90000 })).unwrap().lists_shift), (0, -40, 2000));
        let wide = set(json!({ "sidebar_width": 900, "sidebar_position": "right" })).unwrap();
        assert_eq!((wide.sidebar_width, wide.sidebar_position.as_str(), wide.row_height), (320, "right", l.row_height));
        assert!(set(json!({ "sidebar_position": "up" })).is_err() && set(json!([])).is_err() && set(json!({ "slots": 5 })).is_err());
        let hidden = set(json!({ "show_charts_shelf": false })).unwrap();
        assert_eq!(hidden.zone("hidden"), ["charts"]);
        assert_eq!(hidden.with(&json!({ "show_charts_shelf": true })).unwrap().zone("home"), ["recent", "charts", "songs"]);
        assert_eq!(hidden.with(&json!({ "slots": { "home": ["charts", "songs", "recent"] } })).unwrap().zone("home"), ["charts", "songs", "recent"]);
        let nav = set(json!({ "sidebar_items": [{ "id": "charts", "label": " " }, { "id": "charts", "label": "x" }, { "id": "bogus", "label": "x" }] })).unwrap();
        assert_eq!(nav.sidebar_items.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["排行榜"]);
        // What was saved reads back the same.
        assert_eq!(serde_json::from_value::<LayoutTokens>(serde_json::to_value(&wide).unwrap()).unwrap().slots, wide.slots);
    }
}
