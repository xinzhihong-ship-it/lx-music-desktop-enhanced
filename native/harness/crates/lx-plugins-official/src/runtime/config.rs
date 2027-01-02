//! What the files of the built-in plugins hold: the same settings the pages of the player change, and
//! some limits that only stand there. Everything goes through the commands of the settings, so both
//! ways are checked alike.
use super::*;
use lx_contract::{CloudAction, DesktopLyricAction, DesktopLyricDto, DownloadAction, DownloadSettingsDto, ListsAction, OptionsAction, OptionsDto, SongKeyAction, SoundAction, VideoAction};
use lx_runtime::limits::{self, Limit};
use serde_json::{Map, Value};

pub(super) const PREF: &str = "limits";

#[derive(Clone, Copy)]
enum Kind {
    Switch,
    Number(i64, i64),
    One(&'static [&'static str]),
    Text,
    /// Any of these, each once.
    Some(&'static [&'static str]),
    Texts,
    /// Ten gains.
    Bands,
}
#[derive(Clone, Copy)]
enum Place {
    Options,
    Download,
    Desktop,
    Limit(&'static Limit),
    /// Read and written below by its name.
    Own,
}
struct Field {
    key: &'static str,
    kind: Kind,
    place: Place,
    note: &'static str,
}
const fn field(key: &'static str, kind: Kind, place: Place, note: &'static str) -> Field {
    Field { key, kind, place, note }
}
const fn limit(limit: &'static Limit, note: &'static str) -> Field {
    Field { key: limit.key, kind: Kind::Number(limit.least as i64, limit.most as i64), place: Place::Limit(limit), note }
}

use Kind::*;
use Place::{Desktop as D, Download as L, Options as O, Own};
const LYRIC_MODES: &[&str] = &["single", "double", "translation", "flow", "steps", "tilt", "live"];
const SIDES: &[&str] = &["left", "center", "right"];
const RECORDS: &[&str] = &["both", "voice", "music", "split"];
const FORMATS: &[&str] = &["flac", "alac", "wav", "wavpack", "mp3", "aac"];

static RECORDER: [Field; 8] = [
    field("mic", Text, Own, "麦克风的名字，录音、K 歌的音高和听歌识曲都用它，空的时候跟随系统"),
    field("what", One(RECORDS), Own, "录什么：both 两者都录，voice 只录麦克风，music 只录播放器，split 分成两个文件"),
    field("source", One(&["player", "computer"]), Own, "音乐来自：player 只有播放器，computer 电脑的全部声音"),
    field("format", One(FORMATS), Own, "存成什么格式"),
    field("folder", Text, Own, "保存位置，要写完整路径，空的时候用下载目录里的「录音」文件夹"),
    field("voice", Number(0, 300), Own, "人声音量，百分比"),
    field("music", Number(0, 300), Own, "音乐音量，百分比"),
    field("ahead", Number(0, 500), Own, "人声比听到的提前多少毫秒，人声总是慢半拍时调大"),
];
static KEPT: [Field; 1] = [field("song_cache", Number(0, 1024 * 1024), O, "听过的平台歌曲最多占多少 MB，0 为不保存；改成 0 时清空已保存的")];
static PLAYING: [Field; 7] = [
    field("double_click", Switch, O, "列表里的歌曲用鼠标双击才播放。手指点按不受影响"),
    field("keep_position", Switch, O, "重新打开后从上次的位置继续"),
    field("prepare_next", Switch, O, "一首快放完时提前缓冲下一首"),
    field("retries", Number(0, 5), O, "播放失败时重试几次"),
    field("finish_song", Switch, O, "定时停止时先放完当前这首"),
    field("stop_on_unplug", Switch, O, "拔掉耳机等输出设备时暂停"),
    field("keep_awake", Switch, O, "播放时不让电脑睡眠"),
];
static MPV: [Field; 4] = [
    field("mpv_pure", Switch, O, "声音原样输出，不经过音效和音量平衡"),
    field("mpv_exclusive", Switch, O, "独占输出设备"),
    field("mpv_rate", Number(0, 768_000), O, "输出采样率，0 为跟随文件，其他值不低于 8000"),
    field("mpv_args", Texts, O, "附加参数，每项一个。MPV 程序的位置只能在这台电脑的设置里选"),
];
static EQUALIZER: [Field; 1] = [field("bands", Bands, Own, "31、62、125、250、500 Hz 和 1、2、4、8、16 kHz 十个频段的增益")];
static ROOMS: [Field; 3] = [
    field("room", Text, Own, "混响环境的名称，留空为关闭"),
    field("dry", Number(0, 500), Own, "原声音量（%）"),
    field("wet", Number(0, 500), Own, "环境音量（%）"),
];
static SURROUND: [Field; 3] = [
    field("on", Switch, Own, "开启环绕"),
    field("distance", Number(1, 30), Own, "声音离听者的距离，单位 0.1 米"),
    field("turn", Number(1, 36), Own, "转一圈用几秒"),
];
static PITCH: [Field; 2] = [
    field("percent", Number(50, 150), Own, "音调（%），100 为原调"),
    field("keep", Switch, Own, "倍速播放时保持原调"),
];
static CONVERTER: [Field; 3] = [
    field("convert", Switch, L, "无损歌曲下载完后自动转换"),
    field("format", One(FORMATS), L, "转换成什么格式"),
    field("delete_source", Switch, L, "转换后删除原文件"),
];
static LIBRARY: [Field; 3] = [
    field("add_first", Switch, Own, "新收藏的歌曲放在列表最前面"),
    field("show_platform", Switch, O, "在歌曲列表里标出来自哪个平台"),
    field("keep_tried", Switch, O, "在搜索、排行榜和歌单广场里点播的歌，自动加入「试听列表」"),
];
static SEARCHED: [Field; 2] = [
    field("history", Number(0, 50), O, "记住多少条搜索，0 为不记录"),
    field("clear_search", Switch, O, "离开搜索页时清空搜索框"),
];
static HOT: [Field; 2] = [
    field("hot_search", Switch, O, "在搜索页显示热门搜索"),
    limit(&limits::HOT_MINUTES, "隔几分钟更新一次"),
];
static INDEX: [Field; 1] = [field("song_index", Text, Own, "歌曲列表（JSON）的网址。访问令牌在设置的「播放」里填写，不会写进这个文件")];
static SCRIPTS: [Field; 7] = [
    limit(&limits::SCRIPT_MB, "每个音源最多用多少内存（MB），音源下次启动时生效"),
    limit(&limits::SCRIPT_ANSWER, "等音源回应最多几秒"),
    limit(&limits::SCRIPT_IDLE, "闲置几秒后释放内存"),
    field("scripts", Number(0, 255), O, "一首歌最多问几个音源，0 为全部"),
    field("steps", Some(&["script", "quality", "platform"]), O, "没有播放地址时按什么顺序尝试：换音源、降低音质、换平台"),
    field("strict_quality", Switch, O, "拿到的音质低于所选时算作失败"),
    field("source_update", One(&["auto", "tell", "off"]), O, "从网址导入的音源有新版本时：auto 自动更新；tell 只提醒；off 不检查"),
];
static LYRICS: [Field; 14] = [
    field("translation", Switch, Own, "显示翻译"),
    field("roman", Switch, Own, "显示罗马音"),
    field("swap_lyrics", Switch, O, "罗马音放在翻译上面"),
    field("traditional", Switch, O, "用繁体字显示歌词"),
    field("lyric_words", Switch, O, "逐字点亮"),
    field("lyric_sparks", Switch, O, "唱到「光」「星」这类字时发光"),
    field("lyric_view", One(&["scroll", "flow", "steps", "tilt", "sing"]), O, "歌词页的样式：滚动、流动、阶梯、倾诉、K 歌"),
    field("lyric_step", Number(10, 10_000), O, "每按一次，歌词提前或延后多少毫秒"),
    field("lyric_size", Number(70, 200), O, "歌词页的字号（%）"),
    field("sing_words", Number(60, 250), O, "K 歌和直播歌词下方那排字的大小（%）"),
    field("sing_band", Number(40, 200), O, "K 歌和直播歌词音高区的高度（%）"),
    field("lyric_align", One(SIDES), O, "歌词页的对齐方式"),
    field("lyric_awake", Switch, O, "打开歌词页并且正在播放时，屏幕保持常亮"),
    field("lyric_length", Switch, O, "歌词页进度条右边显示歌曲总时长，关闭时显示剩余时间"),
];
static OVERLAY: [Field; 22] = [
    field("mode", One(LYRIC_MODES), D, "单行、双行、翻译、流动、阶梯、倾诉、直播"),
    field("words", Switch, D, "逐字点亮"),
    field("vertical", Switch, D, "竖排"),
    field("align", One(SIDES), D, "对齐方式"),
    field("font", Text, D, "字体名称，留空为跟随播放器"),
    field("size", Number(12, 96), D, "字号"),
    field("gap", Number(0, 80), D, "行距"),
    field("color", Text, D, "未唱部分的颜色，写成 #RRGGBB"),
    field("played", Text, D, "已唱部分的颜色，留空为主题的强调色"),
    field("shadow", Text, D, "阴影颜色，留空为没有"),
    field("backdrop", Text, D, "窗口底色，录屏抠像用，留空为透明"),
    field("opacity", Number(10, 100), D, "不透明度（%）"),
    field("width", Number(240, 3000), D, "窗口长度"),
    field("locked", Switch, D, "锁定位置，鼠标可以穿过"),
    field("on_top", Switch, D, "保持在其他窗口上面"),
    field("raise", Switch, D, "每秒重新置顶，用来对付同样抢置顶的程序"),
    field("taskbar", Switch, D, "在任务栏显示"),
    field("fullscreen_hide", Switch, D, "其他程序全屏时隐藏"),
    field("pause_fade", Switch, D, "暂停时变淡"),
    field("pause_hide", Switch, D, "暂停时隐藏，继续播放时再出现"),
    field("hover_fade", Switch, D, "锁定后鼠标经过时变淡"),
    field("inside", Switch, D, "不超出屏幕"),
];
static OPEN_API: [Field; 3] = [
    field("api_on", Switch, O, "另开一个端口，供其他程序使用"),
    field("api_port", Number(1024, 65535), O, "端口"),
    field("api_lan", Switch, O, "局域网内的设备也能使用"),
];
static DOWNLOADS: [Field; 17] = [
    field("folder", Text, L, "下载目录的完整路径，留空为默认目录"),
    field("by_list", Switch, L, "每个歌单放进各自的文件夹"),
    field("name", Text, L, "文件命名方式，必须有「歌名」，还可以用「歌手」「专辑」等"),
    field("parallel", Number(1, 6), L, "同时下载几首"),
    field("skip_existing", Switch, L, "跳过已经有的文件"),
    field("other_source", Switch, L, "没有下载地址时换平台"),
    field("picture", Switch, L, "写入封面"),
    field("tag_lyrics", Switch, L, "把歌词写进歌曲文件"),
    field("tag_translation", Switch, L, "写进歌曲文件的歌词带翻译"),
    field("tag_roman", Switch, L, "写进歌曲文件的歌词带罗马音"),
    field("tag_words", Switch, L, "写进歌曲文件的歌词带逐字时间"),
    field("file_lyrics", Switch, L, "另存 LRC 歌词文件"),
    field("file_translation", Switch, L, "歌词文件带翻译"),
    field("file_roman", Switch, L, "歌词文件带罗马音"),
    field("file_words", Switch, L, "歌词文件带逐字时间"),
    field("gbk", Switch, L, "歌词文件用 GBK 编码，给老设备用"),
    limit(&limits::FILE_MB, "播放和下载时，一首歌的文件最大多少 MB"),
];
static RECOGNIZER: [Field; 1] = [limit(&limits::LISTEN, "录几秒声音。太短会认不准")];
static KEYS: [Field; 3] = [
    field("whole", Switch, Own, "整首歌只用一个调"),
    field("hand_over", Switch, Own, "把调性实时发给 Auto-Tune"),
    field("retune", Number(0, 100), Own, "Auto-Tune 修正的速度"),
];
static ISLAND: [Field; 1] = [field("island_open", Switch, O, "一直展开，不用把鼠标移上去")];
static VIDEO: [Field; 1] = [field("quality", One(&["auto", "8K", "4K", "1080p60", "1080p+", "1080p", "720p60", "720p", "480p", "360p"]), Own, "优先使用的画质")];
static DEVICES: [Field; 1] = [field("port", Number(1024, 65535), Own, "其他设备连接这台电脑用的端口")];
static CLOUD: [Field; 1] = [field("auto", Switch, Own, "自动同步歌单。地址和密码在设置的「连接与备份」里填写，不会写进这个文件")];
static LINK: [Field; 1] = [field("on", Switch, Own, "让 Folia 连接")];
static STAGE: [Field; 1] = [field("on", Switch, Own, "向 Folia 的歌词舞台推送")];
static MARKET: [Field; 5] = [
    field("market", Text, O, "插件市场的地址，一个 index.json 的网址。空的时候用默认的市场"),
    field("lines", Texts, O, "自己加的下载线路，也就是 GitHub 镜像站的地址，例如 https://ghproxy.net。也可以写成带 {url}，或者带 {repo}、{ref} 和 {path} 的样子"),
    field("lines_off", Texts, O, "不用的线路"),
    field("line_first", Text, O, "总是先试的线路。空的时候先试上次连上的"),
    field("plugin_update", One(&["auto", "tell", "off"]), O, "插件有新版本时：auto 自动更新，要更多权限的仍会先问；tell 先问用户；off 不检查"),
];
static UPDATE: [Field; 1] = [field("update", One(&["auto", "tell", "off"]), O, "有新版本时：auto 自动下载，退出时装好；tell 先问用户；off 不检查")];
static LINKS: [Field; 2] = [
    field("links", Switch, O, "用这个播放器打开 lxmusic:// 链接"),
    field("files", Switch, O, "双击歌曲文件时用这个播放器打开（Windows）"),
];
static CAR: [Field; 3] = [
    field("car", One(&["auto", "on", "off"]), O, "开车时用的大字界面。auto 由系统判断是不是车机"),
    field("title_lyric", Switch, O, "在系统显示歌名的地方显示正在唱的歌词，例如车载屏幕"),
    field("boot", Switch, O, "车机或手机开机后自动启动（安卓）"),
];
static TRAY: [Field; 7] = [
    field("close_to_tray", Switch, O, "关闭窗口时收到系统托盘"),
    field("tray_always", Switch, O, "窗口打开时也显示托盘图标（Windows）"),
    field("tray_icon", One(&["app", "origin", "white", "black", "auto"]), O, "托盘图标"),
    field("taskbar_progress", Switch, O, "在任务栏图标上显示播放进度（Windows）"),
    field("media_card", Switch, O, "在系统的媒体控制里显示歌曲（Windows）"),
    field("menu_bar", Switch, O, "在菜单栏显示图标（macOS）"),
    field("menu_lyric", Switch, O, "在菜单栏显示歌词（macOS）"),
];

fn fields(plugin: &str) -> Vec<&'static Field> {
    let one: &'static [Field] = match plugin {
        "audio.rust-native" | WEB_ENGINE => &PLAYING,
        "audio.mpv-adapter" => return PLAYING.iter().chain(&MPV).collect(),
        "dsp.equalizer" => &EQUALIZER,
        "dsp.rooms" => &ROOMS,
        "dsp.surround" => &SURROUND,
        "dsp.pitch" => &PITCH,
        "dsp.wav-converter" => &CONVERTER,
        "library.native-sqlite" => &LIBRARY,
        "library.search-history" => &SEARCHED,
        "library.hot-search" => &HOT,
        "source.song-index" => &INDEX,
        "source.lx-sandbox" => &SCRIPTS,
        "lyrics.karaoke-engine" => &LYRICS,
        "lyrics.desktop-overlay" => &OVERLAY,
        "lyrics.island" => &ISLAND,
        "integration.car" => &CAR,
        "audio.song-key" => &KEYS,
        "lyrics.recorder" => &RECORDER,
        "integration.open-api" => &OPEN_API,
        "integration.downloader" => &DOWNLOADS,
        "integration.recognizer" => &RECOGNIZER,
        "integration.video-stage" => &VIDEO,
        "integration.device-sync" => &DEVICES,
        "integration.webdav-sync" => &CLOUD,
        "integration.folia-link" => &LINK,
        "integration.folia-stage" => &STAGE,
        "integration.links" => &LINKS,
        "integration.plugin-market" => &MARKET,
        "integration.updater" => &UPDATE,
        "integration.tray-hotkeys" => &TRAY,
        lx_contract::SONG_CACHE => &KEPT,
        _ => &[],
    };
    one.iter().collect()
}

impl Field {
    /// The value as it is kept, or what is wrong with it.
    fn check(&self, value: &Value) -> Result<(), String> {
        let key = self.key;
        let names = |all: &[&str]| all.iter().map(|s| if s.is_empty() { "空" } else { s }).collect::<Vec<_>>().join("、");
        match self.kind {
            Switch if value.is_boolean() => Ok(()),
            Switch => Err(format!("「{key}」只能是 true 或 false")),
            Number(least, most) => match value.as_i64() {
                Option::Some(n) if (least..=most).contains(&n) => Ok(()),
                _ => Err(format!("「{key}」要是 {least} 到 {most} 之间的整数")),
            },
            One(all) if value.as_str().is_some_and(|v| all.contains(&v)) => Ok(()),
            One(all) => Err(format!("「{key}」只能是 {}", names(all))),
            Text if value.is_string() => Ok(()),
            Text => Err(format!("「{key}」要用引号写成文字")),
            Some(all) => {
                let list: Vec<&str> = value.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let right = value.as_array().is_some_and(|a| a.len() == list.len()) && list.iter().enumerate().all(|(i, v)| all.contains(v) && !list[..i].contains(v));
                if right { Ok(()) } else { Err(format!("「{key}」要写成列表，每项是 {} 之一，不能重复", names(all))) }
            }
            Texts if value.as_array().is_some_and(|a| a.iter().all(Value::is_string)) => Ok(()),
            Texts => Err(format!("「{key}」要写成列表，每项是一段文字")),
            Bands => {
                let right = value.as_array().is_some_and(|a| a.len() == 10 && a.iter().all(|v| v.as_i64().is_some_and(|v| (-15..=15).contains(&v))));
                if right { Ok(()) } else { Err(format!("「{key}」要写成 10 个数字的列表，每个在 -15 到 15 之间")) }
            }
        }
    }
    fn help(&self) -> String {
        let more = match self.kind {
            Switch => "true 或 false".into(),
            Number(least, most) => format!("{least} 到 {most}"),
            One(all) => all.join("、"),
            Some(all) => all.join("、"),
            Bands => "-15 到 15 dB".into(),
            Text | Texts => return self.note.into(),
        };
        format!("{}。可以写：{more}", self.note)
    }
}

/// Nothing is switched off for who edits the file: what it says counts once the plugin is on.
struct AllOn<'a>(&'a dyn PluginGate);
impl PluginGate for AllOn<'_> {
    fn is_plugin_enabled(&self, _: &str) -> bool {
        true
    }
    fn active_in_group(&self, group_id: &str) -> Option<String> {
        self.0.active_in_group(group_id)
    }
    fn lx_scripts(&self) -> Vec<lx_contract::ScriptInfo> {
        self.0.lx_scripts()
    }
    fn user_scripts(&self) -> Vec<lx_contract::UserScript> {
        self.0.user_scripts()
    }
}

pub(super) fn restore_limits(db: &Store) {
    let kept: Map<String, Value> = db.get(PREF).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    for l in limits::ALL {
        l.set(kept.get(l.key).and_then(Value::as_u64).unwrap_or(l.usual));
    }
}

pub(super) fn help(plugin: &str) -> Value {
    let all = fields(plugin);
    if all.is_empty() {
        return "这个模块没有可以调的参数，能改的是名称（name）和说明（description）".into();
    }
    Value::Object(all.iter().map(|f| (f.key.to_owned(), f.help().into())).collect())
}

pub(super) fn usual(plugin: &str) -> Value {
    let of = |f: &Field| match f.place {
        O => serde_json::to_value(OptionsDto::default()).ok()?.get(f.key).cloned(),
        L => serde_json::to_value(DownloadSettingsDto::default()).ok()?.get(f.key).cloned(),
        D => serde_json::to_value(DesktopLyricDto::default()).ok()?.get(f.key).cloned(),
        Place::Limit(l) => Option::Some(l.usual.into()),
        Own => Option::Some(match (plugin, f.key) {
            ("dsp.equalizer", _) => vec![0; 10].into(),
            ("dsp.rooms", "dry") => 100.into(),
            ("dsp.rooms", "wet") => 0.into(),
            ("dsp.surround", "distance") => 5.into(),
            ("dsp.surround", "turn") => 18.into(),
            ("dsp.pitch", "percent") => 100.into(),
            ("audio.song-key", "retune") => 20.into(),
            ("lyrics.recorder", key) => serde_json::to_value(lx_contract::RecordSettingsDto::default()).ok()?.get(key)?.clone(),
            ("integration.video-stage", _) => "auto".into(),
            ("integration.device-sync", _) => lx_runtime::sync::PORT.into(),
            ("dsp.rooms" | "source.song-index", _) => "".into(),
            ("dsp.pitch" | "library.native-sqlite" | "lyrics.karaoke-engine" | "integration.folia-link", _) => true.into(),
            _ => false.into(),
        }),
    };
    Value::Object(fields(plugin).iter().filter_map(|f| Option::Some((f.key.to_owned(), of(f)?))).collect())
}

impl OfficialRuntime {
    /// What the settings say now. Leaves out what cannot be known while the plugin is off.
    pub(super) fn config_of(&self, plugin: &str) -> Value {
        let all = fields(plugin);
        let has = |place: fn(&Place) -> bool| all.iter().any(|f| place(&f.place));
        let part = |wanted: bool, v: serde_json::Result<Value>| if wanted { v.unwrap_or_default() } else { Value::Null };
        let options = part(has(|p| matches!(p, O)), serde_json::to_value(&self.options));
        let download = part(has(|p| matches!(p, L)), serde_json::to_value(&self.downloads.settings));
        let desktop = part(has(|p| matches!(p, D)), serde_json::to_value(&self.desktop.settings));
        let of = |f: &Field| match f.place {
            O => options.get(f.key).cloned(),
            L => download.get(f.key).cloned(),
            D => desktop.get(f.key).cloned(),
            Place::Limit(l) => Option::Some(l.get().into()),
            Own => match (plugin, f.key) {
                ("dsp.equalizer" | "dsp.rooms" | "dsp.surround" | "dsp.pitch", _) => self.sound.value(plugin, f.key),
                ("library.native-sqlite", _) => Option::Some(self.add_first.into()),
                ("lyrics.karaoke-engine", "translation") => Option::Some(self.show_translation.into()),
                ("lyrics.karaoke-engine", _) => Option::Some(self.show_roman.into()),
                ("source.song-index", _) => Option::Some(self.options.song_index.clone().into()),
                ("audio.song-key", key) => self.song_key.setting(key),
                ("lyrics.recorder", key) => serde_json::to_value(&self.record.settings).ok().and_then(|v| v.get(key).cloned()),
                ("integration.video-stage", _) => Option::Some(match self.video.wanted() { "" => "auto", q => q }.into()),
                ("integration.device-sync", _) => self.devices.port().map(Into::into),
                ("integration.webdav-sync", _) => self.devices.auto().map(Into::into),
                ("integration.folia-link", _) => self.folia.wanted().map(|w| w.0.into()),
                ("integration.folia-stage", _) => self.folia.wanted().map(|w| w.1.into()),
                _ => None,
            },
        };
        Value::Object(all.iter().filter_map(|f| Option::Some((f.key.to_owned(), of(f)?))).collect())
    }

    /// Takes over what the user wrote. Checks all of it before anything changes.
    pub(super) fn set_config(&mut self, plugin: &str, changes: &Map<String, Value>, gate: &dyn PluginGate) -> Result<(), String> {
        let all = fields(plugin);
        for (key, value) in changes {
            let Option::Some(f) = all.iter().find(|f| f.key == key) else {
                let known = all.iter().map(|f| f.key).collect::<Vec<_>>().join("、");
                return Err(if known.is_empty() { format!("没有「{key}」这个参数，这个模块没有可以调的参数") } else { format!("没有「{key}」这个参数，可以用的有：{known}") });
            };
            f.check(value)?;
        }
        let gate = &AllOn(gate);
        let pick = |place: fn(&Place) -> bool| {
            let part: Map<String, Value> = all.iter().filter(|f| place(&f.place)).filter_map(|f| Option::Some((f.key.to_owned(), changes.get(f.key)?.clone()))).collect();
            (!part.is_empty()).then_some(Value::Object(part))
        };
        let (options, download, desktop) = (pick(|p| matches!(p, O)), pick(|p| matches!(p, L)), pick(|p| matches!(p, D)));
        if let Option::Some(settings) = options {
            self.handle(&KernelCommand::Options { action: OptionsAction::Set { settings } }, gate)?;
        }
        if let Option::Some(settings) = download {
            self.handle(&KernelCommand::Download { action: DownloadAction::Set { settings } }, gate)?;
        }
        if let Option::Some(settings) = desktop {
            self.handle(&KernelCommand::DesktopLyric { action: DesktopLyricAction::Set { settings } }, gate)?;
        }
        self.set_own(plugin, changes, gate)?;
        let limits: Vec<_> = all.iter().filter_map(|f| if let Place::Limit(l) = f.place { Option::Some((l, changes.get(f.key)?.as_u64()?)) } else { None }).collect();
        if !limits.is_empty() {
            limits.iter().for_each(|(l, value)| l.set(*value));
            let kept: Map<String, Value> = limits::ALL.iter().filter(|l| l.get() != l.usual).map(|l| (l.key.to_owned(), l.get().into())).collect();
            self.save_pref(PREF, &Value::Object(kept).to_string());
        }
        Ok(())
    }
    fn set_own(&mut self, plugin: &str, changes: &Map<String, Value>, gate: &dyn PluginGate) -> Result<(), String> {
        let on = |key: &str| changes.get(key).and_then(Value::as_bool);
        let number = |key: &str| changes.get(key).and_then(Value::as_u64);
        let text = |key: &str| changes.get(key).and_then(Value::as_str).map(str::to_owned);
        let mut todo = Vec::new();
        let mut sound = |action| todo.push(KernelCommand::Sound { action });
        match plugin {
            "dsp.equalizer" => {
                if let Option::Some(bands) = changes.get("bands").and_then(|b| serde_json::from_value(b.clone()).ok()) {
                    sound(SoundAction::Bands { bands });
                }
            }
            "dsp.rooms" => {
                let none = text("room").map_or(self.sound.value(plugin, "room") == Option::Some("".into()), |r| r.is_empty());
                if let Option::Some(id) = text("room") {
                    sound(SoundAction::Room { id });
                }
                let (dry, wet) = (number("dry").map(|v| v as u16), number("wet").map(|v| v as u16));
                if !none && (dry.is_some() || wet.is_some()) {
                    sound(SoundAction::Levels { dry, wet });
                }
            }
            "dsp.surround" => sound(SoundAction::Surround { on: on("on"), distance: number("distance").map(|v| v as u8), turn: number("turn").map(|v| v as u8) }),
            "dsp.pitch" => sound(SoundAction::Pitch { percent: number("percent").map(|v| v as u16), keep: on("keep") }),
            "library.native-sqlite" => todo.extend(on("add_first").map(|on| KernelCommand::Lists { action: ListsAction::AddFirst { on } })),
            "source.song-index" => todo.extend(text("song_index").map(|url| KernelCommand::Options { action: OptionsAction::Index { url, token: None } })),
            "lyrics.karaoke-engine" => {
                todo.extend(on("translation").filter(|on| *on != self.show_translation).map(|_| KernelCommand::ToggleLyricTranslation));
                todo.extend(on("roman").filter(|on| *on != self.show_roman).map(|_| KernelCommand::ToggleLyricRoman));
            }
            "integration.video-stage" => todo.extend(text("quality").map(|quality| KernelCommand::Video { action: VideoAction::Quality { quality } })),
            "integration.webdav-sync" => todo.extend(on("auto").map(|enabled| KernelCommand::Cloud { action: CloudAction::Auto { enabled } })),
            "audio.song-key" => {
                todo.extend(on("whole").map(|on| KernelCommand::SongKey { action: SongKeyAction::Whole { on } }));
                let (hand_over, retune) = (on("hand_over"), number("retune").map(|v| v as u8));
                if hand_over.is_some() || retune.is_some() {
                    todo.push(KernelCommand::SongKey { action: SongKeyAction::Set { hand_over, retune } });
                }
            }
            "lyrics.recorder" if !changes.is_empty() => todo.push(KernelCommand::Record { action: lx_contract::RecordAction::Set { settings: Value::Object(changes.clone()) } }),
            "integration.device-sync" => {
                if let Option::Some(port) = number("port") {
                    self.devices.set_port(port as u16)?;
                }
            }
            "integration.folia-link" | "integration.folia-stage" => {
                if let Option::Some(on) = on("on") {
                    let key = self.folia.choose(plugin == "integration.folia-link", on);
                    self.save_pref(key, if on { "true" } else { "false" });
                }
            }
            _ => {}
        }
        todo.iter().try_for_each(|c| self.handle(c, gate).map(drop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_plugin_says_what_its_file_holds() {
        let mut count = 0;
        for m in lx_kernel::PluginBundle::manifests(&crate::OfficialPresetBundle) {
            if !matches!(m.group.id().as_str(), "theme" | "layout" | "language" | "font") {
                let (usual, help) = (usual(&m.id), help(&m.id));
                assert_eq!(usual.as_object().unwrap().len(), fields(&m.id).len(), "{}", m.id);
                for f in fields(&m.id) {
                    f.check(&usual[f.key]).unwrap_or_else(|e| panic!("{}: {e}", m.id));
                    assert!(help[f.key].as_str().is_some_and(|h| h.chars().count() > 3), "{} {}", m.id, f.key);
                    count += 1;
                }
                assert_eq!(m.config, json!({}), "{}: its settings stand in this file", m.id);
            }
        }
        assert!(count > 80, "{count}");
    }

    #[test]
    fn a_wrong_value_is_explained() {
        let find = |plugin: &str, key: &str| fields(plugin).into_iter().find(|f| f.key == key).unwrap();
        assert!(find("integration.downloader", "parallel").check(&json!(9)).unwrap_err().contains("1 到 6"));
        assert!(find("integration.downloader", "parallel").check(&json!("3")).is_err());
        assert!(find("dsp.wav-converter", "format").check(&json!("ape")).unwrap_err().contains("flac"));
        assert!(find("source.lx-sandbox", "steps").check(&json!(["script", "script"])).is_err());
        assert!(find("dsp.equalizer", "bands").check(&json!([0, 0])).is_err());
    }
}
