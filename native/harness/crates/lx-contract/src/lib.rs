//! Pure capability contracts for the LX Harness microkernel.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod accounts;
mod appearance;
mod fonts;
mod effects;
mod fuzzy;
mod layout;
mod lists;
mod folia;
mod comments;
mod plaza;
mod queue;
mod wide;
mod desktop;
pub mod overlay;
pub mod scene;
pub mod karaoke;
mod options;
mod moving;
mod hotkeys;
pub mod lang;
mod lyric_finder;
mod sing;
pub mod jobs;
mod mpv;
mod lines;
mod update;
pub use update::*;
mod market;
mod song_key;
mod record;
pub mod settings;
mod search;
mod sound;
mod video;
pub mod memo;
mod sources;
/// Name of a music platform for people.
pub fn platform_name(source: &str) -> &'static str {
    match source {
        "wy" => "网易云音乐",
        "tx" => "QQ 音乐",
        "kg" => "酷狗音乐",
        "kw" => "酷我音乐",
        "mg" => "咪咕音乐",
        "bili" => "哔哩哔哩",
        "git" => "歌曲索引",
        "qs" => "汽水音乐",
        _ => ADDED.read().ok().and_then(|all| all.iter().find(|p| p.0 == source).map(|p| p.1)).unwrap_or("在线"),
    }
}
static ADDED: std::sync::RwLock<Vec<(&'static str, &'static str)>> = std::sync::RwLock::new(Vec::new());
/// The platforms of plugins, with their names.
pub fn name_platforms(all: Vec<(&'static str, &'static str)>) {
    if let Ok(mut added) = ADDED.write() {
        *added = all;
    }
}
mod recognize;
mod sync;
mod download;
pub use lang::LanguageDto;
pub use layout::*;
pub use lists::*;
pub use queue::*;
pub use accounts::*;
pub use effects::*;
pub use fuzzy::fuzzy;
pub use recognize::*;
pub use folia::*;
pub use comments::*;
pub use plaza::*;
pub use desktop::*;
pub use appearance::*;
pub use fonts::*;
pub use options::*;
pub use moving::*;
pub use hotkeys::*;
pub use lyric_finder::*;
pub use sing::*;
pub use jobs::{told_by_card, JobDto, TROUBLE, TROUBLE_FILE, TROUBLE_SOURCE, UNDO};
pub use mpv::*;
pub use lines::*;
pub use market::*;
pub use song_key::*;
pub use record::*;
mod scripts;
pub mod ui;
pub use ui::*;
pub use scripts::*;
pub use download::*;
pub use search::*;
pub use sound::*;
pub use video::*;
pub use memo::*;
pub use sources::*;
pub use sync::*;

/// The pictures of menu entries: how they begin, then the inside of an SVG of 24 by 24.
/// Endings of files with a song.
pub const SONG_FILES: [&str; 8] = ["mp3", "flac", "wav", "m4a", "ogg", "aac", "alac", "opus"];
pub const MENU_ICONS: &str = include_str!("../assets/menu-icons.tsv");

/// How to write plugins, for the plugin centre. A copy lies beside the plugins of the user.
pub const PLUGIN_GUIDE: &str = include_str!("../../../PLUGINS.zh-CN.md");

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginGroup {
    Theme,
    Layout,
    Library,
    AudioEngine,
    /// What decodes the videos of plugins.
    VideoEngine,
    /// The controls below them.
    VideoPlayer,
    AudioDsp,
    Source,
    Lyrics,
    Integration,
    Language,
    Font,
    Custom(String),
}

impl PluginGroup {
    pub fn built_in_all() -> &'static [PluginGroup] {
        &[
            PluginGroup::Theme,
            PluginGroup::Layout,
            PluginGroup::Library,
            PluginGroup::AudioEngine,
            PluginGroup::VideoEngine,
            PluginGroup::VideoPlayer,
            PluginGroup::AudioDsp,
            PluginGroup::Source,
            PluginGroup::Lyrics,
            PluginGroup::Integration,
            PluginGroup::Language,
            PluginGroup::Font,
        ]
    }

    pub fn id(&self) -> String {
        match self {
            PluginGroup::Theme => "theme".into(),
            PluginGroup::Layout => "layout".into(),
            PluginGroup::Library => "library".into(),
            PluginGroup::AudioEngine => "audio-engine".into(),
            PluginGroup::VideoEngine => "video-engine".into(),
            PluginGroup::VideoPlayer => "video-player".into(),
            PluginGroup::AudioDsp => "audio-dsp".into(),
            PluginGroup::Source => "source".into(),
            PluginGroup::Lyrics => "lyrics".into(),
            PluginGroup::Integration => "integration".into(),
            PluginGroup::Language => "language".into(),
            PluginGroup::Font => "font".into(),
            PluginGroup::Custom(name) => format!("custom:{}", name),
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "theme" => PluginGroup::Theme,
            "layout" => PluginGroup::Layout,
            "library" => PluginGroup::Library,
            "audio-engine" => PluginGroup::AudioEngine,
            "video-engine" => PluginGroup::VideoEngine,
            "video-player" => PluginGroup::VideoPlayer,
            "audio-dsp" => PluginGroup::AudioDsp,
            "source" => PluginGroup::Source,
            "lyrics" => PluginGroup::Lyrics,
            "integration" => PluginGroup::Integration,
            "language" => PluginGroup::Language,
            "font" => PluginGroup::Font,
            other => {
                PluginGroup::Custom(other.strip_prefix("custom:").unwrap_or(other).to_string())
            }
        }
    }

    pub fn label_zh(&self) -> String {
        match self {
            PluginGroup::Theme => "主题与外观".into(),
            PluginGroup::Layout => "界面与布局".into(),
            PluginGroup::Library => "曲库与列表".into(),
            PluginGroup::AudioEngine => "播放引擎".into(),
            PluginGroup::VideoEngine => "视频引擎".into(),
            PluginGroup::VideoPlayer => "视频播放器".into(),
            PluginGroup::AudioDsp => "音效与音频处理".into(),
            PluginGroup::Source => "音源".into(),
            PluginGroup::Lyrics => "歌词引擎".into(),
            PluginGroup::Integration => "系统集成".into(),
            PluginGroup::Language => "界面语言".into(),
            PluginGroup::Font => "字体".into(),
            PluginGroup::Custom(s) => s.clone(),
        }
    }

    pub fn short_label(&self) -> String {
        match self {
            PluginGroup::Theme => "主题".into(),
            PluginGroup::Layout => "布局".into(),
            PluginGroup::Library => "列表".into(),
            PluginGroup::AudioEngine => "播放引擎".into(),
            PluginGroup::VideoEngine => "视频引擎".into(),
            PluginGroup::VideoPlayer => "视频播放器".into(),
            PluginGroup::AudioDsp => "音频处理".into(),
            PluginGroup::Source => "落雪源".into(),
            PluginGroup::Lyrics => "歌词".into(),
            PluginGroup::Integration => "MCP与同步".into(),
            PluginGroup::Language => "语言".into(),
            PluginGroup::Font => "字体".into(),
            PluginGroup::Custom(s) => s.clone(),
        }
    }

    pub fn is_exclusive(&self) -> bool {
        matches!(
            self,
            PluginGroup::Theme | PluginGroup::Layout | PluginGroup::AudioEngine | PluginGroup::VideoEngine | PluginGroup::VideoPlayer | PluginGroup::Language | PluginGroup::Font
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginRuntime {
    NativeBuiltin,
    DeclarativeFile,
    SandboxedScript,
    ExternalProcess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "scope", rename_all = "kebab-case")]
pub enum Permission {
    Pure,
    FsReadScoped(Vec<String>),
    FsWriteOwnData,
    NetDomains(Vec<String>),
    AudioOutput,
    /// Records system audio or the microphone after the user asks for it.
    AudioCapture,
    LocalLoopback,
    UiSurface,
    DesktopShell,
    /// Player commands a script may give besides the usual ones.
    Commands(Vec<String>),
    /// Programs of this computer a script works with, after the user allowed it.
    Programs(Vec<String>),
}

impl Permission {
    pub fn badge(&self) -> String {
        match self {
            Permission::Pure => "无需任何权限".into(),
            Permission::FsReadScoped(_) => "只读受限目录".into(),
            Permission::FsWriteOwnData => "仅写自身数据区".into(),
            Permission::NetDomains(domains) => {
                if domains.is_empty() {
                    "无网络权限".into()
                } else {
                    format!("白名单域名: {}", domains.join(", "))
                }
            }
            Permission::AudioOutput => "音频输出".into(),
            Permission::AudioCapture => "录音（仅识别时）".into(),
            Permission::LocalLoopback => "仅本机回环".into(),
            Permission::UiSurface => "界面渲染".into(),
            Permission::DesktopShell => "系统托盘/热键".into(),
            Permission::Commands(names) => format!("可以执行命令: {}", names.join(", ")),
            Permission::Programs(names) => format!("要运行程序: {}", names.join(", ")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecurityLevel {
    VerifiedOfficial,
    SandboxedStrict,
    ScopedTrusted,
    Blocked(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub group: PluginGroup,
    pub runtime: PluginRuntime,
    pub author: String,
    pub description: String,
    pub provides: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default = "default_true")]
    pub editable: bool,
    #[serde(default)]
    pub source_path: Option<String>,
    #[serde(default)]
    pub config: serde_json::Value,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRecord {
    pub manifest: PluginManifest,
    pub enabled: bool,
    pub active: bool,
    pub security: SecurityLevel,
    pub load_ms: u32,
    #[serde(default)]
    pub is_overridden: bool,
    /// What is wrong with its file, which does not count until it is right.
    #[serde(default)]
    pub problem: String,
    /// Comes with the player: it can be switched off but not removed.
    #[serde(default)]
    pub built_in: bool,
    /// Programs it wants to run and the user has not allowed yet.
    #[serde(default)]
    pub asks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeTokens {
    pub dark: bool,
    pub bg_canvas: String,
    pub bg_sidebar: String,
    pub bg_surface: String,
    pub bg_surface_hover: String,
    pub bg_footer: String,
    pub border: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub text_muted: String,
    pub accent: String,
    pub accent_soft: String,
    pub accent_text: String,
    pub radius_px: u32,
    pub font_family: String,
    /// The font the user chose for all themes. It also stands at the head of `font_family`.
    #[serde(default)]
    pub font: String,
    /// A picture behind the window: `builtin:name`, or a file below the plugin folder.
    #[serde(default)]
    pub picture: String,
    /// How much of it the background colour covers, in percent.
    #[serde(default)]
    pub dim: u8,
    /// How the lyrics page looks with this theme. Without it the layout says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyric: Option<LyricLook>,
}

impl Default for ThemeTokens {
    fn default() -> Self {
        Self {
            dark: true,
            bg_canvas: "#1C1C1E".into(),
            bg_sidebar: "#242426".into(),
            bg_surface: "#2C2C2E".into(),
            bg_surface_hover: "#3A3A3C".into(),
            bg_footer: "#28282B".into(),
            border: "#38383A".into(),
            text_primary: "#FFFFFF".into(),
            text_secondary: "#AEAEB2".into(),
            text_muted: "#8E8E93".into(),
            accent: "#FA2D48".into(),
            accent_soft: "#3B1F25".into(),
            accent_text: "#FFFFFF".into(),
            radius_px: 12,
            font_family:
                "SF Pro Display, Segoe UI Variable, Microsoft YaHei UI, system-ui, sans-serif"
                    .into(),
            font: String::new(),
            picture: String::new(),
            dim: 0,
            lyric: None,
        }
    }
}

/// Freely customizable sidebar navigation item (order, label, visibility — all editable in UI/JSON/MCP!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SidebarNavItem {
    pub id: String,
    pub label: String,
    #[serde(default = "default_true")]
    pub visible: bool,
}

/// What stands together in the sidebar: `find` music, `mine`, and the `tools` behind one entry at the bottom.
pub fn nav_group(id: &str) -> &'static str {
    match id {
        "home" | "discover" | "songlist" | "charts" => "find",
        "effects" | "recognize" | "sync" | "lyrics" => "tools",
        _ => "mine",
    }
}
/// `discover` is the charts and the playlists of the platforms under one name. Both can also have an entry of their own.
pub fn default_sidebar_items() -> Vec<SidebarNavItem> {
    vec![
        SidebarNavItem {
            id: "home".into(),
            label: "主页".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "discover".into(),
            label: "发现".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "songlist".into(),
            label: "歌单广场".into(),
            visible: false,
        },
        SidebarNavItem {
            id: "charts".into(),
            label: "排行榜".into(),
            visible: false,
        },
        SidebarNavItem {
            id: "library".into(),
            label: "我的曲库".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "local".into(),
            label: "本地音乐".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "accounts".into(),
            label: "平台音乐".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "downloads".into(),
            label: "下载管理".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "effects".into(),
            label: "音效".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "recognize".into(),
            label: "听歌识曲".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "sync".into(),
            label: "设备同步".into(),
            visible: true,
        },
        SidebarNavItem {
            id: "lyrics".into(),
            label: "歌词舞台".into(),
            visible: false, // Clicking the album cover in the player bar toggles Lyrics Stage! Users can enable here too.
        },
    ]
}

fn default_transport_pos() -> String {
    "top".into()
}

fn default_sidebar_pos() -> String {
    "left".into()
}

/// Customizable Layout tokens — freely editable by users in UI, JSON, or via AI MCP!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutTokens {
    #[serde(default="default_font_size")]
    pub font_size:u32,
    /// How heavy usual text is: 300 thin, 400, 500, 600 heavy. Headings change by as much.
    #[serde(default="default_font_weight")]
    pub font_weight:u32,
    #[serde(default)]
    pub font_family:String,
    pub sidebar_width: u32,
    #[serde(default = "default_sidebar_pos")]
    pub sidebar_position: String, // "left" | "right"
    pub footer_height: u32,
    pub row_height: u32,
    #[serde(default = "default_true")]
    pub show_plugin_badges: bool,
    #[serde(default = "default_true")]
    pub show_inspector: bool,
    #[serde(default = "default_true")]
    pub show_audio_bar: bool,
    #[serde(default = "default_true")]
    pub show_charts_shelf: bool,
    #[serde(default = "default_true")]
    pub show_platform_tabs: bool,
    #[serde(default = "default_true")]
    pub show_sidebar_playlists: bool,
    /// The sidebar is folded away, which leaves its room to the page. Not on narrow screens and in cars, where it is no part of the page.
    #[serde(default)]
    pub sidebar_hidden: bool,
    /// How far the lists in the sidebar are below (or above, less than 0) their usual place.
    #[serde(default)]
    pub lists_shift: i32,
    /// How strongly the first page and lists take the colour of a cover, 0 for not at all, up to 100.
    #[serde(default)]
    pub cover_tint: u32,
    /// The colour of icons: empty for the accent of the theme, `quiet` for grey ones, or one of its own.
    #[serde(default)]
    pub icons: String,
    /// The top of a list: `plain` is one line, `cover` has a large picture.
    #[serde(default = "default_list_header")]
    pub list_header: String,
    /// The lists in the sidebar show their covers instead of colours.
    #[serde(default)]
    pub list_covers: bool,
    /// What a row says about a song besides its name and artist, see `ROW_PARTS`.
    #[serde(default = "default_row_parts")]
    pub row_parts: Vec<String>,
    /// What lies behind the lyrics page: empty for the cover, or one colour for all songs.
    #[serde(default)]
    pub lyric_back: String,
    /// The colour of the words there: empty for one that can be read, or one of its own.
    #[serde(default)]
    pub lyric_ink: String,
    /// How much of the picture behind the window shows through that one colour, in percent, 0 for nothing.
    #[serde(default)]
    pub lyric_clear: u32,
    /// How blurred the picture is there, 0 to 100.
    #[serde(default = "default_lyric_blur")]
    pub lyric_blur: u32,
    #[serde(default = "default_transport_pos")]
    pub transport_position: String, // "top" (Apple) | "bottom" (Classic LX)
    pub density: String,
    #[serde(default = "default_sidebar_items")]
    pub sidebar_items: Vec<SidebarNavItem>,
    /// The entries of the sidebar stand in groups, see `nav_group`. Otherwise it is one row of all.
    #[serde(default = "default_true")]
    pub nav_groups: bool,
    /// Which parts stand in which zone, see `layout`.
    #[serde(default)]
    pub slots: BTreeMap<String, Vec<String>>,
    /// Parts anywhere in the window, from 0 (left, top) to 1 (right, bottom).
    #[serde(default)]
    pub free: BTreeMap<String, [f32; 2]>,
}

/// What a row of a list can say besides the name and the artist, in their order.
pub const ROW_PARTS: [(&str, &str); 4] = [("album", "专辑"), ("like", "喜欢标记"), ("quality", "音质"), ("time", "时长")];
fn default_lyric_blur() -> u32 {
    40
}
fn default_row_parts() -> Vec<String> {
    ROW_PARTS.iter().map(|p| p.0.into()).collect()
}
fn default_list_header() -> String {
    "plain".into()
}
fn default_font_size()->u32{16}
fn default_font_weight()->u32{400}

impl Default for LayoutTokens {
    fn default() -> Self {
        Self {
            font_size:default_font_size(),
            font_weight:default_font_weight(),
            font_family:String::new(),
            sidebar_width: 224,
            sidebar_position: "left".into(),
            footer_height: 56,
            row_height: 50,
            show_plugin_badges: true,
            show_inspector: true,
            show_audio_bar: true,
            show_charts_shelf: true,
            show_platform_tabs: true,
            show_sidebar_playlists: true,
            sidebar_hidden: false,
            lists_shift: 0,
            cover_tint: 0,
            icons: String::new(),
            list_header: default_list_header(),
            list_covers: false,
            row_parts: default_row_parts(),
            lyric_back: String::new(),
            lyric_ink: String::new(),
            lyric_clear: 0,
            lyric_blur: default_lyric_blur(),
            transport_position: "top".into(),
            density: "apple".into(),
            sidebar_items: default_sidebar_items(),
            nav_groups: true,
            slots: BTreeMap::new(),
            free: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourcePlatformDto {
    pub id: String,        // "all" | "wy" | "tx" | "kg" | "kw" | "mg" | "bili"
    pub label: String,     // "全网聚合" | "网易云" | "QQ音乐" | "酷狗" | "酷我" | "咪咕"
    pub short: String,     // "聚合" | "网易" | "QQ" | "酷狗" | "酷我" | "咪咕"
    pub plugin_id: String, // e.g. "source.netease-public"
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_sec: u32,
    pub source_plugin: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub platform_badge: String,
    pub quality: String,
    pub liked: bool,
    #[serde(default)]
    pub playable_hint: String,
    /// A local song whose file is not there any more.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    /// Picture address, or `file:` and a path for local songs.
    #[serde(default)]
    pub cover: String,
    /// The page of the song on its platform.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
}
impl Track {
    /// Whether "查看专辑" is offered. A platform may know the album without a name, a file does not, and videos and lists of
    /// the user's own have none.
    pub fn has_album(&self) -> bool {
        let from = self.platform.as_str();
        !["bili", "git"].contains(&from) && (!self.album.is_empty() || !["", "local", "https"].contains(&from))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    pub count: usize,
    pub provider_plugin: String,
    #[serde(default)]
    pub removable: bool,
    /// The platform it came from, such as `wy`, and its page there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cover: String,
    /// Kept like the list of its platform, see `ListsAction::Follow`.
    #[serde(default)]
    pub follow: bool,
    /// Why the platform could not be read the last time.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub failed: String,
    /// Seconds since 1970, 0 when it was never updated.
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub updating: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartItem {
    pub id: u64,
    #[serde(default)]
    pub source: String,
    pub name: String,
    pub provider_plugin: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SonglistCardDto {
    #[serde(with = "wide")]
    pub id: u64,
    pub source: String,
    pub name: String,
    pub author: String,
    pub play_count: u64,
    pub track_count: u64,
    #[serde(default)]
    pub cover: String,
    /// Seconds since 1970 when it was made and last changed, 0 if unknown.
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub updated: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricWordDto{
    pub start:u64,
    pub duration:u64,
    pub from:usize,
    pub to:usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLineDto {
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub words:Vec<LyricWordDto>,
    pub time_ms: u64,
    pub text: String,
    pub translation: Option<String>,
    #[serde(default)]
    pub roman: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlaybackSnapshot {
    pub playing: bool,
    pub loading: bool,
    pub current_track: Option<Track>,
    /// The lists of the library that hold the playing song, without those that fill by themselves.
    #[serde(default)]
    pub kept_in: Vec<String>,
    pub position_sec: u32,
    pub position_ms:u64,
    pub duration_sec: u32,
    pub volume: u8,
    pub muted:bool,
    pub mode: String,
    pub active_mode_idx: usize,
    pub speed_percent: u16,
    pub active_eq_preset: usize,
    pub active_device: String,
    pub active_engine: String,
    pub active_dsps: Vec<String>,
    #[serde(default)]
    pub preferred_quality: String,
    /// The list that plays: its identifier, how many songs, and the place of the playing one.
    #[serde(default)]
    pub list: PlayingListDto,
    /// 0: the time is up, and the music stops after this song.
    #[serde(default)]
    pub sleep_timer_rem_sec: Option<u32>,
    #[serde(default)]
    pub lyric_offset_ms: i32,
    #[serde(default = "default_true")]
    pub show_translation: bool,
    #[serde(default = "default_true")]
    pub show_roman: bool,
    #[serde(default)]
    pub desktop_lyrics_open: bool,
    #[serde(default)]
    pub queue_count: usize,
    #[serde(default)]
    pub active_lx_source: String,
    #[serde(default = "default_true")]
    pub auto_skip_on_error: bool,
    #[serde(default)]
    pub startup_auto_play: bool,
    /// What the playing file really is, such as `Hi-Res`, empty while unknown.
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub quality_detail: String,
    /// It is less than what was asked for.
    #[serde(default)]
    pub quality_lowered: bool,
    /// Present while browsers play instead of this computer.
    #[serde(default)]
    pub browser: Option<BrowserSoundDto>,
    /// This computer has a loudspeaker.
    #[serde(default)]
    pub host_sound: bool,
    /// Why the chosen engine does not play, empty if it does. The usual one plays instead.
    #[serde(default)]
    pub engine_note: String,
}
/// What pages that play the sound have to do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct BrowserSoundDto {
    /// Asked for at `/api/audio?sound=`. Zero while nothing plays.
    pub sound: u64,
    /// Monotonic play/pause decision. Older servers omit it.
    #[serde(default)]
    pub intent: u64,
    /// Grows whenever they have to go to the position of the player.
    pub jump: u32,
    pub heard: bool,
}
/// What a page says about the song it plays.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HeardDto {
    pub sound: u64,
    pub intent: u64,
    pub jump: u32,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
    pub sounding: bool,
    pub ended: bool,
    pub failed: bool,
}
/// A song as it goes to a browser.
pub struct SoundFile {
    pub bytes: Box<dyn SoundBytes>,
    pub length: u64,
    pub mime: &'static str,
}
pub trait SoundBytes: std::io::Read + std::io::Seek + Send {}
impl<T: std::io::Read + std::io::Seek + Send + ?Sized> SoundBytes for T {}
/// Opens it. May take a while, so nothing should be locked meanwhile.
pub type OpenSound = Box<dyn FnOnce() -> Result<SoundFile, String> + Send>;
/// The same, or nothing if the file can be used as it is.
pub type OpenEpisode = Box<dyn FnOnce() -> Result<Option<SoundFile>, String> + Send>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetConfig {
    pub id: String,
    pub name: String,
    pub description: String,
    pub exclusive_slots: BTreeMap<String, String>,
    pub enabled_plugins: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SidebarGroupSummary {
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub exclusive: bool,
    pub total_count: usize,
    pub enabled_count: usize,
    pub active_names: Vec<String>,
    /// Made by the user, who chose what is in it.
    #[serde(default)]
    pub own: bool,
    /// The plugins that are shown in it.
    #[serde(default)]
    pub plugins: Vec<String>,
}

/// A group of plugins the user made.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginCategory {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub plugins: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum CategoryAction {
    New {
        name: String,
        #[serde(default)]
        plugins: Vec<String>,
    },
    Rename { id: String, name: String },
    /// The plugins in it stay as they are.
    Remove { id: String },
    Put { id: String, plugin_id: String, on: bool },
    /// Shows a plugin of the user in another group of the player. Empty for the one its author chose.
    Move { plugin_id: String, to: String },
}

#[derive(Debug, Clone)]
pub struct Artwork {
    pub width:u32,
    pub height:u32,
    pub bgra:Vec<u8>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KernelSnapshot {
    pub app_name: String,
    pub version: String,
    pub platform: String,
    /// The system it runs on: `windows`, `linux`, `macos`.
    pub system: String,
    pub active_preset: String,
    pub presets: Shared<PresetConfig>,
    pub theme: ThemeTokens,
    #[serde(default)]
    pub appearance: std::sync::Arc<AppearanceDto>,
    #[serde(default)]
    pub language: std::sync::Arc<LanguageDto>,
    pub layout: LayoutTokens,
    pub sidebar_groups: Shared<SidebarGroupSummary>,
    pub platforms: Vec<SourcePlatformDto>,
    pub plugins: Shared<PluginRecord>,
    /// Official plugins the user uninstalled. The market offers them.
    #[serde(default)]
    pub uninstalled: Shared<PluginRecord>,
    /// How many songs of this computer there are. 0 without the plugin for them.
    #[serde(default)]
    pub local_songs: usize,
    pub playlists: Shared<PlaylistSummary>,
    pub active_playlist_id: String,
    pub active_playlist_title: String,
    pub playlist_filter: String,
    pub tracks: Shared<Track>,
    /// Songs played last, the newest first. Only the first ones.
    #[serde(default)]
    pub recent: Shared<Track>,
    #[serde(default)]
    pub home: HomeDto,
    pub charts: Shared<ChartItem>,
    pub plaza: PlazaDto,
    pub search: SearchDto,
    pub sound: SoundDto,
    pub desktop_lyric: DesktopLyricDto,
    #[serde(default)]
    pub hotkeys: HotkeysDto,
    #[serde(default)]
    pub options: OptionsDto,
    #[serde(default)]
    pub last_search_query: String,
    #[serde(default)]
    pub last_search_source: String,
    pub search_history:Vec<String>,
    pub disliked_count:usize,
    /// What the songs once played take on this device.
    #[serde(default)]
    pub kept_songs: KeptSongs,
    /// One rule per line: `歌名@歌手`, `歌名` or `@歌手`.
    #[serde(default)]
    pub dislike_rules: String,
    #[serde(skip)]
    pub artwork:Option<std::sync::Arc<Artwork>>,
    #[serde(default)]
    pub search_lists_mode: bool,
    #[serde(default)]
    pub catalog_loading: bool,
    #[serde(default)]
    pub search_songlists: Shared<SonglistCardDto>,
    pub eq_presets: Vec<String>,
    pub playback_modes: Vec<String>,
    pub audio_devices: Shared<String>,
    pub lyrics_lines: Shared<LyricLineDto>,
    pub downloads: Shared<DownloadTaskDto>,
    pub downloads_dir: String,
    pub transfers: TransfersDto,
    #[serde(default)]
    pub lists: ListsDto,
    pub effects: EffectsDto,
    pub recognition: RecognitionDto,
    #[serde(default)]
    pub comments: CommentsDto,
    pub lyric_finder: LyricFinderDto,
    pub open_api: OpenApiDto,
    /// Folder with the data of the original player, empty if there is none.
    pub original_dir: String,
    pub song_key: SongKeyDto,
    #[serde(default)]
    pub update: UpdateDto,
    #[serde(default)]
    pub mpv: MpvDto,
    #[serde(default)]
    pub market: MarketDto,
    #[serde(default)]
    pub jobs: Vec<JobDto>,
    #[serde(default)]
    pub sing: SingDto,
    #[serde(default)]
    pub record: RecordDto,
    /// Scripts of the user that run.
    #[serde(default)]
    pub scripts: Shared<ScriptDto>,
    /// What plugins add to the interface and change in it.
    #[serde(default)]
    pub ui: UiDto,
    #[serde(default)]
    pub video: VideoDto,
    pub sources: SourcesDto,
    pub accounts: AccountsDto,
    pub sync: SyncDto,
    pub cloud: CloudDto,
    pub folia: FoliaDto,
    pub playback: PlaybackSnapshot,
    pub plugins_dir: String,
    pub mcp_enabled: bool,
    pub status_message: Option<String>,
    pub audit_log: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum KernelCommand {
    Vst3 { action: EffectAction },
    Recognize { action: RecognizeAction },
    Comments { action: CommentAction },
    LyricFinder { action: LyricFinderAction },
    SongKey { action: SongKeyAction },
    Record { action: RecordAction },
    Sing { action: SingAction },
    Mpv { action: MpvAction },
    Market { action: MarketAction },
    Update { action: UpdateAction },
    Script { action: ScriptAction },
    Ui { action: UiAction },
    Video { action: VideoAction },
    Font { action: FontAction },
    Plaza { action: PlazaAction },
    Account { action: AccountAction },
    Sync { action: SyncAction },
    Cloud { action: CloudAction },
    Folia { action: FoliaAction },
    Sources { action: SourceAction },
    /// Delete a plugin of the user. Its files move to `plugins/.removed`.
    RemoveUserPlugin { plugin_id: String },
    Category { action: CategoryAction },
    /// Opens the folder a plugin lies in, on the computer the player runs on.
    /// Lets a plugin run the programs it names, as long as its script stays as it is.
    AllowProgram { plugin_id: String, allow: bool },
    RevealPlugin { plugin_id: String },
    /// Copy the script of a custom source to a file.
    ExportSource { plugin_id: String, target_path: String },
    ActivatePlugin { plugin_id: String },
    TogglePlugin { plugin_id: String },
    ApplyPreset { preset_id: String },
    ReloadUserPlugins,
    ForkPluginForEdit { plugin_id: String },
    ResetPluginOverride { plugin_id: String },
    UpdateLayout {
        #[serde(default)]
        font_size:Option<u32>,
        #[serde(default)]
        sidebar_width: Option<u32>,
        #[serde(default)]
        sidebar_position: Option<String>,
        #[serde(default)]
        row_height: Option<u32>,
        #[serde(default)]
        show_audio_bar: Option<bool>,
        #[serde(default)]
        show_charts_shelf: Option<bool>,
        #[serde(default)]
        show_platform_tabs: Option<bool>,
        #[serde(default)]
        show_sidebar_playlists: Option<bool>,
        #[serde(default)]
        transport_position: Option<String>,
        #[serde(default)]
        density: Option<String>,
        #[serde(default)]
        toggle_sidebar_item: Option<String>,
        #[serde(default)]
        move_sidebar_item_up: Option<String>,
        #[serde(default)]
        rename_sidebar_item: Option<(String, String)>,
    },
    /// Of the library, or one that was on screen lately: an album, a chart, what was found.
    OpenPlaylist { playlist_id: String },
    CreatePlaylist { name: String },
    RenamePlaylist { playlist_id: String, new_name: String },
    DeletePlaylist { playlist_id: String },
    SaveCurrentToPlaylist {
        #[serde(default)]
        name: Option<String>,
    },
    FilterCurrentPlaylist { keyword: String },
    SearchOnline {
        query: String,
        source: String,
        #[serde(default)]
        search_lists: bool,
    },
    OpenChart {
        #[serde(default)]
        source: Option<String>,
        name: String,
        chart_id: u64,
        /// Plays it as soon as it is here.
        #[serde(default)]
        play: bool,
    },
    OpenSonglist {
        source: String,
        name: String,
        #[serde(with = "wide")]
        playlist_id: u64,
        #[serde(default)]
        play: bool,
    },
    /// Plays the whole list on screen from its first song, or mixed.
    PlayAll {
        #[serde(default)]
        shuffle: bool,
        /// One of the own lists, such as `native:default`, instead of the list on screen.
        #[serde(default)]
        list_id: String,
    },
    Queue { action: QueueAction },
    Layout { action: LayoutAction },
    ImportOnlinePlaylist { input: String },
    LoadRelated { track_id: String, artist_only: bool },
    /// The songs of the album this song is on, from its platform or from this computer.
    LoadAlbum { track_id: String },
    PlayTrack { track_id: String },
    AddToPlayQueue { track_id: String },
    AddTrackToPlaylist { track_id: String, playlist_id: String },
    RemoveTrackFromPlaylist { track_id: String },
    TogglePlay,
    NextTrack,
    PrevTrack,
    Seek { position_sec: u32 },
    SeekMs {position_ms:u64},
    SetMuted {muted:bool},
    SetVolume { volume: u8 },
    SetEqPreset { index: usize },
    SetPlaybackMode { index: usize },
    SetSpeed { speed_percent: u16 },
    SetPreferredQuality { quality: String },
    SetActiveLxSource { source_id: String },
    SetAutoSkipOnError { enabled: bool },
    SetStartupAutoPlay { enabled: bool },
    SetSleepTimer { minutes: u32 },
    SetAudioDevice { device: String },
    /// Moves the lyrics of this song by `delta_ms`, or puts them at `to_ms`. Positive is earlier.
    AdjustLyricOffset {
        #[serde(default)]
        delta_ms: i32,
        #[serde(default)]
        reset: bool,
        #[serde(default)]
        to_ms: Option<i32>,
    },
    ToggleLyricTranslation,
    ToggleLyricRoman,
    ToggleDesktopLyrics,
    DesktopLyric { action: DesktopLyricAction },
    /// Choices about playing and the window.
    Options { action: OptionsAction },
    /// `lxmusic://…`, or a start option `-search=…` or `-play=…`.
    OpenLink { link: String },
    Appearance { action: AppearanceAction },
    /// Keyboard shortcuts.
    Hotkeys { action: HotkeyAction },
    ExportCurrentLrc { target_path: String },
    ConvertTrackToWav { track_id: String },
    ClearSearchHistory,
    /// Popular words, suggestions and further results.
    Search { action: SearchAction },
    /// Equalizer, rooms, surround and pitch.
    Sound { action: SoundAction },
    ToggleDislike { track_id: String },
    ClearDislikes,
    SetDislikeRules { rules: String },
    ToggleLike { track_id: String },
    /// With `play` the first of them starts, as when songs are opened from the file manager.
    ImportLocalPaths {
        paths: Vec<String>,
        #[serde(default)]
        play: bool,
    },
    /// From a page that plays the sound.
    Heard { report: HeardDto },
    ImportLxSourceScript { path: String },
    ImportLxSourceOnline { url: String },
    EnqueueDownload { track_id: String },
    ControlDownload { task_id: i64, action: String },
    Download { action: DownloadAction },
    Lists { action: ListsAction },
    #[serde(skip)]
    BrowseWebDav {url:String,user:String,pass:String},
    #[serde(skip)]
    WebDav { url:String, user:String, pass:String, upload:bool },
    ExportBackup { target_path: String },
    ImportBackup { source_path: String },
    /// From the original player, or settings from one computer to another.
    Moving { action: MovingAction },
    SaveUserPlugin {
        relative_path: String,
        content: String,
    },
    CreateUserPlugin {
        group_id: String,
        slug: String,
        name: String,
        /// Which of `STARTERS` a script begins with, empty for the first.
        #[serde(default)]
        starter: String,
    },
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeProjection {
    /// The platforms of plugins.
    pub platforms: Vec<SourcePlatformDto>,
    pub playlists: Shared<PlaylistSummary>,
    pub local_songs: usize,
    pub active_playlist_id: String,
    pub active_playlist_title: String,
    pub playlist_filter: String,
    pub tracks: Shared<Track>,
    pub recent: Shared<Track>,
    pub home: HomeDto,
    pub charts: Shared<ChartItem>,
    pub plaza: PlazaDto,
    pub search: SearchDto,
    pub sound: SoundDto,
    pub desktop_lyric: DesktopLyricDto,
    pub hotkeys: HotkeysDto,
    pub options: OptionsDto,
    pub last_search_query: String,
    pub last_search_source: String,
    pub search_history:Vec<String>,
    pub disliked_count:usize,
    pub kept_songs: KeptSongs,
    /// One rule per line: `歌名@歌手`, `歌名` or `@歌手`.
    pub dislike_rules: String,
    pub artwork:Option<std::sync::Arc<Artwork>>,
    pub search_lists_mode: bool,
    pub catalog_loading: bool,
    pub search_songlists: Shared<SonglistCardDto>,
    pub eq_presets: Vec<String>,
    pub playback_modes: Vec<String>,
    pub audio_devices: Shared<String>,
    pub lyrics_lines: Shared<LyricLineDto>,
    pub downloads: Shared<DownloadTaskDto>,
    pub downloads_dir: String,
    pub transfers: TransfersDto,
    pub lists: ListsDto,
    pub effects: EffectsDto,
    pub comments: CommentsDto,
    pub song_key: SongKeyDto,
    pub update: UpdateDto,
    pub mpv: MpvDto,
    pub jobs: Vec<JobDto>,
    pub sing: SingDto,
    pub record: RecordDto,
    pub scripts: Shared<ScriptDto>,
    pub ui: UiDto,
    pub lyric_finder: LyricFinderDto,
    pub video: VideoDto,
    pub recognition: RecognitionDto,
    pub accounts: AccountsDto,
    pub sync: SyncDto,
    pub cloud: CloudDto,
    pub folia: FoliaDto,
    pub playing: bool,
    pub loading: bool,
    pub current_track: Option<Track>,
    /// The lists of the library that hold the playing song, without those that fill by themselves.
    pub kept_in: Vec<String>,
    pub position_sec: u32,
    pub position_ms:u64,
    pub duration_sec: u32,
    pub volume: u8,
    pub muted:bool,
    pub active_mode_idx: usize,
    pub speed_percent: u16,
    pub active_eq_preset: usize,
    pub active_device: String,
    pub preferred_quality: String,
    pub sleep_timer_rem_sec: Option<u32>,
    pub lyric_offset_ms: i32,
    pub show_translation: bool,
    pub show_roman: bool,
    pub desktop_lyrics_open: bool,
    pub queue_count: usize,
    pub list: PlayingListDto,
    pub active_lx_source: String,
    pub auto_skip_on_error: bool,
    pub startup_auto_play: bool,
    pub quality: String,
    pub quality_detail: String,
    pub quality_lowered: bool,
    pub browser: Option<BrowserSoundDto>,
    pub host_sound: bool,
    /// Why the chosen engine does not play, empty if it does. The usual one plays instead.
    pub engine_note: String,
    pub sources: SourcesDto,
    pub status_message: Option<String>,
}

pub trait PluginGate {
    fn is_plugin_enabled(&self, plugin_id: &str) -> bool;
    fn active_in_group(&self, group_id: &str) -> Option<String>;
    fn enabled_lx_script_paths(&self) -> Vec<std::path::PathBuf> {
        self.lx_scripts().into_iter().filter(|s| s.enabled).map(|s| s.path).collect()
    }
    /// Every installed custom source.
    fn lx_scripts(&self) -> Vec<ScriptInfo>;
    /// Enabled plugins of the user that are scripts, without the custom sources.
    fn user_scripts(&self) -> Vec<UserScript> {
        Vec::new()
    }
}

/// Asks a function by its name: one of a plugin, or the usual one. May take a while, so nothing is held meanwhile.
pub type Caller = std::sync::Arc<dyn Fn(&str, serde_json::Value) -> Result<serde_json::Value, String> + Send + Sync>;

pub trait CapabilityRuntime: Send {
    fn caller(&self) -> Option<Caller> {
        None
    }
    /// The functions that can be asked.
    fn interfaces(&self) -> Vec<InterfaceDto> {
        Vec::new()
    }
    fn poll(&mut self, gate: &dyn PluginGate);
    fn projection(&self, gate: &dyn PluginGate) -> RuntimeProjection;
    fn handle(
        &mut self,
        cmd: &KernelCommand,
        gate: &dyn PluginGate,
    ) -> Result<Option<String>, String>;
    /// The settings of a built-in plugin as they are now, and what it comes with. What cannot be known now is left out.
    fn config(&self, _plugin: &str) -> serde_json::Value {
        serde_json::json!({})
    }
    fn usual_config(&self, _plugin: &str) -> serde_json::Value {
        serde_json::json!({})
    }
    /// What each of them does.
    fn config_help(&self, _plugin: &str) -> serde_json::Value {
        serde_json::json!({})
    }
    /// Changes some of them, or none if one is wrong.
    fn configure(&mut self, _plugin: &str, _changes: &serde_json::Map<String, serde_json::Value>, _gate: &dyn PluginGate) -> Result<(), String> {
        Ok(())
    }
    /// From here on the lists, the search and the playlists of the platforms are those this device looks at. Empty is the
    /// window of this computer, `None` whoever gave the last command.
    fn look_as(&mut self, _screen: Option<&str>) {}
    /// Update background subscriptions only for the device selected by look_as.
    fn catalog_view(&mut self, _view: CatalogView) {}
    /// The device it is now.
    fn screen(&self) -> String {
        String::new()
    }
    /// Existing devices only. A read must not implicitly create a command target.
    fn screen_ids(&self) -> Vec<String> {
        vec![self.screen()]
    }
    /// Read immediately after a local AskRemove, under the same kernel lock.
    fn removal_confirmation(&self) -> Option<String> {
        None
    }
    /// An HTTP or MCP caller may wait for its own file search after releasing the kernel lock.
    fn pending_relocation(&mut self) -> Option<std::sync::mpsc::Receiver<Result<String, String>>> {
        None
    }
    /// It gives a command.
    fn screen_used(&mut self) {}
    /// Whether a plugin takes this command. `turn` is 0 for the user, or that of an order.
    fn take_over(&mut self, _cmd: &KernelCommand, _turn: u64) -> bool {
        false
    }
    /// Commands of plugins that wait, each with its turn.
    fn take_orders(&mut self) -> Vec<(u64, KernelCommand)> {
        Vec::new()
    }
    fn finish_order(&mut self, _turn: u64, _result: Result<Option<String>, String>) {}
    /// Yield local sound to another player. Confirm on the audio thread, without a toggle
    /// or a public command. Leave browser output alone if this screen is only a remote.
    fn pause_local(&self, _browser: bool, _current: Box<dyn Fn() -> bool + Send>) -> Option<std::sync::mpsc::Receiver<()>> {
        None
    }
    /// Save state and stop helper processes before the application exits.
    fn shutdown(&mut self) {}
    /// Downloaded custom sources that the plugin host should install, once.
    fn take_sources(&mut self) -> Vec<FetchedSource> {
        Vec::new()
    }
    /// Now and then while a connected device asks for the plugins of this one.
    fn wants_plugins(&mut self) -> bool {
        false
    }
    fn share_plugins(&mut self, _all: Vec<SharedPlugin>) {}
    /// Plugins from connected devices, once.
    fn take_plugins(&mut self) -> Vec<FetchedPlugin> {
        Vec::new()
    }
    /// Settings go to a connected device or came from one.
    fn wants_settings(&mut self) -> bool {
        false
    }
    fn settings(&mut self, _now: &KernelSnapshot) -> Option<Moved> {
        None
    }
    /// Fetches in the background what the market needs.
    fn market_fetch(&mut self, _want: MarketWant) -> Result<(), String> {
        Err("这里不能下载插件".into())
    }
    /// The package on its way is not wanted any more.
    fn market_give_up(&mut self) {}
    /// What came of it, each once.
    fn market_arrived(&mut self) -> Vec<MarketArrival> {
        Vec::new()
    }
    /// The files in a package, or the file of a single plugin.
    fn unpack(&self, _raw: &[u8]) -> Result<Vec<PackageFile>, String> {
        Err("这里不能打开插件包".into())
    }
    fn pack(&self, _files: &[PackageFile]) -> Result<Vec<u8>, String> {
        Err("这里不能打包插件".into())
    }
    /// An engine that is ready now and was waited for, once.
    fn take_engine(&mut self) -> Option<String> {
        None
    }
    /// The list that plays, `count` songs of it from `first` on, or around the playing one.
    fn queue(&self, _first: Option<usize>, _count: usize, _gate: &dyn PluginGate) -> PlayQueueDto {
        Default::default()
    }
    /// The songs in that list with these words, and where each is.
    fn find_in_queue(&self, _words: &str, _count: usize, _gate: &dyn PluginGate) -> PlayQueueDto {
        Default::default()
    }
    /// A picture that comes with the official plugins.
    fn asset(&self, _name: &str) -> Option<&'static [u8]> {
        None
    }
    /// A picture of the user's, made small enough for a window.
    fn picture(&self, _raw: &[u8]) -> Option<Vec<u8>> {
        None
    }
    /// The ending of the file for a picture with several frames.
    fn frames(&self, _raw: &[u8]) -> Option<&'static str> {
        None
    }
    /// The song with this number, for a browser.
    fn sound(&self, _sound: u64) -> Option<OpenSound> {
        None
    }
    /// Reads what the first code to scan in a picture says.
    fn code_reader(&self) -> Option<fn(&[u8]) -> Result<Option<String>, String>> {
        None
    }
    /// Lists the fonts of this computer.
    fn fonts(&self) -> Option<fn() -> Vec<FontDto>> {
        None
    }
    /// Finds the covers behind `find:` addresses, in order and empty where there is none. Blocks.
    fn find_covers(&self) -> Option<fn(&[String]) -> Vec<String>> {
        None
    }
    /// The picture of a song on this computer, `file:` and its path. Whoever asks for a page checks that a list has it. Blocks.
    fn song_picture(&self) -> Option<fn(&str) -> Option<Vec<u8>>> {
        None
    }
    /// Blurs the picture behind the window for the lyrics page, 1 to 100. Blocks.
    fn soft_picture(&self) -> Option<fn(&[u8], u32) -> Option<Vec<u8>>> {
        None
    }
    /// The colours of the cover at this address for the top of a page, see `tones`. For `file:` as above. Blocks.
    fn tones(&self) -> Option<fn(&str) -> Option<[String; 2]>> {
        None
    }
    /// A font file the windows of this program may use, or let go.
    fn font_file(&self, _path: &std::path::Path, _on: bool) {}
    /// The picture of the song that plays, for a browser.
    fn film(&self, _song: &str) -> Option<OpenSound> {
        None
    }
    /// A video a plugin shows, under the name the decoder of Apple knows for its pictures.
    fn episode(&self, _url: &str, _always: bool) -> Option<OpenEpisode> {
        None
    }
    /// Does its part of moving in and says what the plugin host has to do.
    fn moving(&mut self, _action: &MovingAction, _now: &KernelSnapshot) -> Result<Moved, String> {
        Err("当前环境不支持导入设置".into())
    }
    fn original_dir(&self) -> String {
        String::new()
    }
    /// Port of the open interface and whether the network may use it. Nothing while it is off.
    fn open_api(&self) -> Option<(u16, bool)> {
        None
    }
    /// How loud the microphone is, 0 to 100, while it is open.
    fn microphone(&self) -> Option<u8> {
        None
    }
    /// What is heard right now, bars from low to high of 0 to 100. Nothing if another program plays.
    fn spectrum(&self) -> Option<Vec<u8>> {
        None
    }
}

pub fn parse_hex_rgb(hex: &str) -> (u8, u8, u8) {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(28);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(28);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(30);
        (r, g, b)
    } else {
        (28, 28, 30)
    }
}
