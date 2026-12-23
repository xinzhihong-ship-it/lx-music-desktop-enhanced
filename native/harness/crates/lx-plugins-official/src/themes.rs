//! The themes of the original: an accent, and for some a picture behind the window.
use super::*;

/// id, name, dark, accent, tint, picture, how much of the picture is covered
const ALL: [(&str, &str, bool, &str, u8, &str, u8); 17] = [
    ("easy-light", "Easy · 晨光", false, "#39654C", 35, "", 0),
    ("easy-dark", "Easy · 夜色", true, "#9EBE99", 55, "", 0),
    ("green", "绿意盎然", false, "#4DAF7C", 80, "", 0),
    ("blue", "蓝田生玉", false, "#3498DB", 80, "", 0),
    ("blue-plus", "蛋雅深蓝", false, "#4D83AF", 80, "", 0),
    ("orange", "橙黄橘绿", false, "#F5AB35", 80, "", 0),
    ("red", "热情似火", false, "#D64541", 80, "", 0),
    ("pink", "粉装玉琢", false, "#F1828D", 80, "", 0),
    ("purple", "重斤球紫", false, "#9B59B6", 80, "", 0),
    ("grey", "灰常美丽", false, "#6C7A89", 80, "", 0),
    ("ming", "青出于黑", false, "#336E7B", 80, "", 0),
    ("blue2", "清热板蓝", false, "#4F62D0", 80, "", 0),
    ("black", "黑灯瞎火", true, "#969696", 0, "moon", 45),
    ("mid-autumn", "月里嫦娥", false, "#4A3752", 60, "autumn", 82),
    ("leaf", "木叶之村", false, "#5790A7", 60, "leaf", 76),
    ("china-ink", "近墨者黑", false, "#2F2F2F", 0, "ink", 74),
    ("happy-new-year", "新年快乐", false, "#C0392B", 50, "new-year", 66),
];

pub(super) fn manifests(platforms: &[String]) -> impl Iterator<Item = PluginManifest> + '_ {
    ALL.iter().map(|&(id, name, dark, accent, tint, picture, dim)| {
        let mut config = json!({ "dark": dark, "accent": accent, "tint": tint });
        if !picture.is_empty() {
            config["picture"] = format!("builtin:{picture}").into();
            config["dim"] = dim.into();
        }
        PluginManifest {
            id: format!("theme.lx-{id}"),
            name: name.into(),
            version: "1.0.0".into(),
            group: PluginGroup::Theme,
            runtime: PluginRuntime::NativeBuiltin,
            author: "LX Official".into(),
            description: if picture.is_empty() { "原版配色。".into() } else { "原版配色，带背景图片。".into() },
            provides: vec!["ui.theme".into()],
            requires: vec![],
            permissions: vec![Permission::Pure],
            platforms: platforms.to_vec(),
            editable: false,
            source_path: None,
            config,
        }
    })
}
pub(super) fn picture(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "moon" => include_bytes!("../assets/themes/moon.jpg"),
        "autumn" => include_bytes!("../assets/themes/autumn.jpg"),
        "leaf" => include_bytes!("../assets/themes/leaf.jpg"),
        "ink" => include_bytes!("../assets/themes/ink.jpg"),
        "new-year" => include_bytes!("../assets/themes/new-year.jpg"),
        _ => return None,
    })
}
#[test]
fn every_picture_is_there() {
    for (.., name, _) in ALL {
        assert!(name.is_empty() || picture(name).is_some(), "{name}");
    }
}
