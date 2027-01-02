//! Where every setting is: the same in the window, on the web, on phones and in cars.
use crate::ui::way;

/// The sections of the settings and the groups inside them, in the order they are shown. A platform leaves out what it does not have.
pub const TABS: [(&str, &str, &[&str]); 8] = [
    ("play", "播放", &["声音", "MPV", "音源", "视频", "播放", "无法播放时", "录音"]),
    ("lyrics", "歌词", &["歌词页", "歌词内容", "K 歌", "其他位置"]),
    ("desktop", "桌面歌词", &["桌面歌词", "样式", "窗口", "直播", "歌词岛"]),
    ("look", "外观", &["主题", "编辑主题", "界面样式", "文字", "预设"]),
    ("download", "下载", &["保存", "下载", "写进歌曲文件的内容", "歌词文件", "格式转换"]),
    ("keys", "快捷键", &["开关", "播放", "桌面歌词", "窗口", "修改"]),
    ("link", "连接与备份", &["连接", "开放 API", "网络", "数据", "Folia"]),
    ("general", "常规", &["启动与窗口", "手机与车机", "车机", "歌单", "搜索", "更新与插件", "关于"]),
];

/// The lines of each section few people ever need: they wait behind 「高级设置」 at its end. What begins with a space belongs to the line above it.
pub const ADVANCED: &str = include_str!("../assets/settings-advanced.tsv");
pub fn is_advanced(tab: &str, name: &str) -> bool {
    ADVANCED.lines().filter_map(|l| l.split_once('\t')).any(|(t, names)| t == tab && names.split('|').any(|n| n == name))
}

/// Words that mean the same when one looks for a setting, one family a line.
pub const WORDS: &str = include_str!("../assets/settings-words.tsv");
/// Whether all the words (lower case) are in the place or the text of a setting, and at least one in the text.
pub fn is_meant(words: &[String], place: &str, text: &str) -> bool {
    let (place, text) = (place.to_lowercase(), text.to_lowercase());
    let has = |hay: &str, word: &str| {
        hay.contains(word) || WORDS.lines().map(str::to_lowercase).any(|l| l.split('|').any(|w| w == word) && l.split('|').any(|w| hay.contains(w)))
    };
    words.iter().all(|w| has(&place, w) || has(&text, w)) && words.iter().any(|w| has(&text, w))
}

/// What stood elsewhere up to preview 13: the section and the group then, the section and the group now, and the lines
/// that went along. Plugins written for the old places still find them.
const MOVED: [(&str, &str, &str, &str, &[&str]); 18] = [
    ("外观", "歌词", "歌词", "歌词页", &["歌词页字号", "显示方式", "火花", "对齐", "逐字点亮", "频谱", "启动时全屏显示歌词"]),
    ("外观", "", "歌词", "歌词内容", &["显示繁体字", "罗马音放在译文上方", "歌词时间每次移动"]),
    ("外观", "", "歌词", "K 歌", &["K 歌下方的字", "音高区高度"]),
    ("外观", "", "歌词", "其他位置", &["在菜单栏显示歌词", "在车载屏幕上显示歌词"]),
    ("外观", "布局", "外观", "界面样式", &[]),
    ("外观", "窗口", "常规", "启动与窗口", &["启动方式", "关闭窗口时收到托盘", "托盘图标", "在任务栏图标上显示进度", "在系统媒体面板中显示"]),
    ("外观", "", "外观", "界面样式", &["动画"]),
    ("外观", "Windows 窗口", "常规", "启动与窗口", &[]),
    ("外观", "Mac 应用", "常规", "启动与窗口", &["在菜单栏显示图标", "在控制中心显示", "在程序坞图标上显示进度"]),
    ("外观", "启动", "常规", "启动与窗口", &[]),
    ("外观", "手机与车机", "常规", "手机与车机", &["车机模式", "开机后自动启动", "读取全部文件", "退出"]),
    ("外观", "插件", "常规", "更新与插件", &["插件中心"]),
    ("播放", "", "外观", "界面样式", &["显示歌曲的平台"]),
    ("播放", "歌单与搜索", "常规", "歌单", &["试听的歌自动加入「试听列表」", "不喜欢的歌曲", "新添加的歌曲"]),
    ("播放", "", "常规", "搜索", &["搜索记录", "显示热门搜索", "打开搜索页时定位到搜索框", "离开搜索页时清空搜索框"]),
    ("桌面歌词", "录音", "播放", "录音", &["录音插件已停用", "录什么", "麦克风", "音乐来自", "格式", "保存位置", "人声音量", "音乐音量", "人声提前"]),
    ("连接与备份", "", "播放", "音源", &["歌曲索引", "索引的访问令牌"]),
    ("连接与备份", "关于", "常规", "关于", &["声明", "软件更新", "有新版本时", "插件有新版本时", "音源有新版本时", "下载线路", "更新内容", "怎么更新", "不喜欢的歌曲", "导入本地音乐"]),
];

/// The place `at` means today. What has not moved stays as it is written.
pub fn moved(at: &str) -> String {
    let steps = way(at);
    // What follows the section, which may be written with or without 「设置」.
    let inside = |tab: &str| match steps[..] {
        ["设置", first, ref rest @ ..] | [first, ref rest @ ..] if first == tab => rest.to_vec(),
        _ => Vec::new(),
    };
    // A line that is named goes before the rest of its group.
    for (tab, _, new_tab, _, lines) in MOVED {
        let named = match inside(tab)[..] {
            [last] | [_, last] => Some(last),
            _ => None,
        };
        if let Some(last) = named.filter(|last| lines.contains(last)) {
            return format!("设置 › {new_tab} › {last}");
        }
    }
    for (tab, group, new_tab, new_group, _) in MOVED {
        match inside(tab)[..] {
            [last] if last == group => return format!("设置 › {new_tab} › {new_group}"),
            [of, last] if of == group => return format!("设置 › {new_tab} › {last}"),
            _ => {}
        }
    }
    // Inside a section some lines got a group of their own, or another name.
    match steps[..] {
        [.., "桌面歌词", "下方的字"] | [.., "桌面歌词", "直播", "下方的字"] => "设置 › 歌词 › K 歌下方的字".into(),
        [.., "桌面歌词", "音高区高度"] | [.., "桌面歌词", "直播", "音高区高度"] => "设置 › 歌词 › 音高区高度".into(),
        [.., "连接与备份", last] | [.., "连接与备份", "关于", last] if last.starts_with("LX Music 原生版") => format!("设置 › 常规 › {last}"),
        [.., "播放", "声音", "音源"] => "设置 › 播放 › 音源".into(),
        [.., "连接与备份", "连接方式"] => "设置 › 连接与备份 › 连接".into(),
        [.., "连接与备份", "连接方式" | "网络", last] if last.contains("API") || ["局域网内的设备也能使用", "端口"].contains(&last) => format!("设置 › 连接与备份 › {last}"),
        [.., "连接与备份", "连接方式", last] => format!("设置 › 连接与备份 › {last}"),
        _ => at.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advanced_lines_are_of_a_section() {
        assert!(ADVANCED.lines().all(|l| l.split_once('\t').is_some_and(|(tab, names)| TABS.iter().any(|t| t.0 == tab) && !names.contains(','))));
        assert!(is_advanced("play", "重试次数") && !is_advanced("play", "优先音质") && !is_advanced("look", "重试次数"));
    }
    #[test]
    fn settings_are_found_by_other_words() {
        let meant = |words: &str, place, text| is_meant(&words.split(' ').map(str::to_lowercase).collect::<Vec<_>>(), place, text);
        assert!(meant("歌词 大小", "歌词 歌词页", "歌词页字号") && meant("耳机", "播放 声音", "输出设备") && meant("mpv", "播放 声音", "MPV"));
        assert!(!meant("歌词", "歌词 歌词页", "频谱") && !meant("大小 mpv", "歌词", "歌词页字号"));
    }
    #[test]
    fn old_places_are_found_again() {
        for (old, new) in [
            ("设置 › 外观 › 歌词页字号", "设置 › 歌词 › 歌词页字号"),
            ("设置 › 外观 › 歌词", "设置 › 歌词 › 歌词页"),
            ("设置 > 外观 > 歌词 > 对齐", "设置 › 歌词 › 对齐"),
            ("设置 › 播放 › 歌单与搜索", "设置 › 常规 › 歌单"),
            ("设置 › 播放 › 歌单与搜索 › 搜索记录", "设置 › 常规 › 搜索记录"),
            ("设置 › 播放 › 声音 › 音源", "设置 › 播放 › 音源"),
            ("设置 › 桌面歌词 › 录音", "设置 › 播放 › 录音"),
            ("设置 › 连接与备份 › 连接方式 › 端口", "设置 › 连接与备份 › 端口"),
            ("设置 › 外观 › 窗口 › 动画", "设置 › 外观 › 动画"),
            ("设置 › 外观 › 窗口 › 托盘图标", "设置 › 常规 › 托盘图标"),
            ("设置 › 外观 › 窗口", "设置 › 常规 › 启动与窗口"),
            ("设置 › 外观 › Mac 应用 › 启动时全屏显示歌词", "设置 › 歌词 › 启动时全屏显示歌词"),
            ("设置 › 连接与备份 › 数据 › 导入本地音乐", "设置 › 常规 › 导入本地音乐"),
            ("设置 › 连接与备份 › LX Music 原生版 0.1.0", "设置 › 常规 › LX Music 原生版 0.1.0"),
            ("设置 › 桌面歌词 › 直播 › 下方的字", "设置 › 歌词 › K 歌下方的字"),
            ("设置 › 桌面歌词 › 直播 › 音高区高度", "设置 › 歌词 › 音高区高度"),
            ("设置 › 外观 › 布局", "设置 › 外观 › 界面样式"),
            // These are where they were.
            ("设置 › 外观 › 界面样式 › 布局", "设置 › 外观 › 界面样式 › 布局"),
            ("设置 › 桌面歌词 › 直播 › 背景", "设置 › 桌面歌词 › 直播 › 背景"),
            ("设置 › 外观 › 字体", "设置 › 外观 › 字体"),
            ("设置 › 播放 › 声音", "设置 › 播放 › 声音"),
            ("设置 › 播放 › 播放", "设置 › 播放 › 播放"),
            ("设置 › 桌面歌词 › 对齐", "设置 › 桌面歌词 › 对齐"),
            ("歌词 › 时间", "歌词 › 时间"),
            ("侧栏", "侧栏"),
        ] {
            assert_eq!(moved(old), new, "{old}");
        }
        // Every new place is one there is, and is not taken for an old one.
        for (.., tab, group, _) in MOVED {
            assert!(TABS.iter().any(|t| t.1 == tab && t.2.contains(&group)), "{tab} {group}");
        }
        for (_, tab, groups) in TABS {
            for group in groups {
                let at = format!("设置 › {tab} › {group}");
                assert_eq!(moved(&at), at);
            }
        }
    }
}
