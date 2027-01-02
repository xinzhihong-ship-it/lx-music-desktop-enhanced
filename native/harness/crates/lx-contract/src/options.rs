//! Choices about playing and the window that belong to no page of their own.
use serde::{Deserialize, Serialize};

/// The plugin that keeps songs once played.
pub const SONG_CACHE: &str = "library.song-cache";
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptSongs {
    pub bytes: u64,
    pub songs: usize,
}
/// MB that can be chosen, and how the settings call them.
pub const SONG_ROOM: [(u32, &str); 5] = [(0, "不保存"), (500, "500 MB"), (2000, "2 GB"), (5000, "5 GB"), (20_000, "20 GB")];
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OptionsDto {
    /// Go on where the last song was after a restart.
    pub keep_position: bool,
    /// The computer does not go to sleep while music plays.
    pub keep_awake: bool,
    pub stop_on_unplug: bool,
    /// The sleep timer lets the song end first.
    pub finish_song: bool,
    /// Choosing a song forgets what the shuffled list has already played.
    pub fresh_shuffle: bool,
    /// Fetch the next song shortly before this one ends.
    pub prepare_next: bool,
    /// Megabytes that songs once played may take on this device, 0 for none. Plugin `library.song-cache`.
    pub song_cache: u32,
    /// How often a song that failed is tried again as a whole.
    pub retries: u8,
    /// How many custom sources are asked for a song, 0 for all.
    pub scripts: u8,
    /// What changes first when a song has no address: `script`, `quality`, `platform`.
    pub steps: Vec<String>,
    /// A file of less quality than it was asked for counts as a failure.
    pub strict_quality: bool,
    /// Romanised text above the translation.
    pub swap_lyrics: bool,
    /// Show lyrics in traditional characters.
    pub traditional: bool,
    /// The lyrics page: `scroll` for a list, or one line at a time as `flow`, `steps` or `tilt`.
    pub lyric_view: String,
    /// Milliseconds the lyrics move with one press.
    pub lyric_step: u16,
    /// Rays around words of these when they are sung.
    pub lyric_sparks: bool,
    /// Lines on the lyrics page: per cent of the usual size, `left`, `center` or `right`, and lit word by word.
    pub lyric_size: u16,
    pub lyric_align: String,
    pub lyric_words: bool,
    /// The screen stays on while the lyrics page is open and something plays.
    pub lyric_awake: bool,
    /// At the end of the bar on the lyrics page: how long the song is, instead of what is left of it.
    pub lyric_length: bool,
    /// Singing along: the words below the notes and the room of the notes, per cent of the usual.
    pub sing_words: u16,
    pub sing_band: u16,
    /// The mouse starts a song in a list with two clicks. A finger still needs one tap.
    pub double_click: bool,
    /// Which platform a song in a list is from.
    pub show_platform: bool,
    /// A song that is played from a search, a chart or a playlist of a platform goes into 试听列表.
    pub keep_tried: bool,
    /// How many searches are remembered, 0 for none.
    pub history: u8,
    /// Leaving the search page empties the box.
    pub clear_search: bool,
    /// What a start shows: `window`, `browser`, or empty to ask.
    pub start_in: String,
    pub close_to_tray: bool,
    /// Windows: the icon is there while the window is open as well.
    pub tray_always: bool,
    /// The icon there: `app`, `origin`, `white`, `black`, or `auto` to stand out from the taskbar.
    pub tray_icon: String,
    pub taskbar_progress: bool,
    /// The card of Windows with the song and its buttons.
    pub media_card: bool,
    /// macOS: the icon in the menu bar, and the sung line beside it.
    pub menu_bar: bool,
    pub menu_lyric: bool,
    /// `lxmusic://` links open this program.
    pub links: bool,
    /// Windows: songs in the file manager open this program. macOS asks the user, see `open_songs`.
    pub files: bool,
    /// Requests to platforms go through `proxy`, an HTTP proxy such as `127.0.0.1:7890`.
    pub proxy_on: bool,
    pub proxy: String,
    /// A list of the user's own songs on a server, and whether there is a token for it. Only `Index` changes them.
    pub song_index: String,
    pub song_index_token: bool,
    /// The address of another market of plugins, empty for the usual one.
    pub market: String,
    /// Ways to files on GitHub the user added, those that are not asked, and the one to ask first.
    pub lines: Vec<String>,
    pub lines_off: Vec<String>,
    pub line_first: String,
    /// New versions of the player: `auto` fetches them and puts them in place at the end, `tell` only says so, `off`.
    pub update: String,
    /// The same for plugins of the market.
    pub plugin_update: String,
    /// The same for sources that were imported from an address.
    pub source_update: String,
    /// Pages glide and fade.
    pub animations: bool,
    /// The MPV to use instead of the one beside this program. Names a program that is started, so only
    /// the window on this computer sets it.
    pub mpv_path: String,
    /// More arguments for MPV, one each.
    pub mpv_args: Vec<String>,
    /// MPV leaves the sound as it is: no effects, no replay gain.
    pub mpv_pure: bool,
    /// MPV has the output device to itself.
    pub mpv_exclusive: bool,
    /// Sample rate MPV converts to, 0 for that of the file.
    pub mpv_rate: u32,
    /// The open interface also listens on a port of its own, as in the original player. Any web page
    /// can use that one, and with `api_lan` any device in the network.
    pub api_on: bool,
    pub api_port: u16,
    pub api_lan: bool,
    /// The island at the top of the screen stays open, and where it was put: centre and top.
    pub island_open: bool,
    pub island_place: Option<[i32; 2]>,
    /// The lyrics fill the screen after the start.
    pub start_full: bool,
    /// Phones and cars. The big view for driving: `on`, `off`, or `auto` where the system says it is a car.
    pub car: String,
    /// The player starts with the device.
    pub boot: bool,
    /// The sung line stands where the system shows the name of the song, such as on the screen of a car.
    pub title_lyric: bool,
    pub hot_search: bool,
    /// The search page puts the cursor into the box.
    pub focus_search: bool,
    /// Left, top, width, height, and 1 for maximised.
    pub window: Option<[i32; 5]>,
}
impl Default for OptionsDto {
    fn default() -> Self {
        Self {
            keep_position: false,
            keep_awake: true,
            stop_on_unplug: false,
            finish_song: true,
            fresh_shuffle: false,
            prepare_next: true,
            song_cache: 0,
            retries: 1,
            scripts: 0,
            steps: STEPS.map(|(id, _)| id.into()).into(),
            strict_quality: false,
            swap_lyrics: false,
            traditional: false,
            lyric_view: "scroll".into(),
            lyric_step: 500,
            lyric_sparks: false,
            lyric_size: 100,
            lyric_align: "left".into(),
            lyric_words: true,
            lyric_awake: false,
            lyric_length: false,
            sing_words: 100,
            sing_band: 100,
            double_click: false,
            show_platform: true,
            keep_tried: false,
            history: 12,
            clear_search: false,
            start_in: String::new(),
            close_to_tray: false,
            tray_always: false,
            tray_icon: "app".into(),
            taskbar_progress: true,
            media_card: true,
            menu_bar: true,
            menu_lyric: false,
            links: false,
            files: false,
            proxy_on: false,
            proxy: String::new(),
            song_index: String::new(),
            song_index_token: false,
            market: String::new(),
            lines: vec![],
            lines_off: vec![],
            line_first: String::new(),
            // Phones and cars pay for what they fetch.
            plugin_update: "tell".into(),
            // A script is small, and the servers of the authors refuse old ones.
            source_update: "auto".into(),
            update: "tell".into(),
            animations: true,
            mpv_path: String::new(),
            mpv_args: vec![],
            mpv_pure: false,
            mpv_exclusive: false,
            mpv_rate: 0,
            api_on: false,
            api_port: 23330,
            api_lan: false,
            island_open: false,
            island_place: None,
            start_full: false,
            car: "auto".into(),
            boot: false,
            title_lyric: false,
            hot_search: true,
            focus_search: false,
            window: None,
        }
    }
}

pub const STEPS: [(&str, &str); 3] = [("script", "换音源"), ("quality", "降低音质"), ("platform", "换平台")];

/// The steps after `id` was chosen for one place. `None` leaves the place out.
pub fn steps_with(steps: &[String], place: usize, id: Option<&str>) -> Vec<String> {
    let mut all = steps.to_vec();
    match id {
        None if place < all.len() => {
            all.remove(place);
        }
        None => {}
        Some(id) => match all.iter().position(|s| s == id) {
            Some(old) if place < all.len() => all.swap(old, place),
            Some(_) => {}
            None if place < all.len() => all[place] = id.into(),
            None => all.push(id.into()),
        },
    }
    all
}

/// The own port of the open interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenApiDto {
    /// Empty while it is closed.
    pub addresses: Vec<String>,
    pub error: String,
}

/// The page that shows what a link brings.
pub fn link_page(link: &str) -> Option<&'static str> {
    match link.strip_prefix("lxmusic://") {
        Some(rest) if rest.starts_with("music/search/") || rest.starts_with("music/search?") => Some("search"),
        Some(rest) if rest.starts_with("songlist/") => Some("library"),
        Some(rest) if rest.starts_with("sync/join?") => Some("sync"),
        None if link.starts_with("-search=") => Some("search"),
        None if link.starts_with("-play=") => Some("library"),
        _ => None,
    }
}
/// Links for the player work without bringing the window up.
pub fn quiet_link(link: &str) -> bool {
    link.starts_with("lxmusic://player/")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum OptionsAction {
    /// Any of the fields of `OptionsDto`.
    Set { settings: serde_json::Value },
    /// The list of songs on a server. Without a `token` the one in use stays, unless the server is another.
    Index {
        url: String,
        #[serde(default)]
        token: Option<String>,
    },
    /// Takes away the songs that were kept, see `song_cache`.
    EmptySongs,
    /// Everything but the place of the window and the song index.
    Reset,
}
impl OptionsAction {
    /// Browsers and AI assistants may not choose which program is started.
    pub fn from_afar(&self) -> Result<(), String> {
        match self {
            Self::Set { settings } if settings.get("mpv_path").is_some() => Err("MPV 程序的位置只能在这台电脑的窗口里选择".into()),
            _ => Ok(()),
        }
    }
}

#[test]
fn a_step_has_one_place() {
    let all = OptionsDto::default().steps;
    assert_eq!(steps_with(&all, 0, Some("platform")), ["platform", "quality", "script"]);
    assert_eq!(steps_with(&all, 1, None), ["script", "platform"]);
    assert_eq!(steps_with(&all[..1], 2, Some("platform")), ["script", "platform"]);
    assert_eq!(steps_with(&all[..1], 0, Some("quality")), ["quality"]);
    assert_eq!(steps_with(&all[..1], 2, None), ["script"]);
}

/// Steps the menus offer for moving the lyrics, in milliseconds. Any other can be typed.
pub const LYRIC_STEPS: [u16; 7] = [50, 100, 200, 500, 1000, 2000, 5000];
/// Milliseconds as seconds without zeros at the end, with a plus if wanted: `+0.5`.
pub fn seconds(ms: i32, sign: bool) -> String {
    let text = format!("{}", f64::from(ms) / 1000.);
    if sign && ms > 0 { format!("+{text}") } else { text }
}
/// What a user typed as seconds, in milliseconds.
pub fn typed_seconds(text: &str) -> Option<i32> {
    let text = text.trim().trim_end_matches(['秒', 's', 'S']).trim_end().replace(['，', ','], ".").replace('－', "-");
    text.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| (v * 1000.).round().clamp(-600_000., 600_000.) as i32)
}

#[test]
fn seconds_are_short_and_read_back() {
    assert_eq!([seconds(500, true), seconds(-1250, true), seconds(0, true), seconds(50, false)], ["+0.5", "-1.25", "0", "0.05"]);
    assert_eq!([typed_seconds(" +0,25 秒"), typed_seconds("-1.5s"), typed_seconds("x"), typed_seconds("nan")], [Some(250), Some(-1500), None, None]);
}
