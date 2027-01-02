//! Real Official Runtime backing every default preset plugin using `lx-runtime`.

mod accounts;
mod cards;
mod relocate;
mod effects;
mod hotkeys;
mod links;
mod moving;
mod config;
mod options;
mod shuffle;
mod folia;
mod comments;
mod finder;
mod renewal;
mod scripts;
mod sing;
mod voice;
mod mpv;
mod market;
mod song_key;
mod update;
mod record;
mod plaza;
mod queue;
mod video;
mod recognize;
mod desktop;
mod download;
mod lists;
mod next;
mod screens;
mod search;
mod shelf;
mod sound;
mod sources;
mod sync;

use lx_contract::{
    CapabilityRuntime, ChartItem, DownloadTaskDto, KernelCommand, KernelSnapshot, Moved, MovingAction, LyricLineDto, PlaylistSummary,
    Memo, PluginGate, RuntimeProjection, Shared, SonglistCardDto, SyncAction, Track, Watched,
};
use lx_runtime::{
    backup, catalog,
    dislike::Rules,
    library::{Library, Song, Source as SongSource, View},
    media, original,
    online::Response,
    player::{self, Command as PlayerCmd, Status as PlayerStatus, MODES},
    store::{self, Store, HISTORY, LOVE, QUEUE},
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DEFAULT_OUTPUT: &str = "系统默认输出";
/// Prefix of the list that shows what another list holds twice.
const DOUBLES: &str = "doubles:";
/// The list on screen with every song of this computer.
const LOCAL: &str = "local:all";
/// Browsers play the sound.
const WEB_ENGINE: &str = "audio.web-stream";
/// Plays through the complete LX application when it runs.
const RELAY: &str = "integration.lx-relay";
const ORIGINAL: &str = "library.legacy-lxdb-ro";
/// What becomes of the lists of the original player after a start.
#[derive(Default)]
enum Merging {
    #[default]
    Asked,
    Running(mpsc::Receiver<Result<Option<original::Lists>, String>>),
    Done,
}

enum BgResult {
    DavFolder(lx_runtime::dav::Access,Vec<Song>),
    SongsLoaded {
        id: String,
        title: String,
        songs: Vec<Song>,
        source_plugin: String,
    },
    /// One page of a search.
    Found(search::Found),
    LyricsLoaded {
        turn: u64,
        art:Option<Arc<lx_contract::Artwork>>,
        track_key: String,
        /// `None` when the lyrics were sent before the cover.
        lines: Option<Vec<LyricLineDto>>,
    },
    /// A platform playlist accepted (or refused) a change.
    PlatformChanged { list: String, removed: Vec<String>, result: Result<String, String> },
    BackupDone(Result<String,String>),
    Relocated(relocate::Found),
    /// The song that a link names.
    Linked { name: String, song: Option<Box<Song>>, later: bool },
    Error(String),
}

fn platform_plugin(source: &str) -> Result<&'static str, String> {
    match source {
        "wy" => Ok("source.netease-public"),
        "tx" => Ok("source.qq-public"),
        "kg" => Ok("source.kugou-public"),
        "kw" => Ok("source.kuwo-public"),
        "mg" => Ok("source.migu-public"),
        "bili" => Ok("source.bilibili-public"),
        "git" => Ok("source.song-index"),
        "qs" => Ok("source.soda-public"),
        _ => lx_runtime::bus::platform(source).map(|p| lx_runtime::bus::fixed(&p.plugin)).ok_or_else(|| "没有这个音乐平台，提供它的插件可能停用了".into()),
    }
}

fn songlist_cards(list: Vec<catalog::OnlineSonglistItem>) -> Vec<SonglistCardDto> {
    list.into_iter().map(|item| SonglistCardDto {
        id: item.id,
        source: item.source,
        name: item.name,
        author: item.author,
        play_count: item.play_count,
        track_count: item.track_count,
        cover: item.cover,
        created: item.created,
        updated: item.updated,
    }).collect()
}

/// What a list on its way plays when it is here.
#[derive(Clone, Copy, PartialEq)]
enum Start {
    At(usize),
    All,
}

use screens::CatalogRequest;

/// Everything the shown track list depends on.
#[derive(PartialEq)]
struct TracksKey {
    songs: u64,
    liked: u64,
    hidden: Option<(u64, u64)>,
    filter: String,
    scripts: bool,
    missing: u64,
    source: String,
    quality: String,
    plugin: String,
}
type PlaylistsKey = (u64, u64, u64, bool);

fn lyric_lines(m: media::Media) -> Vec<LyricLineDto> {
    let mut extra = m.extra.into_iter();
    let filled = |s: String| (!s.is_empty()).then_some(s);
    m.lines
        .into_iter()
        .map(|(time_ms, text)| {
            let line = extra.next().unwrap_or_default();
            let words = line.words.iter().map(|w| lx_contract::LyricWordDto { start: w.start, duration: w.duration, from: w.from, to: w.to });
            LyricLineDto { words: words.collect(), time_ms, text, translation: filled(line.translation), roman: filled(line.roman) }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum PlayOrigin { Selection, ManualStep, Continuous }

/// An album, a chart, what was found: enough to show it again without asking the platform.
struct Been {
    id: String,
    title: String,
    plugin: String,
    view: View,
}
/// So many of them are kept, and no more songs in them than this, save for the last list.
const BEEN: (usize, usize) = (8, 3000);
/// How many lists of these sizes, the last one first, are kept.
fn kept(sizes: impl Iterator<Item = usize>) -> usize {
    let (mut lists, mut songs) = (0, 0);
    sizes.take_while(|n| {
        (lists, songs) = (lists + 1, songs + n);
        lists == 1 || lists <= BEEN.0 && songs <= BEEN.1
    }).count()
}
#[test]
fn few_lists_are_kept_to_go_back_to() {
    assert_eq!(kept([30; 20].into_iter()), 8);
    assert_eq!(kept([2000, 900, 200, 1].into_iter()), 2);
    assert_eq!((kept([9000, 1].into_iter()), kept([].into_iter())), (1, 0), "the last one always");
}

pub struct OfficialRuntime {
    shown_tracks: Memo<TracksKey, Shared<Track>>,
    shown_lists: Memo<PlaylistsKey, Shared<PlaylistSummary>>,
    shown_local: Memo<(u64, bool), usize>,
    shown_recent: Memo<(u64, bool, bool, String), Shared<Track>>,
    shown_home: Memo<(PlaylistsKey, TracksKey), lx_contract::HomeDto>,
    shown_charts: Memo<([bool; 6], u64), Shared<ChartItem>>,
    shown_downloads: Memo<u64, (Shared<DownloadTaskDto>, String)>,
    shown_conversions: Memo<u64, Shared<lx_contract::ConversionDto>>,
    catalog_request: CatalogRequest,
    /// Where to start once the requested list is here.
    play_after: Option<Start>,
    effects: effects::Effects,
    recognition: recognize::Recognition,
    comments: comments::Comments,
    finder: finder::Finder,
    song_key: song_key::SongKey,
    update: update::Update,
    record: record::Recording,
    mpv: mpv::Mpv,
    sing: sing::Sing,
    scripts: scripts::Scripts,
    /// The playing file, once all of it is here.
    playing_file: Option<PathBuf>,
    video: video::Video,
    devices: sync::Devices,
    accounts: accounts::Platforms,
    folia: folia::Folia,
    sources: sources::Sources,
    /// Short name, description, and whether it is less than asked for.
    quality_now: (String, String, bool),
    /// An online song plays in another quality than the chosen one.
    quality_off: bool,
    store_path: Option<PathBuf>,
    original: Option<PathBuf>,
    /// The lists of the original player on their way into the own ones.
    merging: Merging,
    /// Scripts from the original player on their way to the plugin host.
    moved_scripts: Vec<lx_contract::FetchedSource>,
    player_tx: player::Controller,
    player_rx: Receiver<Result<PlayerStatus, (u64, String)>>,
    dav_open:bool,
    backup_pending:bool,
    bg_tx: Sender<BgResult>,
    bg_rx: Receiver<BgResult>,

    active_playlist_id: String,
    active_playlist_title: String,
    active_source_plugin: String,
    playlist_filter: String,
    current_songs: Watched<Vec<Song>>,
    current_view: Option<View>,
    /// Lists that were on screen and that the library cannot give again, the last one at the end.
    been: Vec<Been>,
    playback_view: Option<View>,
    /// Id of the list in `playback_view`.
    playback_list: String,
    playback_title: String,
    /// A queued song plays. The list goes on at `current_idx` afterwards.
    interlude: bool,
    /// `store::revision` when `playback_view` was read.
    lists_seen: u64,
    /// The number of queued songs at a `store::queue_revision`.
    queued: std::cell::Cell<(u64, usize)>,
    /// When `position_ms` was measured.
    position_at: Instant,
    /// Waits for more of the playing song.
    stalled: bool,
    platforms: Vec<String>,
    /// The lyrics for Folia, `None` until they are loaded.
    lyric_text: Option<Arc<str>>,
    shown_song: Option<Arc<Song>>,
    player_active: bool,
    engine_config: Option<(String,bool,bool)>,
    favorites_keys: Watched<HashSet<String>>,
    /// Where the playing song is kept, for its key and the state of the library.
    kept: std::cell::RefCell<(String, u64, Vec<String>)>,

    plaza: plaza::Plaza,
    search: search::Search,
    screens: screens::Screens,

    last_search_query: String,
    search_history:Vec<String>,
    /// Songs hidden by an older version, by their key.
    disliked:Watched<HashSet<String>>,
    rules: Watched<Rules>,
    artwork:Option<Arc<lx_contract::Artwork>>,
    browser: Option<lx_runtime::browser::Task>,
    media_flags:Option<(bool,bool,bool)>,
    last_search_source: String,
    search_lists_mode: bool,

    playing: bool,
    loading: bool,
    current_song: Option<Song>,
    current_idx: Option<usize>,
    position_ms:u64,
    duration_sec: u32,
    volume: u8,
    muted:bool,
    active_mode_idx: usize,
    /// The mode of a plugin, which goes before `active_mode_idx` while the plugin runs.
    own_mode: Option<String>,
    plan: next::Plan,
    /// Orders of plugins that are being carried out.
    orders: scripts::Turns,
    speed_percent: u16,
    sound: sound::Sound,
    active_device: String,
    preferred_quality: String,
    active_lx_source: String,
    auto_skip_on_error: bool,
    /// The song could not be played and the next one is being chosen because of that.
    failed: bool,
    /// The song that is shown could not be played, and nothing was done since.
    stuck: bool,
    origin: PlayOrigin,
    cards: cards::Cards,
    relocating: bool,
    relocation: Option<Receiver<Result<String, String>>>,
    startup_auto_play: bool,
    error_skip_streak: usize,
    sleep_deadline: Option<Instant>,

    lyric_offset_ms: i32,
    show_translation: bool,
    show_roman: bool,
    desktop: desktop::Desktop,
    hotkeys: hotkeys::Hotkeys,
    options: lx_contract::OptionsDto,
    loudness: options::Loudness,
    shuffle: shuffle::Shuffle,
    /// How often the playing list was changed by hand.
    list_edits: u64,
    awake: lx_runtime::awake::Awake,
    /// The sleep timer ran out, this song may still end.
    last_one: bool,
    /// The song during which the next one was fetched.
    prepared: String,
    /// How often this song was tried again.
    tries: u8,
    /// Key of the song and second last written for the next start.
    remembered: (String, u64),
    /// The lyrics as they came. `lyrics_lines` may have other characters.
    lyrics_plain: Shared<LyricLineDto>,
    downloads: download::Downloads,
    updates: lists::Updates,
    /// What the list on screen was read at.
    shown_at: u64,
    add_first: bool,

    lyrics_lines: Shared<LyricLineDto>,
    /// Counts the requests for lyrics. What an older one finds comes too late.
    lyrics_turn: u64,
    audio_devices: Shared<String>,
    status_message: Option<String>,
    last_synced_scripts: Vec<PathBuf>,
}

impl OfficialRuntime {
    pub fn new() -> Self {
        let store_path = store::path().ok();
        let mut translation=true;
        let mut roman=true;
                let mut init_quality = String::from("320k");
        let mut init_mode = 1usize; // 默认列表循环
        let mut own_mode = None;
        let mut init_speed = 100u16;
        let mut init_lx_source = String::from("auto");
        let mut init_auto_skip = true;
        let mut init_add_first = true;
        let mut init_startup_play = false;
        let mut search_history=Vec::new();
        let mut disliked=HashSet::new();
        let mut rules = Rules::default();
        let mut init_search_source = String::from("wy");
        let mut init_saved_device: Option<String> = None;
        let mut custom = sources::Sources::default();
        let mut sound = sound::Sound::open(None);
        let mut song_key = song_key::SongKey::open(None);
        let mut record = record::Recording::open(None);
        let mut desktop = desktop::Desktop::open(None);
        let mut hotkeys = hotkeys::Hotkeys::open(None);
        let mut options = options::open(None);
        let mut loudness = None;
        let mut last: Option<options::Last> = None;
        let mut last_position = 0u64;
        let mut downloads = download::Downloads::open(None);
        let mut init_video = None;
        let mut init_plaza = None;
        let mut init_order = None;
        if let Some(ref p) = store_path {
            if let Ok(db) = Store::open(p) {
                let gone = drop_samples(p, &db);
                custom = sources::Sources::open(Some(&db));
                init_add_first = db.adds_first();
                init_video = db.get(video::PREF);
                init_plaza = db.get(plaza::PREF);
                init_order = db.get(search::ORDER);
                translation=db.get("lyric_translation").as_deref()!=Some("false");
                roman=db.get("lyric_roman").as_deref()!=Some("false");
                sound = sound::Sound::open(Some(&db));
                song_key = song_key::SongKey::open(Some(&db));
                record = record::Recording::open(Some(&db));
                desktop = desktop::Desktop::open(Some(&db));
                hotkeys = hotkeys::Hotkeys::open(Some(&db));
                config::restore_limits(&db);
                options = options::open(Some(&db));
                options::open_index(&mut options, &db);
                loudness = options::Loudness::restore(&db);
                last = db.get(options::LAST).and_then(|v| serde_json::from_str(&v).ok()).filter(|l: &options::Last| !gone.contains(&l.song.key()));
                last_position = db.get(options::POSITION).filter(|_| options.keep_position).and_then(|v| v.parse().ok()).unwrap_or(0);
                downloads = download::Downloads::open(Some(&db));
                search_history=db.get("search_history").and_then(|v|serde_json::from_str(&v).ok()).unwrap_or_default();
                disliked=db.get("disliked").and_then(|v|serde_json::from_str(&v).ok()).unwrap_or_default();
                rules = Rules::load(&db);
                if let Some(q) = db.get("preferred_quality") {
                    init_quality = q;
                }
                if let Some(m) = db.get("play_mode") {
                    match m.parse::<usize>() {
                        Ok(m) => init_mode = m.min(MODES.len() - 1),
                        Err(_) => own_mode = Some(m),
                    }
                }
                if let Some(sp) = db.get("play_speed").and_then(|s| s.parse::<u16>().ok()) {
                    init_speed = sp.clamp(50, 200);
                }
                if let Some(src) = db.get("active_lx_source").filter(|s| !s.is_empty()) {
                    init_lx_source = src;
                }
                if let Some(sk) = db.get("auto_skip_on_error") {
                    init_auto_skip = sk != "false" && sk != "0";
                }
                if let Some(ap) = db.get("startup_auto_play") {
                    init_startup_play = ap == "true" || ap == "1";
                }
                if let Some(ss) = db.get("search_source").filter(|s| !s.is_empty()) {
                    init_search_source = ss;
                }
                if let Some(dv) = db.get("audio_device").filter(|s| !s.is_empty()) {
                    init_saved_device = Some(dv);
                }
            }
        }
        lx_runtime::lx_source::set_preferred_quality(&init_quality);
        apply_lx_source_pref(&init_lx_source);

        let (player_tx, player_rx) = player::spawn_with_priority(lx_runtime::pulse::wake, Some(shelf::playing));
        let _ = player_tx.send(PlayerCmd::Mode(init_mode));
        let (volume, muted) = loudness.unwrap_or((70, false));
        let _ = player_tx.send(PlayerCmd::Volume(if muted { 0 } else { volume }));
        if init_speed != 100 {
            let _ = player_tx.send(PlayerCmd::Speed(init_speed));
        }

        let (bg_tx, bg_rx) = mpsc::channel();
        let mut audio_devices = player::devices().unwrap_or_default();
        audio_devices.insert(0, DEFAULT_OUTPUT.into());
        let active_device = init_saved_device
            .filter(|d| audio_devices.contains(d))
            .unwrap_or_else(|| DEFAULT_OUTPUT.into());
        if active_device != DEFAULT_OUTPUT {
            let _ = player_tx.send(PlayerCmd::Device(active_device.clone()));
        }

        let loads = screens::Loads::default();
        let mut rt = Self {
            shown_tracks: Default::default(),
            shown_lists: Default::default(),
            shown_local: Default::default(),
            shown_recent: Default::default(),
            shown_home: Default::default(),
            shown_charts: Default::default(),
            shown_downloads: Default::default(),
            shown_conversions: Default::default(),
            catalog_request: CatalogRequest::new(&loads),
            play_after: None,
            effects: effects::Effects::default(),
            recognition: recognize::Recognition::default(),
            comments: Default::default(),
            finder: Default::default(),
            song_key,
            update: update::Update::open(),
            record,
            mpv: Default::default(),
            sing: Default::default(),
            scripts: Default::default(),
            playing_file: None,
            video: video::Video::restore(init_video.as_deref()),
            devices: sync::Devices::default(),
            accounts: accounts::Platforms::default(),
            folia: folia::Folia::default(),
            sources: custom,
            quality_now: Default::default(),
            quality_off: false,
            store_path,
            original: lx_runtime::original::usual(),
            merging: Merging::default(),
            moved_scripts: vec![],
            player_tx,
            player_rx,
            dav_open:false,
            backup_pending:false,
            bg_tx,
            bg_rx,
            active_playlist_id: String::new(),
            active_playlist_title: String::new(),
            active_source_plugin: "library.native-sqlite".into(),
            playlist_filter: String::new(),
            current_songs: Default::default(),
            current_view: None,
            been: Vec::new(),
            playback_view: None,
            playback_list: String::new(),
            playback_title: String::new(),
            interlude: false,
            lists_seen: store::revision(),
            queued: Default::default(),
            position_at: Instant::now(),
            stalled: false,
            platforms: Vec::new(),
            lyric_text: None,
            shown_song: None,
            player_active: false,
            engine_config: None,
            favorites_keys: Default::default(),
            kept: Default::default(),
            plaza: plaza::Plaza::restore(init_plaza.as_deref(), &loads),
            screens: Default::default(),
            search: search::Search::restore(init_order.as_deref(), &loads),
            last_search_query: String::new(),
            search_history,disliked:Watched::new(disliked),rules:Watched::new(rules),artwork:None,browser:None,media_flags:None,
            last_search_source: init_search_source,
            search_lists_mode: false,
            playing: false,
            loading: false,
            current_song: None,
            current_idx: None,
            position_ms: 0,
            duration_sec: 0,
            volume,
            muted,
            active_mode_idx: init_mode,
            own_mode,
            plan: Arc::default(),
            orders: Default::default(),
            speed_percent: init_speed,
            sound,
            active_device,
            preferred_quality: init_quality,
            active_lx_source: init_lx_source,
            auto_skip_on_error: init_auto_skip,
            failed: false,
            stuck: false,
            origin: PlayOrigin::Selection,
            cards: Default::default(),
            relocating: false,
            relocation: None,
            startup_auto_play: init_startup_play,
            error_skip_streak: 0,
            sleep_deadline: None,
            lyric_offset_ms: 0,
            show_translation:translation,
            show_roman:roman,
            desktop,
            hotkeys,
            options,
            loudness: options::Loudness::known(loudness),
            shuffle: Default::default(),
            list_edits: 0,
            awake: Default::default(),
            last_one: false,
            prepared: String::new(),
            tries: 0,
            remembered: Default::default(),
            lyrics_plain: Default::default(),
            downloads,
            updates: Default::default(),
            shown_at: 0,
            add_first: init_add_first,
            lyrics_lines: Default::default(),
            lyrics_turn: 0,
            audio_devices: audio_devices.into(),
            status_message: None,
            last_synced_scripts: Vec::new(),
        };

        rt.refresh_favorites_cache();
        if rt.begin_with(last, last_position) {
            // Nobody asked for the list, so it is no news.
            rt.status_message = None;
            return rt;
        }
        if !rt.try_load_initial_real_list() {
            // Nothing to play yet.
            let _ = rt.load_native_list("default", "试听列表");
            rt.status_message = None;
        } else if let Some(first) = rt.current_songs.first().cloned() {
            rt.duration_sec = parse_duration_sec(&first.length);
            rt.current_song = Some(first);
            rt.current_idx = Some(0);
            rt.status_message = None;
        }
        rt.playback_view = rt.current_view.clone();
        rt.playback_list = rt.active_playlist_id.clone();
        rt.playback_title = rt.active_playlist_title.clone();
        rt
    }

    /// Shows what played last, ready to go on. Whether there was something.
    fn begin_with(&mut self, last: Option<options::Last>, position: u64) -> bool {
        let Some(last) = last else { return false };
        let key = last.song.key();
        let name = || {
            let id = last.list.strip_prefix("native:")?;
            let lists = Store::open(self.store_path.as_ref()?).ok()?.lists().ok()?;
            lists.into_iter().find(|l| l.id == id).map(|l| (store::shown_name(&l.id, l.name), l.id)).map(|(name, id)| (id, name))
        };
        let shown = match name() {
            Some((id, name)) => self.load_native_list(&id, &name).is_ok(),
            None if last.list == LOCAL => self.show_local().is_ok(),
            None => self.try_load_initial_real_list(),
        };
        if !shown {
            return false;
        }
        self.current_idx = self.current_songs.iter().position(|s| s.key() == key).filter(|_| self.active_playlist_id == last.list);
        // A song from elsewhere, such as a chart, plays by itself.
        self.interlude = self.current_idx.is_none();
        self.current_idx.get_or_insert(0);
        self.duration_sec = parse_duration_sec(&last.song.length);
        self.position_ms = if position / 1000 + 5 < u64::from(self.duration_sec) || self.duration_sec == 0 { position } else { 0 };
        let list = if self.interlude { "" } else { &self.active_playlist_id };
        self.remembered = (format!("{list}\n{key}"), self.position_ms / 1000);
        self.current_song = Some(last.song);
        self.playback_view = self.current_view.clone();
        self.playback_list = self.active_playlist_id.clone();
        self.playback_title = self.active_playlist_title.clone();
        true
    }
    /// Writes what the next start begins with.
    fn remember(&mut self, at_once: bool) {
        if let Some(text) = self.loudness.due((self.volume, self.muted), at_once) {
            self.save_pref(options::VOLUME, &text);
        }
        let Some(song) = &self.current_song else { return };
        let (key, second) = (song.key(), self.position_now() / 1000);
        let list = if self.interlude { "" } else { &self.playback_list };
        let place = format!("{list}\n{key}");
        if self.remembered.0 != place {
            if !self.player_active {
                return;
            }
            if let Ok(text) = serde_json::to_string(&options::Last { list: list.into(), song: song.clone() }) {
                self.save_pref(options::LAST, &text);
            }
        } else if !self.options.keep_position || second == self.remembered.1 || !at_once && second.abs_diff(self.remembered.1) < 5 {
            return;
        }
        if self.options.keep_position {
            self.save_pref(options::POSITION, &self.position_now().to_string());
        }
        self.remembered = (place, second);
    }
    /// The song after this one, without playing it.
    fn upcoming(&mut self, gate: &dyn PluginGate) -> Option<Song> {
        if gate.is_plugin_enabled("library.native-sqlite") {
            if let Some(song) = self.queued_song(gate) {
                return Some(song);
            }
        }
        let view = self.playback_view.clone()?;
        let index = self.compute_next_index(self.current_idx.unwrap_or(0), view.len(), false)?;
        view.song(index).ok().filter(|s| !self.hides(s, gate))
    }
    /// The lyrics in the characters the user wants.
    fn set_lyrics(&mut self, lines: Shared<LyricLineDto>) {
        self.lyrics_lines = if self.options.traditional {
            use lx_runtime::chinese::traditional;
            let change = |line: &LyricLineDto| LyricLineDto { text: traditional(&line.text), translation: line.translation.as_deref().map(traditional), ..line.clone() };
            Arc::new(lines.iter().map(change).collect())
        } else {
            lines.clone()
        };
        self.lyrics_plain = lines;
        self.compose_lyric();
    }

    fn save_pref(&self, key: &str, val: &str) {
        if let Some(ref p) = self.store_path {
            if let Ok(db) = Store::open(p) {
                let _ = db.set(key, val);
            }
        }
    }

    fn queue_count(&self) -> usize {
        let revision = store::queue_revision();
        if self.queued.get().0 != revision {
            self.queued.set((revision, self.count_queue()));
        }
        self.queued.get().1
    }
    fn count_queue(&self) -> usize {
        if let Some(ref p) = self.store_path {
            if let Ok(db) = Store::open(p) {
                if let Ok(keys) = db.keys(QUEUE, "") {
                    return keys.len();
                }
            }
        }
        0
    }

    /// Peek at the first eligible song without consuming it.
    fn queued_song(&self, gate: &dyn PluginGate) -> Option<Song> {
        if self.queue_count() == 0 {
            return None;
        }
        let p = self.store_path.as_ref()?;
        let db = Store::open(p).ok()?;
        let keys = db.keys(QUEUE, "").ok()?;
        let songs = db.fetch(QUEUE, keys.iter()).ok()?;
        songs.into_iter().find(|s| !self.hides(s, gate))
    }

    fn step_in_list(&mut self, next: bool, manual: bool, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let Some(view)=self.playback_view.clone().or_else(||self.current_view.clone()) else{return Ok(None);};
        let len=view.len();
        if len==0{return Ok(None);}
        let cur=self.current_idx.unwrap_or(0).min(len-1);
        // Back from a queued song means the song of the list it interrupted.
        let mode = self.mode_now();
        let back = self.shuffle.back().filter(|i| *i < len && (mode == 2 || mode >= MODES.len()));
        let mut index=if self.current_idx.is_none() && next && !self.interlude {0} else if self.interlude && !next {cur} else if let (false, Some(back)) = (next, back) {back} else if next || mode==2 {
            let usual=self.compute_next_index(cur,len,manual);
            let Some(i)=self.next_by_plugin(&view,cur,manual,usual).unwrap_or(usual) else{return Ok(None);};
            i
        }else{(cur+len-1)%len};
        for _ in 0..len {
            if !self.hides(&view.song(index).map_err(|e|e.to_string())?, gate) {
                return self.play_index(view,index,self.playback_list.clone(),gate);
            }
            if !manual && mode==0 && index+1==len{return Ok(None);}
            index=if next{(index+1)%len}else{(index+len-1)%len};
        }
        Err("当前列表的歌曲已全部屏蔽".into())
    }
    fn compute_next_index(&mut self, cur: usize, len: usize, manual: bool) -> Option<usize> {
        if len == 0 {
            return None;
        }
        match self.mode_now() {
            // 2 = 随机播放
            2 if len > 1 => {
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .subsec_nanos() as usize;
                Some(self.shuffle.next(cur, len, |n| (seed / 97) % n))
            }
            // 3 = 单曲循环 (自动切歌时重复当前，手动点下一首切下一曲)
            3 if !manual => Some(cur),
            // 4 = 播完停止
            4 if !manual => None,
            // 0 = 顺序播放 (自动到末尾停)
            0 if !manual && cur + 1 >= len => None,
            // 1 = 列表循环 或 手动切歌
            _ => Some((cur + 1) % len),
        }
    }

    fn hides(&self, song: &Song, gate: &dyn PluginGate) -> bool {
        (!self.disliked.is_empty() || !self.rules.is_empty())
            && gate.is_plugin_enabled("library.dislike-list")
            && (self.disliked.contains(&song.key()) || self.rules.blocking(song).is_some())
    }

    /// Another device changed the lists. Playback goes on with the list it started from.
    fn reload_shared(&mut self) {
        self.refresh_favorites_cache();
        let Some(db) = self.store_path.as_ref().and_then(|p| Store::open(p).ok()) else { return };
        *self.rules = Rules::load(&db);
        self.show_again();
    }
    /// Another list comes on screen. The one that is there can be opened again by its id.
    fn leave(&mut self) {
        let id = self.active_playlist_id.clone();
        if id.is_empty() || id == LOCAL || self.own_list().is_some() {
            return;
        }
        self.been.retain(|b| b.id != id);
        let Ok(view) = Library::Songs(Arc::new(self.current_songs.clone())).search("") else { return };
        self.been.push(Been { id, title: self.active_playlist_title.clone(), plugin: self.active_source_plugin.clone(), view });
        let keep = kept(self.been.iter().rev().map(|b| b.view.len()));
        self.been.drain(..self.been.len() - keep);
    }
    /// Shows a list again that was left, or the one that plays.
    fn back_to(&mut self, id: &str, gate: &dyn PluginGate) -> Result<(), String> {
        if id == self.active_playlist_id {
            return Ok(());
        }
        let (title, plugin, view) = match (self.been.iter().find(|b| b.id == id), &self.playback_view) {
            (Some(b), _) => (b.title.clone(), b.plugin.clone(), b.view.clone()),
            (None, Some(view)) if id == self.playback_list => (self.playback_title.clone(), String::new(), view.clone()),
            _ => return Err("歌单不存在".into()),
        };
        if !plugin.is_empty() && !gate.is_plugin_enabled(&plugin) {
            return Err("提供这个歌单的插件已停用，请在插件中心启用".into());
        }
        let songs = view.all_songs().map_err(|e| e.to_string())?;
        self.leave();
        self.playlist_filter.clear();
        self.catalog_request.cancel();
        self.play_after = None;
        self.active_playlist_id = id.into();
        self.search.resume(id);
        (self.active_playlist_title, self.active_source_plugin, self.current_view) = (title, plugin, Some(view));
        self.status_message = None;
        *self.current_songs = songs;
        Ok(())
    }
    /// Id in the library of the list on screen, or of the list whose doubles are shown.
    fn own_list(&self) -> Option<&str> {
        self.active_playlist_id.strip_prefix("native:").or_else(|| self.active_playlist_id.strip_prefix(DOUBLES))
    }
    fn visible_revision(&self) -> u64 {
        let special = match self.own_list() {
            Some(HISTORY) => store::history_revision(),
            Some(QUEUE) => store::queue_revision(),
            _ => 0,
        };
        store::revision() + special
    }
    /// Reads the list on screen again after it changed.
    fn show_again(&mut self) {
        self.shown_at = self.visible_revision();
        if self.active_playlist_id == LOCAL {
            let (filter, message) = (std::mem::take(&mut self.playlist_filter), self.status_message.clone());
            let _ = self.show_local();
            self.playlist_filter = filter;
            self.status_message = message;
            return;
        }
        let Some(id) = self.own_list().map(str::to_owned) else { return };
        let Some(path) = self.store_path.clone() else { return };
        let list = Store::open(&path).and_then(|db| db.lists()).unwrap_or_default().into_iter().find(|l| l.id == id);
        let (name, id) = list.map_or_else(|| ("我喜欢".to_owned(), LOVE.to_owned()), |l| (store::shown_name(&l.id, l.name), l.id));
        if self.active_playlist_id.starts_with(DOUBLES) {
            if let Ok(songs) = Library::Saved(path.clone(), id.clone()).search("").and_then(|v| v.all_songs()) {
                self.show_doubles(&id, &name, songs);
            }
            return;
        }
        let (filter, message) = (std::mem::take(&mut self.playlist_filter), self.status_message.clone());
        let _ = self.load_native_list(&id, &name);
        self.playlist_filter = filter;
        self.status_message = message;
    }
    /// The songs of this computer.
    fn show_local(&mut self) -> Result<(), String> {
        let path = self.store_path.as_ref().ok_or("原生曲库不可用")?;
        let songs = Store::open(path).and_then(|db| db.of_this_computer()).map_err(|e| e.to_string())?;
        self.leave();
        self.playlist_filter.clear();
        self.active_playlist_id = LOCAL.into();
        self.active_playlist_title = "本地音乐".into();
        self.active_source_plugin = "library.local-folder".into();
        self.current_view = Library::Songs(Arc::new(songs.clone())).search("").ok();
        self.status_message = None;
        lx_runtime::missing::look(&songs);
        *self.current_songs = songs;
        Ok(())
    }
    fn show_doubles(&mut self, id: &str, name: &str, songs: Vec<Song>) -> usize {
        let songs: Vec<Song> = lx_runtime::lists::doubles(&songs).into_iter().map(|i| songs[i].clone()).collect();
        let count = songs.len();
        self.leave();
        self.catalog_request.cancel();
        self.active_playlist_id = format!("{DOUBLES}{id}");
        self.active_playlist_title = format!("「{name}」中重复的歌曲");
        self.active_source_plugin = lists::LIBRARY.into();
        self.current_view = Library::Songs(Arc::new(songs.clone())).search("").ok();
        *self.current_songs = songs;
        count
    }
    /// The playlist of a platform on screen.
    fn origin(&self) -> Option<lx_runtime::lists::Origin> {
        use lx_runtime::lists::Origin;
        let mut parts = self.active_playlist_id.splitn(3, ':');
        let (kind, source, id) = (parts.next()?, parts.next()?, parts.next()?);
        match kind {
            "songlist" => Some(Origin::playlist(source, id.parse().ok()?)),
            "chart" => Some(Origin::chart(source, id.parse().ok()?)),
            "shared" => Some(Origin { source: source.into(), id: id.into() }),
            _ => None,
        }
    }
    fn library(&self, gate: &dyn PluginGate) -> Result<Store, String> {
        if !gate.is_plugin_enabled(lists::LIBRARY) {
            return Err("原生曲库插件已停用，请在插件中心启用".into());
        }
        Store::open(self.store_path.as_ref().ok_or("原生曲库未就绪")?).map_err(|e| e.to_string())
    }

    fn change_lists(&mut self, action: &lx_contract::ListsAction, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        use lx_contract::ListsAction::*;
        use lx_runtime::lists::{By, Order};
        let error = |e: Box<dyn std::error::Error>| e.to_string();
        let raw = |id: &str| id.strip_prefix("native:").unwrap_or(id).to_owned();
        if let Remove { track_ids, list_id, confirmation } = action {
            if !confirmation.is_empty() && !self.is_local(list_id) {
                return Err(lx_runtime::lists::REMOVAL_CHANGED.into());
            }
            if let Some(place) = self.accounts.editable(&self.active_playlist_id).filter(|_| !track_ids.is_empty() && list_id.is_empty()) {
                let songs = self.shown_songs(track_ids)?;
                return Ok(Some(self.change_platform(place, songs, false)));
            }
        }
        let db = self.library(gate)?;
        let named = |id: &str| db.lists().map_err(error)?.into_iter().find(|l| l.id == id).map(|l| store::shown_name(&l.id, l.name)).ok_or_else(|| "没有这个歌单".to_owned());
        // Told only where a list did follow its platform.
        let told = |news: String, stopped: bool| if stopped { format!("{news}，{}", lists::STOPPED) } else { news };
        let what = |songs: &[Song]| if let [song] = songs { format!("「{}」", song.name) } else { format!("{} 首歌曲", songs.len()) };
        let message = match action {
            Add { list_id, new_list, track_ids, take } => {
                // The playlist is open beside any page, and what plays may come from a list that is not on screen.
                let songs = self.known_songs(track_ids, &if *take { Default::default() } else { self.queued_songs(track_ids) })?;
                if songs.is_empty() {
                    return Err("这里没有歌曲".into());
                }
                let to = if list_id.is_empty() { db.name(None, new_list).map_err(error)? } else { raw(list_id) };
                let name = named(&to)?;
                let from = self.own_list().filter(|_| *take).map(str::to_owned);
                if from.as_deref() == Some(to.as_str()) {
                    return Err("歌曲已经在这个歌单里".into());
                }
                let (added, stopped) = match &from {
                    Some(from) => db.move_songs(from, &to, &songs.iter().map(Song::key).collect::<Vec<_>>()),
                    None => db.add(&to, &songs).map(|n| (n, false)),
                }
                .map_err(error)?;
                let news = match (from.is_some(), added) {
                    (false, 0) => format!("「{name}」里已经有了"),
                    (moved, added) => {
                        let have = if added < songs.len() && !moved { format!("，{} 首已经有了", songs.len() - added) } else { String::new() };
                        format!("已将{}{}「{name}」{have}", what(&songs), if moved { "移动到" } else { "添加到" })
                    }
                };
                told(news, stopped)
            }
            Put { list_id, track_id, on } => {
                let id = raw(list_id);
                if [HISTORY, QUEUE].contains(&id.as_str()) {
                    return Err("请选择自己的歌单".into());
                }
                let name = named(&id)?;
                let songs = self.shown_songs(std::slice::from_ref(track_id))?;
                let mut stopped = false;
                if *on {
                    db.add(&id, &songs).map_err(error)?;
                } else {
                    let taken = db.take(&id, Some(std::slice::from_ref(track_id))).map_err(error)?;
                    stopped = taken.stopped();
                    self.cards.taken(&self.screens.now, &told(format!("已从「{name}」移除"), stopped), taken);
                }
                if id == LOVE {
                    self.refresh_favorites_cache();
                }
                if *on { format!("已收藏到「{name}」") } else { told(format!("已从「{name}」移除"), stopped) }
            }
            Remove { track_ids, list_id, confirmation } => {
                if track_ids.is_empty() {
                    return Err("请指定要移除的歌曲".into());
                }
                let songs = self.shown_songs(track_ids)?;
                let removed = |from: &str| match songs.as_slice() {
                    [song] => format!("已从{from}移除「{}」", song.name),
                    _ => format!("已从{from}移除 {} 首", songs.len()),
                };
                let (text, taken) = if self.is_local(list_id) {
                    let plan = self.cards.approved(&self.screens.now, confirmation)?;
                    (removed("本地音乐"), db.take_local(track_ids, &plan).map_err(error)?)
                } else {
                    let id = if list_id.is_empty() { self.own_list().ok_or("这里的歌曲不能移除")?.to_owned() } else { raw(list_id) };
                    named(&id)?;
                    (removed("歌单"), db.take(&id, Some(track_ids)).map_err(error)?)
                };
                let text = told(text, taken.stopped());
                self.cards.taken(&self.screens.now, &text, taken);
                text
            }
            AskRemove { track_ids, list_id } => return self.before_removing(track_ids, list_id, &db),
            Undo { operation_id } => self.undo(&db, operation_id, gate)?,
            Dismiss => {
                self.cards.plays();
                return Ok(None);
            }
            Relocate { track_id, path } => return self.relocate(track_id, Path::new(path.trim())),
            // The two songs that come along are no list of the library.
            Play { list_id, .. } if !list_id.starts_with("native:") && list_id != LOCAL => {
                self.handle(&KernelCommand::OpenPlaylist { playlist_id: list_id.clone() }, gate)?;
                return self.handle(&KernelCommand::PlayAll { shuffle: false, list_id: String::new() }, gate);
            }
            Play { list_id, track_id } => {
                let local = list_id == LOCAL;
                let songs = if local { Library::Songs(Arc::new(db.of_this_computer().map_err(error)?)) } else { Library::Saved(self.store_path.clone().unwrap_or_default(), raw(list_id)) };
                let view = songs.search("").map_err(error)?;
                if view.len() == 0 {
                    return Err(if local { "还没有本地音乐".into() } else { format!("「{}」里没有歌曲", named(&raw(list_id))?) });
                }
                let at = (0..view.len()).find(|i| track_id.is_empty() || view.key(*i).as_ref() == Some(track_id)).ok_or("歌单里没有这首歌")?;
                self.chose(if track_id.is_empty() { PlayOrigin::Continuous } else { PlayOrigin::Selection });
                if self.options.fresh_shuffle {
                    self.shuffle = Default::default();
                }
                return self.play_index(view, at, if local { LOCAL.into() } else { format!("native:{}", raw(list_id)) }, gate);
            }
            Queue { track_ids } => {
                let songs = self.shown_songs(track_ids)?;
                let added = db.add(QUEUE, &songs).map_err(error)?;
                if added == 0 { "已在「下一首播放」中".into() } else { format!("已加入「下一首播放」：{}", what(&songs)) }
            }
            Dislike { track_ids } => {
                if !gate.is_plugin_enabled("library.dislike-list") {
                    return Err("歌曲屏蔽插件已停用".into());
                }
                if track_ids.is_empty() {
                    return Err("请指定要屏蔽的歌曲".into());
                }
                let songs = self.shown_songs(track_ids)?;
                *self.rules = Rules::edit(&db, |r| songs.iter().for_each(|s| r.add(&s.name, &s.artist))).map_err(error)?;
                format!("已屏蔽{}，可在设置中恢复", what(&songs))
            }
            Place { track_ids, position, before, after } => {
                let id = self.active_playlist_id.strip_prefix("native:").ok_or("只能调整自己歌单里的顺序")?.to_owned();
                let songs = self.shown_songs(track_ids)?;
                if track_ids.is_empty() {
                    return Err("请指定要移动的歌曲".into());
                }
                match (position, before, after) {
                    (Some(0), None, None) => return Err("位置从 1 开始".into()),
                    (Some(n), None, None) => {
                        let stopped = db.put_at(&id, track_ids, n - 1).map_err(error)?;
                        told(format!("已将{}移到第 {} 位", what(&songs), (*n).min(self.current_songs.len())), stopped)
                    }
                    (None, Some(other), None) | (None, None, Some(other)) => {
                        // The list shows it, so it is told only when something else changed as well.
                        match db.put_beside(&id, track_ids, other, after.is_some()).map_err(error)? {
                            true => told("已调整顺序".into(), true),
                            false => String::new(),
                        }
                    }
                    _ => return Err("position、before 和 after 要填一个，也只能填一个".into()),
                }
            }
            Sort { list_id, by, order } => {
                let id = raw(list_id);
                let name = named(&id)?;
                let order = match order.as_str() {
                    "" | "up" => Order::Up,
                    "down" => Order::Down,
                    "random" => Order::Random,
                    _ => return Err("顺序只能是 up、down 或 random".into()),
                };
                let by = match by.as_str() {
                    "" | "name" => By::Name,
                    "artist" => By::Artist,
                    "album" => By::Album,
                    "duration" => By::Duration,
                    "platform" => By::Platform,
                    _ => return Err("只能按 name、artist、album、duration 或 platform 排序".into()),
                };
                let stopped = db.sort(&id, by, order).map_err(error)?;
                told(format!("已为「{name}」重新排序"), stopped)
            }
            Clear { list_id } => {
                let id = raw(list_id);
                if id.contains(':') {
                    return Err("只能清空本地歌单".into());
                }
                let name = named(&id)?;
                let taken = db.take(&id, None).map_err(error)?;
                let text = told(format!("已清空「{name}」"), taken.stopped());
                self.cards.taken(&self.screens.now, &text, taken);
                // These two are not followed while they play, see `follow_list`.
                if self.playback_list == format!("native:{id}") && [HISTORY, QUEUE].contains(&id.as_str()) {
                    self.playback_view = Library::Saved(self.store_path.clone().unwrap_or_default(), id.clone()).search("").ok();
                    self.folia.hub.list_changed();
                }
                text
            }
            Doubles { list_id } => {
                let id = raw(list_id);
                let name = named(&id)?;
                let songs = Library::Saved(self.store_path.clone().unwrap_or_default(), id.clone()).search("").and_then(|v| v.all_songs()).map_err(error)?;
                if lx_runtime::lists::doubles(&songs).is_empty() {
                    format!("「{name}」里没有重复的歌曲")
                } else {
                    self.playlist_filter.clear();
                    self.leave_catalog();
                    let count = self.show_doubles(&id, &name, songs);
                    format!("「{name}」里有 {count} 首歌曲可能重复")
                }
            }
            Arrange { list_id, position } => {
                db.arrange(&raw(list_id), position.saturating_sub(1)).map_err(error)?;
                return Ok(None);
            }
            Keep { name } => {
                let Some(origin) = self.origin() else {
                    let name = Some(name.clone()).filter(|n| !n.trim().is_empty());
                    return self.handle(&KernelCommand::SaveCurrentToPlaylist { name }, gate);
                };
                if self.current_songs.is_empty() {
                    return Err("当前列表没有可收藏的歌曲".into());
                }
                if let Some((_, name)) = db.collected(&origin.source, &origin.id).map_err(error)? {
                    return Err(format!("已经收藏过了，见歌单「{name}」"));
                }
                let name = if name.trim().is_empty() { self.active_playlist_title.clone() } else { name.trim().to_owned() };
                let id = db.adopt(&name, &origin, &self.current_songs).map_err(error)?;
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                // The same playlist may have been here before.
                db.set_follow(&id, |f| *f = lx_runtime::lists::Follow { updated: now, cut: f.cut + 1, ..Default::default() }).map_err(error)?;
                self.updates.forget_trouble(&id);
                format!("已收藏为歌单「{name}」（{} 首），可随时从平台更新", self.current_songs.len())
            }
            Update { list_id } => {
                let all = db.details().map_err(error)?;
                let wanted: Vec<_> = all.into_iter().filter(|l| list_id.is_empty() && l.origin.is_some() || l.id == raw(list_id)).collect();
                let first = wanted.first().ok_or("没有从平台收藏的歌单")?;
                if wanted.len() == 1 {
                    let source = &first.origin.as_ref().ok_or("这个歌单不是从平台收藏的，无法更新")?.source;
                    if let Some(why) = lists::closed(gate, source) {
                        return Err(why);
                    }
                }
                let text = if wanted.len() == 1 { format!("正在更新「{}」…", first.name) } else { format!("正在更新 {} 个歌单…", wanted.len()) };
                let ids = wanted.into_iter().filter(|l| l.origin.as_ref().is_some_and(|o| lists::allowed(gate, &o.source))).map(|l| l.id).collect();
                self.updates.start(self.store_path.clone().unwrap_or_default(), ids, false, true);
                text
            }
            Follow { list_id, on } => {
                let id = raw(list_id);
                let name = named(&id)?;
                let origin = db.origin(&id).map_err(error)?;
                if *on && origin.is_none() {
                    return Err("这个歌单不是从平台收藏的，无法和平台同步".into());
                }
                db.set_follow(&id, |f| {
                    f.auto = *on;
                    f.removed.clear();
                })
                .map_err(error)?;
                self.updates.forget_trouble(&id);
                match origin.filter(|_| *on).map(|o| lists::closed(gate, &o.source)) {
                    None => format!("「{name}」不再和平台自动同步"),
                    // The mark stays: the user wants it, and it goes on once the plugin is back.
                    Some(Some(why)) => {
                        self.updates.fail(&id, why.clone());
                        format!("更新失败：「{name}」{why}")
                    }
                    Some(None) => {
                        self.updates.start(self.store_path.clone().unwrap_or_default(), vec![id], true, true);
                        format!("正在和平台同步「{name}」，歌单内容会和平台一致…")
                    }
                }
            }
            AddFiles { list_id, paths } => {
                if !gate.is_plugin_enabled("library.local-folder") {
                    return Err("本地文件夹扫描插件已停用".into());
                }
                let id = raw(list_id);
                let name = named(&id)?;
                let mut files = Vec::new();
                for path in paths {
                    collect_audio_files(Path::new(path), &mut files);
                }
                if files.is_empty() {
                    return Err("未发现支持的音频文件 (mp3/flac/wav/m4a/ogg/aac)".into());
                }
                let songs: Vec<Song> = files.into_iter().map(media::tags).collect();
                let added = db.add(&id, &songs).map_err(error)?;
                format!("已将 {added} 首本地歌曲添加到「{name}」")
            }
            Export { list_id, path } => {
                let id = raw(list_id);
                let name = named(&id)?;
                // In the file it has the name it always had.
                let kept = if id == QUEUE { store::QUEUE_ONCE } else { &name };
                if !Path::new(path).is_absolute() {
                    return Err("请填写完整的保存路径".into());
                }
                let view = Library::Saved(self.store_path.clone().unwrap_or_default(), id.clone()).search("").map_err(error)?;
                backup::export_view(Path::new(path), kept, db.origin(&id).map_err(error)?.as_ref(), &view).map_err(error)?;
                format!("已导出「{name}」的 {} 首歌曲", view.len())
            }
            AddFirst { on } => {
                self.add_first = *on;
                self.save_pref("add_first", if *on { "true" } else { "false" });
                return Ok(None);
            }
        };
        self.updates.touch();
        self.refresh_favorites_cache();
        self.show_again();
        Ok(Some(message).filter(|m| !m.is_empty()))
    }

    /// Follow changes of the list that plays: new songs come up, removed ones do not.
    fn follow_list(&mut self) {
        let revision = store::revision();
        if std::mem::replace(&mut self.lists_seen, revision) == revision {
            return;
        }
        let Some(path) = &self.store_path else { return };
        let new = if self.playback_list == LOCAL {
            Store::open(path).and_then(|db| db.of_this_computer()).and_then(|songs| Library::Songs(Arc::new(songs)).search(""))
        } else {
            let Some(id) = self.playback_list.strip_prefix("native:").filter(|id| ![HISTORY, QUEUE].contains(id)) else { return };
            Library::Saved(path.clone(), id.into()).search("")
        };
        let (Some(old), Ok(new)) = (&self.playback_view, new) else { return };
        let at = self.current_idx.unwrap_or(0);
        // When the song itself is gone, the next one is the first that stood after it.
        // After a removal the cursor may be the predecessor, not the song that
        // is still audible. An undo must find the latter even if its old index was zero.
        let audible = self.current_song.as_ref().filter(|_| !self.interlude).map(Song::key);
        let anchor = audible.or_else(|| old.key(at));
        if let Some(place) = anchor.as_deref().and_then(|key| new.position(key)) {
            self.current_idx = Some(place);
        } else if self.current_idx.is_some() {
            // Build the reverse lookup only on the exceptional path. A whole
            // missing album must not cause a quadratic scan of the new list.
            let positions: std::collections::HashMap<_, _> = (0..new.len()).filter_map(|i| Some((new.key(i)?, i))).collect();
            self.current_idx = match (at + 1..old.len()).find_map(|i| positions.get(&old.key(i)?)) {
                Some(next) => next.checked_sub(1),
                None => new.len().checked_sub(1),
            };
        }
        self.playback_view = Some(new);
        self.list_edits += 1;
        self.prepared.clear();
        self.plan_next();
        self.folia.hub.list_changed();
    }

    fn follow_folia(&mut self, gate: &dyn PluginGate) {
        self.folia.poll(gate, self.store_path.as_deref());
        if !self.folia.running() {
            return;
        }
        self.folia.hub.set_access(lx_runtime::folia::Access {
            sources: Self::enabled_platform_sources(gate),
            scripts: lx_runtime::lx_source::has_active_scripts(),
            db: self.store_path.clone().filter(|_| gate.is_plugin_enabled("library.native-sqlite")),
            accounts: self.accounts.handle(),
            view: self.playback_view.clone(),
        });
        while let Some(ask) = self.folia.next_ask() {
            let result = self.serve_folia(&ask.order, gate);
            // The answer must already show in the state that Folia reads next.
            self.publish_folia();
            ask.done(result);
        }
        self.publish_folia();
    }
    fn publish_folia(&mut self) {
        let same = match (&self.shown_song, &self.current_song) {
            (Some(a), Some(b)) => a.key() == b.key(),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.shown_song = self.current_song.clone().map(Arc::new);
        }
        let now = lx_runtime::folia::Playing {
            song: self.shown_song.clone(),
            list: self.playback_list.clone(),
            later: self.interlude,
            waiting: self.queue_count(),
            active: self.player_active || self.loading || self.playing,
            playing: self.playing,
            loading: self.loading,
            position_ms: self.position_ms,
            duration_ms: u64::from(self.duration_sec) * 1000,
            rate: f64::from(self.speed_percent) / 100.,
            volume: self.volume,
            muted: self.muted,
            mode: lx_runtime::folia::mode_name(self.mode_now()),
            quality: self.preferred_quality.clone(),
            lyric: self.lyric_text.clone(),
        };
        self.folia.hub.set_view(self.playback_view.clone());
        self.folia.hub.publish(now, self.position_at);
    }
    fn serve_folia(&mut self, order: &lx_runtime::folia::Order, gate: &dyn PluginGate) -> Result<(), String> {
        use lx_runtime::folia::{Control, Order};
        let idle = !self.player_active && !self.loading;
        let command = match order {
            Order::Play { view, index, list } => {
                self.chose(PlayOrigin::Continuous);
                self.lists_seen = store::revision();
                return self.play_index(view.clone(), *index, list.clone(), gate).map(drop);
            }
            Order::Later { only_idle } => {
                return if *only_idle && !idle { Ok(()) } else { self.step(true, true, gate).map(drop) };
            }
            Order::Edited => {
                self.reload_shared();
                self.follow_list();
                return Ok(());
            }
            Order::Control(control) => match control {
                Control::Pause(paused) => {
                    if !idle {
                        return self.player_tx.send(PlayerCmd::Pause(*paused)).map_err(|_| "播放器已退出".into());
                    }
                    if *paused {
                        return Ok(());
                    }
                    KernelCommand::TogglePlay
                }
                Control::Toggle => KernelCommand::TogglePlay,
                Control::Next => KernelCommand::NextTrack,
                Control::Previous => KernelCommand::PrevTrack,
                Control::Seek(position_ms) => KernelCommand::SeekMs { position_ms: *position_ms },
                // Moving the volume in Folia leaves the sound off when it was switched off.
                Control::Volume(volume) if self.muted => {
                    self.volume = *volume;
                    return Ok(());
                }
                Control::Volume(volume) => KernelCommand::SetVolume { volume: *volume },
                Control::Mute(muted) => KernelCommand::SetMuted { muted: *muted },
                Control::Speed(speed_percent) => KernelCommand::SetSpeed { speed_percent: *speed_percent },
                Control::Mode(index) => KernelCommand::SetPlaybackMode { index: *index },
                Control::Quality(quality) => KernelCommand::SetPreferredQuality { quality: quality.clone() },
            },
        };
        self.handle(&command, gate).map(drop)
    }
    /// A song that began with what its platform gives to everybody goes on with what the custom sources have.
    fn ask_sources(&mut self) {
        let platform = self.current_song.as_ref().and_then(|s| s.info().ok()).and_then(|v| v["source"].as_str().map(str::to_owned)).unwrap_or_default();
        if self.player_active && self.quality_off && ["wy", "qs"].contains(&platform.as_str()) && lx_runtime::lx_source::covers(&platform) {
            let _ = self.player_tx.send(PlayerCmd::Reload);
        }
    }
    /// The lyrics as shown here, for Folia.
    fn compose_lyric(&mut self) {
        let verses = self.lyrics_lines.iter().map(|line| lx_runtime::folia::Verse {
            time: line.time_ms,
            text: &line.text,
            translation: line.translation.as_deref().unwrap_or_default(),
            roman: line.roman.as_deref().unwrap_or_default(),
            words: line
                .words
                .iter()
                .filter_map(|w| Some(lx_runtime::folia::Word { start: w.start, duration: w.duration, text: line.text.get(w.from..w.to)? }))
                .collect(),
        });
        let text = lx_runtime::folia::compose(verses, self.lyric_offset_ms.into());
        self.lyric_text = Some(text.unwrap_or_default().into());
    }

    fn kept_in(&self, gate: &dyn PluginGate) -> Vec<String> {
        let (Some(song), Some(path)) = (&self.current_song, &self.store_path) else { return Vec::new() };
        if !gate.is_plugin_enabled(lists::LIBRARY) {
            return Vec::new();
        }
        let (key, state) = (song.key(), store::revision());
        let mut kept = self.kept.borrow_mut();
        if kept.0 != key || kept.1 != state {
            let lists = Store::open(path).and_then(|db| db.holding(&key)).unwrap_or_default();
            *kept = (key, state, lists.into_iter().map(|id| format!("native:{id}")).collect());
        }
        kept.2.clone()
    }
    fn refresh_favorites_cache(&mut self) {
        self.favorites_keys.clear();
        if let Some(ref p) = self.store_path {
            if let Ok(db) = Store::open(p) {
                if let Ok(keys) = db.keys(LOVE, "") {
                    for k in keys {
                        self.favorites_keys.insert(k);
                    }
                }
            }
        }
    }

    fn try_load_initial_real_list(&mut self) -> bool {
        if let Some(ref p) = self.store_path {
            if let Ok(db) = Store::open(p) {
                if let Ok(lists) = db.lists() {
                    if let Some(non_empty) = lists.into_iter().find(|l| l.count > 0) {
                        if self.load_native_list(&non_empty.id, &store::shown_name(&non_empty.id, non_empty.name)).is_ok() {
                            return true;
                        }
                    }
                }
            }
        }
        self.show_local().is_ok() && !self.current_songs.is_empty()
    }

    fn load_native_list(&mut self, list_id: &str, title: &str) -> Result<(), String> {
        let Some(ref p) = self.store_path else {
            return Err("原生曲库不可用".into());
        };
        let lib = Library::Saved(p.clone(), list_id.into());
        self.playlist_filter.clear();
        let view = lib.search("").map_err(|e| e.to_string())?;
        let songs = view.all_songs().map_err(|e| e.to_string())?;
        self.leave();
        self.catalog_request.cancel();
        self.play_after = None;
        self.active_playlist_id = format!("native:{}", list_id);
        self.shown_at = self.visible_revision();
        self.active_playlist_title = title.into();
        self.active_source_plugin = "library.native-sqlite".into();
        lx_runtime::missing::look(&songs);
        *self.current_songs = songs;
        self.current_view = Some(view);
        self.status_message = Some(format!(
            "已打开歌单「{}」（{} 首）",
            title,
            self.current_songs.len()
        ));
        Ok(())
    }

    /// Puts the lists of the original player among the own ones, once and in the background.
    fn merge_original(&mut self, gate: &dyn PluginGate) -> Option<String> {
        match &self.merging {
            Merging::Asked => {
                if !gate.is_plugin_enabled(ORIGINAL) || !gate.is_plugin_enabled(lists::LIBRARY) {
                    return None;
                }
                let (Some(dir), Some(own)) = (self.original.clone(), self.store_path.clone()) else {
                    self.merging = Merging::Done;
                    return None;
                };
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let done = Store::open(&own).and_then(|db| original::lists_once(&dir, &db)).map_err(|e| e.to_string());
                    let _ = tx.send(done);
                    lx_runtime::pulse::wake();
                });
                self.merging = Merging::Running(rx);
                None
            }
            Merging::Running(rx) => {
                let done = match rx.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => return None,
                    done => done,
                };
                self.merging = Merging::Done;
                match done.ok()? {
                    Ok(n) => {
                        let n = n.filter(|n| n.songs > 0)?;
                        self.refresh_favorites_cache();
                        Some(format!("已把原版 LX Music 的 {} 个歌单、{} 首歌曲合并到这里的歌单", n.lists, n.songs))
                    }
                    Err(e) => Some(format!("原版 LX Music 的歌单未能合并：{e}")),
                }
            }
            Merging::Done => None,
        }
    }

    fn playlists(&self, gate: &dyn PluginGate) -> Shared<PlaylistSummary> {
        let key = (store::revision(), store::queue_revision() + store::history_revision(), self.updates.revision(), gate.is_plugin_enabled("library.native-sqlite"));
        self.shown_lists.get(key, || self.build_playlists(gate).into())
    }

    fn local_songs(&self, gate: &dyn PluginGate) -> usize {
        let on = gate.is_plugin_enabled("library.local-folder");
        self.shown_local.get((store::revision(), on), || self.store_path.as_ref().filter(|_| on).and_then(|p| Store::open(p).ok()).map_or(0, |db| db.local_count()))
    }
    /// The first page shows these.
    fn recent(&self, gate: &dyn PluginGate) -> Shared<Track> {
        const MOST: usize = 12;
        let on = gate.is_plugin_enabled(lists::LIBRARY);
        // Clearing the list counts as a change of what the interface shows of lists.
        self.shown_recent.get((self.updates.revision() + store::history_revision(), on, self.options.show_platform, self.active_lx_source.clone()), || {
            let songs = self.store_path.as_ref().filter(|_| on).and_then(|p| {
                let db = Store::open(p).ok()?;
                db.fetch(HISTORY, db.keys(HISTORY, "").ok()?.iter().take(MOST)).ok()
            });
            Arc::new(songs.unwrap_or_default().iter().map(|s| self.song_to_track(s)).collect())
        })
    }

    fn tracks_key(&self, gate: &dyn PluginGate) -> TracksKey {
        TracksKey {
            songs: self.current_songs.version(),
            liked: self.favorites_keys.version(),
            hidden: gate.is_plugin_enabled("library.dislike-list").then(|| (self.disliked.version(), self.rules.version())),
            filter: self.playlist_filter.trim().to_lowercase(),
            scripts: lx_runtime::lx_source::has_active_scripts(),
            missing: lx_runtime::missing::revision(),
            source: self.active_lx_source.clone(),
            quality: self.preferred_quality.clone(),
            plugin: self.active_source_plugin.clone(),
        }
    }
    /// The first songs of 试听列表, or of 我喜欢 while it is empty.
    fn home(&self, gate: &dyn PluginGate) -> lx_contract::HomeDto {
        const MOST: usize = 30;
        let list = self.playlists(gate);
        let find = |id: &str| list.iter().find(|l| l.id.strip_prefix("native:") == Some(id));
        let Some(list) = find(store::TRIAL).filter(|l| l.count > 0).or_else(|| find(LOVE).filter(|l| l.count > 0)).or_else(|| find(store::TRIAL)) else {
            return Default::default();
        };
        // Who has only files of this computer finds them here.
        let local = list.count == 0 && gate.is_plugin_enabled("library.local-folder");
        let lists = (store::revision(), store::queue_revision(), self.updates.revision(), self.options.show_platform);
        let key = TracksKey { songs: 0, filter: list.id.clone(), plugin: if local { LOCAL.into() } else { String::new() }, ..self.tracks_key(gate) };
        self.shown_home.get((lists, key), || {
            let files = || Store::open(self.store_path.as_ref()?).and_then(|db| db.of_this_computer()).ok().filter(|songs| !songs.is_empty());
            if let Some(songs) = local.then(files).flatten() {
                let tracks: Vec<Track> = songs.iter().filter(|s| !self.hides(s, gate)).take(MOST).map(|s| self.song_to_track(s)).collect();
                return lx_contract::HomeDto { list_id: LOCAL.into(), title: "本地音乐".into(), count: songs.len(), tracks: tracks.into() };
            }
            let id = list.id.trim_start_matches("native:");
            let read = || -> lx_runtime::Result<Vec<Track>> {
                let db = Store::open(self.store_path.as_ref().ok_or("")?)?;
                let mut tracks = Vec::new();
                // Hidden songs make room for the next ones.
                for part in db.keys(id, "")?.chunks(MOST) {
                    tracks.extend(db.fetch(id, part.iter())?.iter().filter(|s| !self.hides(s, gate)).map(|s| self.song_to_track(s)));
                    if tracks.len() >= MOST {
                        break;
                    }
                }
                tracks.truncate(MOST);
                Ok(tracks)
            };
            lx_contract::HomeDto { list_id: list.id.clone(), title: list.name.clone(), count: list.count, tracks: read().unwrap_or_default().into() }
        })
    }

    fn build_playlists(&self, gate: &dyn PluginGate) -> Vec<PlaylistSummary> {
        let mut out = Vec::new();
        if gate.is_plugin_enabled("library.native-sqlite") {
            if let Some(ref p) = self.store_path {
                if let Ok(db) = Store::open(p) {
                    let follows = db.follows();
                    for l in db.details().unwrap_or_default() {
                        let follow = follows.get(&l.id).cloned().unwrap_or_default();
                        out.push(PlaylistSummary {
                            removable: !store::is_system(&l.id),
                            updating: self.updates.busy(&l.id),
                            follow: follow.auto,
                            updated: follow.updated,
                            cover: l.first.as_ref().map(|s| self.song_to_track(s).cover).unwrap_or_default(),
                            page: l.origin.as_ref().and_then(|o| o.page()).unwrap_or_default(),
                            platform: l.origin.map(|o| o.source).unwrap_or_default(),
                            failed: self.updates.trouble(&l.id),
                            id: format!("native:{}", l.id),
                            name: store::shown_name(&l.id, l.name),
                            count: l.count,
                            provider_plugin: "library.native-sqlite".into(),
                        });
                    }
                }
            }
        }
        out
    }

    fn song_to_track(&self, song: &Song) -> Track {
        let key = song.key();
        let dur = parse_duration_sec(&song.length);
        let missing = matches!(&song.source, SongSource::File(p) if lx_runtime::missing::is(p));
        let (platform, badge, quality, hint) = match &song.source {
            SongSource::File(p) => {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_uppercase())
                    .unwrap_or_else(|| "LOCAL".into());
                ("local".into(), "本地".into(), ext, if missing { "找不到文件".into() } else { String::new() })
            }
            SongSource::Online(v) => {
                let src = v["source"].as_str().unwrap_or("wy");
                let b = match src {
                    "wy" => "网易",
                    "tx" => "QQ",
                    "kg" => "酷狗",
                    "kw" => "酷我",
                    "mg" => "咪咕",
                    "bili" => "B站",
                    "git" => "索引",
                    "qs" => "汽水",
                    "https" => "直链",
                    _ => lx_runtime::bus::platform(src).map_or("在线", |p| p.short),
                };
                // Pick highest advertised quality badge if present
                let q = if src == "qs" {
                    // Its best public file is AAC with 256 kbit/s.
                    String::new()
                } else if v["meta"]["_qualitys"]["hires"].is_object() {
                    "Hi-Res".into()
                } else if v["meta"]["_qualitys"]["flac"].is_object() {
                    "FLAC".into()
                } else if v["meta"]["_qualitys"]["320k"].is_object() {
                    "320K".into()
                } else {
                    String::new()
                };
                let has_lx = lx_runtime::lx_source::has_active_scripts();
                let h = if src == "bili" {
                    "视频".into()
                } else if src == "qs" && v["meta"]["vip"] == true {
                    "会员歌曲".into()
                } else if src == "git" || src == "qs" || lx_runtime::bus::does("url", src) {
                    String::new()
                } else if self.active_lx_source == "public" && src != "wy" && src != "https" {
                    "需要在设置中切换音源".into()
                } else if has_lx {
                    String::new()
                } else if src == "wy" {
                    String::new()
                } else {
                    "需要导入音源".into()
                };
                (src.into(), b.into(), q, h)
            }
            SongSource::List { local: true, .. } => {
                ("local".into(), "本地".into(), String::new(), String::new())
            }
            SongSource::List { local: false, .. } => {
                ("wy".into(), "在线".into(), String::new(), String::new())
            }
        };
        Track {
            id: key.clone(),
            title: song.name.clone(),
            artist: if song.artist.is_empty() {
                "未知歌手".into()
            } else {
                song.artist.clone()
            },
            album: song.album.clone(),
            duration_sec: dur,
            source_plugin: self.active_source_plugin.clone(),
            platform,
            platform_badge: if self.options.show_platform { badge } else { String::new() },
            quality,
            liked: self.favorites_keys.contains(&key),
            playable_hint: hint,
            missing,
            cover: match &song.source {
                SongSource::File(p) => format!("file:{}", p.display()),
                SongSource::Online(v) => lx_runtime::covers::of(v),
                SongSource::List { .. } => String::new(),
            },
            page: match &song.source {
                SongSource::Online(v) => lx_runtime::lists::song_page(v).unwrap_or_default(),
                _ => String::new(),
            },
        }
    }

    /// Loads the lyrics of the playing song again, the cover stays.
    fn request_lyrics(&mut self, song: Song, gate: &dyn PluginGate) {
        if !gate.is_plugin_enabled("lyrics.karaoke-engine") {
            return;
        }
        self.lyrics_turn += 1;
        let (tx, key, folia, turn) = (self.bg_tx.clone(), song.key(), gate.is_plugin_enabled(RELAY), self.lyrics_turn);
        std::thread::spawn(move || {
            let m = media::load_selected(&song, true, false, folia).unwrap_or_default();
            let _ = tx.send(BgResult::LyricsLoaded { art: None, track_key: key, turn, lines: Some(lyric_lines(m)) });
            lx_runtime::pulse::wake();
        });
    }
    fn request_media(&mut self, song: Song,gate:&dyn PluginGate) {
        self.lyric_offset_ms = self.finder.playing(&song, gate);
        self.lyrics_lines = Default::default();
        self.lyrics_plain = Default::default();
        self.lyrics_turn += 1;
        let turn = self.lyrics_turn;
        self.artwork=None;
        let lyrics=gate.is_plugin_enabled("lyrics.karaoke-engine");
        let art=gate.is_plugin_enabled("library.artwork");
        let folia=gate.is_plugin_enabled(RELAY);
        self.lyric_text = (!lyrics).then(|| "".into());
        if !lyrics && !art {return;}
        let tx = self.bg_tx.clone();
        let key = song.key();
        std::thread::spawn(move || {
            let mut shown = false;
            let mut first = |m: media::Media| {
                shown = true;
                let _ = tx.send(BgResult::LyricsLoaded { art: None, track_key: key.clone(), turn, lines: Some(lyric_lines(m)) });
                lx_runtime::pulse::wake();
            };
            let mut m = media::load_in_steps(&song, lyrics, art, folia, &mut first).unwrap_or_default();
            let art = m.cover.take().map(|image| {
                let mut bgra = image.as_raw().clone();
                bgra.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
                Arc::new(lx_contract::Artwork { width: image.width(), height: image.height(), bgra })
            });
            let _ = tx.send(BgResult::LyricsLoaded { art, track_key: key, turn, lines: (!shown).then(|| lyric_lines(m)) });
            lx_runtime::pulse::wake();
        });
    }

    /// The player reports a few times a second. In between the song goes on.
    fn position_now(&self) -> u64 {
        if !self.playing || self.loading || !self.player_active {
            return self.position_ms;
        }
        let since = self.position_at.elapsed().as_millis().min(1500) as u64;
        let now = self.position_ms + since * u64::from(self.speed_percent) / 100;
        match u64::from(self.duration_sec) * 1000 {
            0 => now,
            end => now.min(end.max(self.position_ms)),
        }
    }

    /// Puts a song the user tried into 试听列表, if that is wanted. Songs of the own lists are in the library already.
    fn keep_tried(&self, song: &Song, gate: &dyn PluginGate) {
        if !self.options.keep_tried || self.own_list().is_some() || song.info().is_err() || !gate.is_plugin_enabled(lists::LIBRARY) {
            return;
        }
        if let Some(db) = self.store_path.as_ref().and_then(|p| Store::open(p).ok()) {
            let _ = db.add(store::TRIAL, std::slice::from_ref(song));
        }
    }

    fn record_history(&self, song: &Song) {
        if let Some(ref p) = self.store_path {
            if let Ok(db) = Store::open(p) {
                let _ = db.add(HISTORY, std::slice::from_ref(song));
                self.shown_lists.clear();
                self.shown_local.clear();
                self.shown_recent.clear();
            }
        }
    }

    /// Songs of the list on screen by id, or the playing one.
    /// The sound went to another device by itself.
    fn device_moved(&mut self, moved: &player::Moved) {
        let mut devices = player::devices().unwrap_or_default();
        devices.insert(0, DEFAULT_OUTPUT.into());
        self.audio_devices = devices.into();
        if !lx_runtime::recognize::microphones().all.is_empty() {
            lx_runtime::recognize::find_microphones();
        }
        if moved.fell_back {
            self.active_device = DEFAULT_OUTPUT.into();
        }
        if moved.gone && self.options.stop_on_unplug {
            let _ = self.player_tx.send(PlayerCmd::Pause(true));
            self.playing = false;
            self.status_message = Some("输出设备已断开，播放已暂停".into());
        } else if moved.fell_back {
            self.status_message = Some("所选输出设备已断开，已改用系统默认设备".into());
        }
    }
    /// What a shortcut does, apart from those for the window.
    fn press(&mut self, action: &str, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        use lx_contract::{DesktopLyricAction::Set, ListsAction};
        let playing = self.current_song.clone().ok_or_else(|| "还没有播放歌曲".to_owned());
        let lyric = |settings| KernelCommand::DesktopLyric { action: Set { settings } };
        let cmd = match action {
            "toggle-play" => KernelCommand::TogglePlay,
            "prev" => KernelCommand::PrevTrack,
            "next" => KernelCommand::NextTrack,
            "seek-back" => KernelCommand::SeekMs { position_ms: self.position_now().saturating_sub(5000) },
            "seek-forward" => {
                let end = match u64::from(self.duration_sec) * 1000 {
                    0 => u64::MAX,
                    end => end.saturating_sub(500),
                };
                KernelCommand::SeekMs { position_ms: (self.position_now() + 5000).min(end) }
            }
            "volume-up" => KernelCommand::SetVolume { volume: (self.volume + 4).min(100) },
            "volume-down" => KernelCommand::SetVolume { volume: self.volume.saturating_sub(4) },
            "mute" => KernelCommand::SetMuted { muted: !self.muted },
            "love" | "unlove" => {
                let song = playing?;
                let (id, on) = (song.key(), action == "love");
                if self.favorites_keys.contains(&id) != on {
                    self.handle(&KernelCommand::ToggleLike { track_id: id }, gate)?;
                }
                let news = format!("{}「{}」", if on { "已收藏" } else { "已取消收藏" }, song.name);
                self.status_message = Some(news.clone());
                return Ok(Some(news));
            }
            "dislike" => {
                let id = playing?.key();
                let news = self.handle(&KernelCommand::Lists { action: ListsAction::Dislike { track_ids: vec![id] } }, gate)?;
                self.handle(&KernelCommand::NextTrack, gate)?;
                self.status_message = news.clone();
                return Ok(news);
            }
            "lyric-visible" => KernelCommand::ToggleDesktopLyrics,
            "lyric-lock" => lyric(serde_json::json!({ "locked": !self.desktop.settings.locked })),
            "lyric-top" => lyric(serde_json::json!({ "on_top": !self.desktop.settings.on_top })),
            _ => return Err("这个操作只能在 LX Music 的窗口里使用".into()),
        };
        self.handle(&cmd, gate)
    }
    fn shown_songs(&self, ids: &[String]) -> Result<Vec<Song>, String> {
        self.known_songs(ids, &Default::default())
    }
    /// Those on screen, and `more` of them.
    fn known_songs(&self, ids: &[String], more: &std::collections::HashMap<String, Song>) -> Result<Vec<Song>, String> {
        if ids.is_empty() {
            return match &self.current_view {
                Some(view) => view.all_songs().map_err(|e| e.to_string()),
                None => Ok(self.current_songs.to_vec()),
            };
        }
        let known: std::collections::HashMap<String, &Song> = self.current_songs.iter().chain(&self.current_song).map(|s| (s.key(), s)).collect();
        ids.iter().map(|id| known.get(id).map(|s| (*s).clone()).or_else(|| more.get(id).cloned()).or_else(|| self.song_at_home(id)).ok_or_else(|| "未找到目标歌曲".to_owned())).collect()
    }
    /// A song on screen, or the playing one.
    fn shown_song(&self, id: &str) -> Option<Song> {
        self.current_songs.iter().chain(&self.current_song).find(|s| s.key() == id).cloned().or_else(|| self.song_at_home(id))
    }
    /// Those of the playlist and of the songs that wait which are not on screen. Only for what adds songs elsewhere: whatever
    /// takes songs away or changes them asks for songs the user sees.
    fn queued_songs(&self, ids: &[String]) -> std::collections::HashMap<String, Song> {
        let mut found = std::collections::HashMap::new();
        let mut wanted: std::collections::HashSet<String> = ids.iter().cloned().collect();
        for song in self.current_songs.iter().chain(&self.current_song) {
            if wanted.is_empty() {
                return found;
            }
            wanted.remove(&song.key());
        }
        if let Some(view) = &self.playback_view {
            for at in 0..view.len() {
                if wanted.is_empty() {
                    return found;
                }
                let Some(key) = view.key(at).filter(|k| wanted.contains(k)) else { continue };
                if let Ok(song) = view.song(at) {
                    wanted.remove(&key);
                    found.insert(key, song);
                }
            }
        }
        if wanted.is_empty() {
            return found;
        }
        // Some may be at home only, and one that is not there spoils the whole question.
        let waiting = || {
            let db = Store::open(self.store_path.as_ref()?).ok()?;
            let keys = db.keys(QUEUE, "").ok()?;
            db.fetch(QUEUE, keys.iter().filter(|k| wanted.contains(*k))).ok()
        };
        found.extend(waiting().unwrap_or_default().into_iter().map(|s| (s.key(), s)));
        found
    }
    /// The first page has songs of its own, beside the list that is open.
    fn song_at_home(&self, id: &str) -> Option<Song> {
        let db = Store::open(self.store_path.as_ref()?).ok()?;
        [store::TRIAL, LOVE].iter().find_map(|list| db.fetch(list, std::iter::once(&id.to_owned())).ok()?.pop())
            .or_else(|| db.of_this_computer().ok()?.into_iter().find(|s| s.key() == id))
    }
    fn download(&mut self, action: &lx_contract::DownloadAction, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        use lx_contract::DownloadAction::*;
        use lx_runtime::convert;
        let error = |e: Box<dyn std::error::Error>| e.to_string();
        match action {
            Convert { .. } | StopConversion { .. } | RetryConversion { .. } | RemoveConversions { .. } if !gate.is_plugin_enabled(download::CONVERTER) => {
                return Err("音频格式转换插件已停用，请在插件中心启用".into());
            }
            Set { .. } | Convert { .. } | StopConversion { .. } | RetryConversion { .. } | RemoveConversions { .. } => {}
            _ if !gate.is_plugin_enabled(download::ID) => return Err("下载中心插件已停用，请在插件中心启用".into()),
            _ => {}
        }
        match action {
            Set { settings } => {
                let all = self.downloads.set(settings)?;
                self.save_pref(download::PREF, &all);
                self.downloads.poll(gate);
                Ok(None)
            }
            Convert { track_ids, files, folder, format, delete_source } => {
                let format = if format.is_empty() { &self.downloads.settings.format } else { format };
                let format = convert::Format::named(format).ok_or("不认识这种格式")?;
                let mut paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
                if files.is_empty() {
                    let songs = self.shown_songs(track_ids)?;
                    paths = songs.iter().filter(|s| s.is_local()).map(|s| s.local_path().map_err(error)).collect::<Result<_, _>>()?;
                    if paths.is_empty() {
                        return Err("只能转换本地或已下载的歌曲，请先下载".into());
                    }
                }
                let n = convert::add(&paths, (!folder.is_empty()).then_some(Path::new(folder)), format, *delete_source).map_err(error)?;
                Ok(Some(format!("正在转换 {n} 个文件为 {}", format.label())))
            }
            StopConversion { id } => convert::stop(*id).map(|()| None).map_err(error),
            RetryConversion { id } => convert::retry(*id).map(|()| None).map_err(error),
            RemoveConversions { ids } => {
                let mut ids = ids.clone();
                if ids.is_empty() {
                    ids = convert::list().map_err(error)?.iter().filter(|t| t.state == "done").map(|t| t.id).collect();
                }
                convert::remove(&ids).map(|()| None).map_err(error)
            }
            Add { track_ids, quality } => {
                let known = quality.is_empty() || !lx_runtime::quality::short(quality).is_empty();
                if !known {
                    return Err("不认识这种音质".into());
                }
                let songs = self.shown_songs(track_ids)?;
                let list = match self.active_playlist_id.starts_with("native:") {
                    true => self.active_playlist_title.clone(),
                    false => String::new(),
                };
                let sum = lx_runtime::download::add(&songs, quality, &list).map_err(error)?;
                if sum.new == 0 {
                    return Err(match (sum.waiting, sum.have) {
                        (0, 0) => "这里没有可以下载的在线歌曲",
                        (0, _) => "已经下载过了",
                        _ => "已在下载列表中",
                    }
                    .into());
                }
                let rest = sum.waiting + sum.have;
                let name = if songs.len() == 1 { songs[0].name.clone() } else { format!("{} 首歌曲", sum.new) };
                Ok(Some(format!("已加入下载: {name}{}", if rest > 0 { format!("，{rest} 首已经有了") } else { String::new() })))
            }
            Play { id } => {
                let done: Vec<_> = lx_runtime::download::list().map_err(error)?.into_iter().filter(|t| t.state == "done").collect();
                let at = done.iter().position(|t| t.id == *id).ok_or("这首歌还没有下载完")?;
                let view = Library::Songs(Arc::new(done.into_iter().map(|t| t.song).collect())).search("").map_err(error)?;
                self.play_index(view, at, "downloads:done".into(), gate)
            }
            Start { ids } => lx_runtime::download::resume(ids).map(|()| None).map_err(error),
            Pause { ids } => lx_runtime::download::pause(ids).map(|()| None).map_err(error),
            Remove { ids } => lx_runtime::download::remove(ids).map(|()| None).map_err(error),
            Clear => lx_runtime::download::clear().map(|()| None).map_err(error),
        }
    }

    fn downloads_snapshot(&self, gate: &dyn PluginGate) -> (Shared<DownloadTaskDto>, String) {
        if !gate.is_plugin_enabled("integration.downloader") {
            return Default::default();
        }
        let revision = lx_runtime::download::revision();
        self.shown_downloads.get(revision, || {
            let seen = (download::tasks().into(), lx_runtime::download::folder().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
            seen
        })
    }
    fn enabled_platform_sources(gate: &dyn PluginGate) -> Vec<String> {
        ["wy", "tx", "kg", "kw", "mg", "qs", "bili", "git"].into_iter()
            .filter(|src| platform_plugin(src).is_ok_and(|pid| gate.is_plugin_enabled(pid)))
            .filter(|src| *src != "git" || lx_runtime::song_index::ready())
            .map(str::to_owned)
            .chain(lx_runtime::bus::platforms().iter().filter(|p| gate.is_plugin_enabled(&p.plugin)).map(|p| p.id.to_owned()))
            .collect()
    }
    fn added_platforms() -> Vec<lx_contract::SourcePlatformDto> {
        let of = |p: lx_runtime::bus::Platform| lx_contract::SourcePlatformDto { id: p.id.into(), label: p.name.into(), short: p.short.into(), enabled: lx_runtime::bus::does("search", p.id) || lx_runtime::bus::does("songlists", p.id), plugin_id: p.plugin };
        lx_runtime::bus::platforms().into_iter().map(of).collect()
    }

    fn leave_catalog(&mut self) {
        self.search.leave();
        self.plaza.leave();
        self.catalog_request.cancel();
        self.play_after = None;
    }

    fn begin_track_request(&mut self, title: String) -> screens::Answer {
        self.leave();
        self.search.leave();
        self.plaza.leave();
        self.active_playlist_id.clear();
        self.active_playlist_title = title.clone();
        self.current_view = None;
        self.current_songs.clear();
        self.playlist_filter.clear();
        self.status_message = Some(title);
        self.play_after = None;
        self.catalog_request.begin()
    }

    /// What was asked for in the background has come.
    fn take_answer(&mut self, bg: BgResult, gate: &dyn PluginGate) {
        match bg {
            BgResult::SongsLoaded {
                id,
                title,
                songs,
                source_plugin,
            } => {
                let count = songs.len();
                self.leave();
                self.playlist_filter.clear();
                self.active_playlist_id = id;
                self.active_playlist_title = title.clone();
                self.active_source_plugin = source_plugin;
                self.current_view = Library::Songs(Arc::new(songs.clone())).search("").ok();
                *self.current_songs = songs;
                self.status_message = Some(format!("已加载「{}」（{} 首）", title, count));
                if let Some(start) = self.play_after.take() {
                    let done = match start {
                        Start::At(place) => self.play_shown(place, gate),
                        Start::All => self.play_all(false, "", gate),
                    };
                    if let Err(e) = done {
                        self.status_message = Some(e);
                    }
                }
            }
            BgResult::Linked { name, song, later } => self.linked(name, song.map(|s| *s), later, gate),
            BgResult::Found(found) => self.show_found(found),
            BgResult::LyricsLoaded { track_key, turn, lines, art } => {
                if self
                    .current_song
                    .as_ref()
                    .is_some_and(|s| s.key() == track_key)
                {
                    if gate.is_plugin_enabled("lyrics.karaoke-engine"){
                        if let Some(lines) = lines.filter(|_| turn == self.lyrics_turn) {self.set_lyrics(lines.into());}
                    }
                    if gate.is_plugin_enabled("library.artwork") && art.is_some() {self.artwork=art;}
                }
            }
            BgResult::DavFolder(access,songs)=>{
                if !gate.is_plugin_enabled("library.webdav-remote"){self.status_message=Some("WebDAV 曲库插件已关闭".into());return;}
                self.dav_open=true;
                let access=Arc::new(access);
                self.downloads.set_dav(Some(access.clone()));
                let _=self.player_tx.send(PlayerCmd::Dav(Some(access)));
                self.leave();
                self.active_playlist_id="webdav:folder".into();
                self.active_playlist_title="WebDAV 曲库".into();
                self.active_source_plugin="library.webdav-remote".into();
                self.current_view=Library::Songs(Arc::new(songs.clone())).search("").ok();
                self.status_message=Some(format!("已加载 {} 首远程歌曲",songs.len()));
                *self.current_songs = songs;
            }
            BgResult::Relocated(found) => self.relocated(found),
            BgResult::BackupDone(result)=>{
                self.backup_pending=false;
                if result.is_ok(){self.refresh_favorites_cache();}
                self.status_message=Some(result.unwrap_or_else(|e|format!("WebDAV 请求失败，{e}")));
            }
            BgResult::PlatformChanged { list, removed, result } => {
                if result.is_ok() {
                    self.been.retain(|b| b.id != list);
                }
                if result.is_ok() && !removed.is_empty() {
                    self.on_each(|rt| if rt.active_playlist_id == list {
                        rt.current_songs.retain(|s| !removed.contains(&s.key()));
                        rt.current_view = Library::Songs(Arc::new(rt.current_songs.clone())).search("").ok();
                    });
                }
                self.status_message = Some(result.unwrap_or_else(|e| e));
            }
            BgResult::Error(msg) => {
                if self.active_playlist_id.is_empty() && !self.catalog_request.waiting() {
                    self.active_playlist_title = "没有加载成功".into();
                }
                self.status_message = Some(msg);
            }
        }
    }

    fn show_found(&mut self, found: search::Found) {
        let search::Found { quest, songs, cards, more, note, error } = found;
        let first = quest.page == 1;
        let kind = if quest.lists { "歌单" } else { "歌曲" };
        if !error.is_empty() || (first && songs.is_empty() && cards.is_empty()) {
            // A page that failed is asked for again by `More`.
            self.search.error = if error.is_empty() { format!("没有找到相关{kind}，换个关键词试试") } else { error.clone() };
            let message = if error.is_empty() { self.search.error.clone() } else { format!("{kind}搜索失败: {error}") };
            if first && !quest.lists {
                self.active_playlist_title = message.clone();
            }
            self.status_message = Some(message);
            if quest.lists {
                self.search.go_on();
            }
            return;
        }
        self.search.more = more;
        self.search.quest.page = quest.page;
        if quest.lists {
            if first {
                self.search.shelf.clear();
            }
            self.search.shelf.add(cards);
            if first {
                self.status_message = Some(format!("找到「{}」相关歌单 {} 个", quest.text, self.search.shelf.len()));
            }
            self.search.go_on();
            return;
        }
        let id = quest.list_id();
        if first {
            self.leave();
            self.active_playlist_title = format!("{}  ·  {}", catalog::platform_label(&quest.source), quest.text);
            self.active_source_plugin = platform_plugin(&quest.source).unwrap_or("source.lx-sandbox").into();
            self.status_message = Some(if note.is_empty() { format!("找到「{}」相关歌曲 {} 首", quest.text, songs.len()) } else { note.into() });
            self.active_playlist_id = id;
            self.playlist_filter.clear();
            *self.current_songs = songs;
            self.current_view = Library::Songs(Arc::new(self.current_songs.clone())).search("").ok();
            return;
        }
        // Another list may have been opened in the meantime.
        if self.active_playlist_id != id {
            return;
        }
        let known: std::collections::HashSet<String> = self.current_songs.iter().map(Song::key).collect();
        let new: Vec<Song> = songs.into_iter().filter(|s| !known.contains(&s.key())).collect();
        if new.is_empty() {
            return;
        }
        self.current_songs.extend(new);
        self.current_view = Library::Songs(Arc::new(self.current_songs.clone())).search("").ok();
        // The songs only follow, so the one that plays keeps its place.
        if self.playback_list == id && self.playback_view.is_some() {
            self.playback_view = self.current_view.clone();
        }
    }

    /// Add to or remove from a playlist on a platform. The answer arrives as a status message.
    fn change_platform(&mut self, place: accounts::Place, songs: Vec<Song>, add: bool) -> String {
        let message = format!("正在{}平台歌单「{}」…", if add { "添加到" } else { "更新" }, place.name);
        self.status_message = Some(message.clone());
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let mut songs = songs;
            let found = if add { place.own_songs(&mut songs) } else { Ok(()) };
            let result = found.and_then(|()| place.change(&songs, add)).map(|()| {
                let what = if songs.len() == 1 { format!("「{}」", songs[0].name) } else { format!("{} 首歌", songs.len()) };
                if add { format!("已将{what}添加到「{}」", place.name) } else { format!("已从「{}」移除{what}", place.name) }
            });
            let removed = if add { Vec::new() } else { songs.iter().map(Song::key).collect() };
            let _ = tx.send(BgResult::PlatformChanged { list: place.key(), removed, result });
        });
        message
    }

    /// Play a song of a list. `list` is the id the list has in the interface.
    fn play_index(&mut self, view: View, index: usize, list: String, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        self.play_index_at(view, index, list, 0, gate)
    }
    fn play_index_at(&mut self, view: View, index: usize, list: String, start_ms: u64, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let message = self.start_song(&view, index, start_ms, gate)?;
        self.shuffle.played(&list, view.len(), index);
        if list == self.active_playlist_id {
            self.playback_title = self.active_playlist_title.clone();
        } else if list != self.playback_list {
            self.playback_title.clear();
        }
        self.playback_view = Some(view);
        self.current_idx = Some(index);
        self.playback_list = list;
        self.interlude = false;
        self.plan_next();
        Ok(message)
    }
    fn start_song(&mut self, view: &View, index: usize, start_ms: u64, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let song = view.song(index).map_err(|err| err.to_string())?;
        if self.hides(&song, gate) {return Err("该歌曲已被屏蔽".into());}
        let engine = gate.active_in_group("audio-engine");
        let native = engine.is_some();
        let start_ms = start_ms.min(u32::MAX as u64 * 1000);
        if native {
            let play = if start_ms == 0 {
                PlayerCmd::Play(view.clone(), index, false)
            } else {
                PlayerCmd::PlayAt { view: view.clone(), index, start_ms }
            };
            self.player_tx.send(play).map_err(|_| "播放器已退出，请重新启动")?;
        } else {
            let message = "当前引擎无法播放此曲目，请在设置中选择 Rust 原生解码引擎".to_string();
            self.status_message = Some(message.clone());
            return Err(message);
        }
        self.current_song = Some(song.clone());
        self.duration_sec = parse_duration_sec(&song.length);
        self.position_ms = start_ms;
        self.position_at = Instant::now();
        self.loading = true;
        self.playing = false;
        self.stuck = false;
        self.cards.plays();
        // The bar of the player shows the song and that it loads. Nothing has to lie over the page for that.
        self.status_message = None;
        self.request_media(song,gate);
        Ok(None)
    }

    fn play_direct_song(&mut self, song: Song, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        self.play_direct_at(song, 0, gate)
    }
    fn play_direct_at(&mut self, song: Song, start_ms: u64, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let view = Library::Songs(Arc::new(vec![song])).search("").map_err(|e| e.to_string())?;
        let message = self.start_song(&view, 0, start_ms, gate)?;
        self.interlude = true;
        Ok(message)
    }
    fn seek_to(&mut self, ms: u64) -> Result<(), String> {
        let ms = ms.min(u32::MAX as u64 * 1000);
        self.player_tx.send(PlayerCmd::Seek(ms as f64 / 1000.))
            .map_err(|_| "播放器已退出，请重新启动")?;
        self.position_ms = ms;
        self.position_at = Instant::now();
        Ok(())
    }
    /// Start again from what played last.
    fn resume(&mut self, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let at = self.position_ms;
        if let Some(song) = self.current_song.clone().filter(|_| self.interlude) {
            return self.play_direct_at(song, at, gate);
        }
        if let Some(view) = self.playback_view.clone() {
            return self.play_index_at(view, self.current_idx.unwrap_or(0), self.playback_list.clone(), at, gate);
        }
        match self.current_view.clone() {
            Some(view) => self.play_index_at(view, 0, self.active_playlist_id.clone(), at, gate),
            None => Err("请先选择一首歌曲".into()),
        }
    }

}

impl Default for OfficialRuntime {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether the words, in small letters, are in the name, the artist or the album.
fn has(song: &Song, words: &str) -> bool {
    words.is_empty() || [&song.name, &song.artist, &song.album].iter().any(|s| s.to_lowercase().contains(words))
}
/// The colours of a cover, see `lx_contract::tones`. The latest are remembered. Blocks.
fn tones(source: &str) -> Option<[String; 2]> {
    static KNOWN: std::sync::Mutex<Vec<(String, [String; 2])>> = std::sync::Mutex::new(Vec::new());
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if source.is_empty() {
        return None;
    }
    if let Some(found) = known().iter().find(|k| k.0 == source) {
        return Some(found.1.clone());
    }
    let image = if source.starts_with("file:") { lx_runtime::media::small_picture(source, 48) } else { lx_runtime::media::outside_picture(source, 48) }?;
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    bgra.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    let colors = lx_contract::tones(&lx_contract::Artwork { width, height, bgra });
    let mut known = known();
    if known.len() >= 64 {
        known.remove(0);
    }
    known.push((source.into(), colors.clone()));
    Some(colors)
}
impl CapabilityRuntime for OfficialRuntime {
    fn pause_local(&self, browser: bool, current: Box<dyn Fn() -> bool + Send>) -> Option<Receiver<()>> {
        let (done, confirmation) = mpsc::channel();
        self.player_tx.send(PlayerCmd::PauseLocal { browser, current, done }).ok()?;
        Some(confirmation)
    }
    fn caller(&self) -> Option<lx_contract::Caller> {
        Some(std::sync::Arc::new(scripts::ask))
    }
    fn interfaces(&self) -> Vec<lx_contract::InterfaceDto> {
        scripts::interfaces()
    }
    fn look_as(&mut self, screen: Option<&str>) {
        match screen {
            Some(who) => self.look_from(who),
            None => self.look_from_last(),
        }
    }
    fn catalog_view(&mut self, view: lx_contract::CatalogView) {
        // Never cancel the foreground selection here. The new page may be
        // showing a playlist whose open command has already been sent.
        self.search.shelf.set_visible(view == lx_contract::CatalogView::Search);
        self.plaza.set_visible(view == lx_contract::CatalogView::Plaza);
    }
    fn screen(&self) -> String {
        self.screens.now.clone()
    }
    fn screen_ids(&self) -> Vec<String> {
        self.known_screens()
    }
    fn removal_confirmation(&self) -> Option<String> {
        self.cards.confirmation(&self.screens.now)
    }
    fn pending_relocation(&mut self) -> Option<Receiver<Result<String, String>>> {
        self.relocation.take()
    }
    fn screen_used(&mut self) {
        self.screens.used.clone_from(&self.screens.now);
    }
    fn take_over(&mut self, cmd: &KernelCommand, turn: u64) -> bool {
        // Invalidate even if a plugin takes over, or the new question fails.
        if matches!(cmd, KernelCommand::Lists { action: lx_contract::ListsAction::AskRemove { .. } }) {
            self.cards.dismiss_preview(&self.screens.now);
        }
        self.orders.take_over(cmd, turn)
    }
    fn take_orders(&mut self) -> Vec<(u64, KernelCommand)> {
        self.orders.take()
    }
    fn finish_order(&mut self, turn: u64, result: Result<Option<String>, String>) {
        self.orders.finish(turn, result);
    }
    fn poll(&mut self, gate: &dyn PluginGate) {
        if self.dav_open && !gate.is_plugin_enabled("library.webdav-remote"){
            self.dav_open=false;
            self.been.retain(|b| b.plugin != "library.webdav-remote");
            self.downloads.set_dav(None);
            let _=self.player_tx.send(PlayerCmd::Dav(None));
            self.on_each(|rt| if rt.active_source_plugin=="library.webdav-remote"{
                rt.current_view=None;
                rt.current_songs.clear();
                rt.active_playlist_id.clear();
                rt.active_playlist_title="WebDAV 曲库插件已关闭".into();
            });
        }
        if let Some(dir) = self.store_path.as_deref().and_then(Path::parent) {
            let most = if gate.is_plugin_enabled(lx_contract::SONG_CACHE) { self.options.song_cache } else { 0 };
            lx_runtime::kept::set(&dir.join("song-cache"), u64::from(most) * 1_000_000);
        }
        let scripts = self.sources.paths(gate);
        let platforms = Self::enabled_platform_sources(gate);
        if platforms != self.platforms {
            lx_runtime::transfer::set_platforms(platforms.clone());
            lx_contract::name_platforms(lx_runtime::bus::platforms().iter().map(|p| (p.id, p.name)).collect());
            self.platforms = platforms;
        }
        if scripts != self.last_synced_scripts {
            let more = scripts.iter().any(|s| !self.last_synced_scripts.contains(s));
            lx_runtime::lx_source::set_active_scripts(scripts.clone());
            self.last_synced_scripts = scripts;
            if more {
                self.ask_sources();
            }
        }
        if let Some(news) = self.updates.poll(gate, self.store_path.as_ref()) {
            self.status_message = Some(news);
        }
        if let Some(news) = self.sources.news(gate, &self.options.source_update) {
            self.status_message = Some(news);
        }
        // A song stopped because its source was too old, and now there is a new one.
        if !self.playing && !self.loading && self.stuck && self.current_song.is_some() && self.sources.again() {
            self.stuck = false;
            let _ = self.resume(gate);
        }
        if let Some(news) = self.merge_original(gate) {
            self.status_message = Some(news);
        }

        let rack = self.store_path.as_deref().and_then(Path::parent).map(|d| d.join("vst3"));
        self.effects.poll(gate, rack, &self.player_tx);
        let folder = self.store_path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        self.recognition.poll(gate, folder.clone());
        self.comments.poll(gate, self.current_song.as_ref());
        if let Some(action) = self.finder.poll(gate) {
            if let Err(e) = self.handle(&KernelCommand::LyricFinder { action }, gate) {
                self.status_message = Some(e);
            }
        }
        let position_ms = self.position_now();
        self.update.poll(gate, &self.options);
        self.song_key.poll(gate, song_key::Now {
            song: self.current_song.as_ref(),
            // Between two songs the player still reports the last one.
            file: self.playing_file.as_deref().filter(|_| !self.loading),
            playing: self.playing && !self.loading,
            position_ms,
            pitch: self.sound.heard(gate, self.speed_percent),
        });
        let news = self.sing.poll(gate, sing::Now {
            position_ms,
            folder: self.store_path.as_deref().and_then(Path::parent),
            effects: &self.effects,
            player: &self.player_tx,
            song: self.current_song.as_ref(),
            file: self.playing_file.as_deref().filter(|_| !self.loading),
            lyrics: &self.lyrics_lines,
            offset_ms: self.lyric_offset_ms,
            wanted: self.options.lyric_view == "sing" || self.desktop.open && self.desktop.settings.mode == "live" || lx_contract::sing_is_watched(),
        });
        if let Some(news) = news {
            self.status_message = Some(news);
        }
        lx_runtime::film::output(if self.active_device == DEFAULT_OUTPUT { "" } else { &self.active_device });
        if let Some(wanted) = self.video.poll(gate, self.current_song.as_ref()) {
            let _ = self.player_tx.send(PlayerCmd::Video(wanted));
        }
        let wishes = self.scripts.poll(gate, folder.as_deref(), scripts::Now {
            song: self.current_song.as_ref(),
            playing: self.playing && !self.loading,
            volume: if self.muted { 0 } else { self.volume },
            position_ms,
            lines: &self.lyrics_plain,
            offset_ms: self.lyric_offset_ms,
        });
        for wish in wishes {
            match wish {
                lx_runtime::scripts::Wish::Notice { name, text } => self.status_message = Some(format!("{name}：{text}")),
                lx_runtime::scripts::Wish::Say { name, data } => self.scripts.pass_on(&name, &data),
            }
        }
        if let Some(text) = lx_runtime::scripts::said().pop() {
            self.status_message = Some(text);
        }
        self.accounts.poll(gate, folder);
        let kind = match self.options.car.as_str() {
            _ if !cfg!(any(target_os = "android", target_os = "ios")) => "computer",
            "on" => "car",
            "auto" if cfg!(target_os = "android") => "mobile",
            _ => "phone",
        };
        if self.devices.poll(gate, self.store_path.clone(), kind) {
            self.reload_shared();
        }
        let engine=gate.active_in_group("audio-engine").unwrap_or_default();
        self.sound.poll(gate, self.speed_percent, &self.player_tx);
        if let Some(settings) = self.sound.due() {
            self.save_pref(sound::PREF, &settings);
        }
        let folia=gate.is_plugin_enabled(RELAY);
        let media_flags=(gate.is_plugin_enabled("lyrics.karaoke-engine"),gate.is_plugin_enabled("library.artwork"),folia);
        if self.media_flags.replace(media_flags)!=Some(media_flags){
            if let Some(song)=self.current_song.clone(){self.request_media(song,gate);}
        }
        lx_runtime::film::choose(match gate.active_in_group("video-engine").as_deref() {
            Some(lx_contract::MPV_VIDEO) => "mpv",
            None | Some(lx_contract::SYSTEM_VIDEO) => "",
            Some(own) => own,
        });
        if let Some(news)=self.mpv.poll(gate){self.status_message=Some(news);}
        // It is told only once: after the notices above, or one of them hides it for good.
        if let Some(news) = lx_runtime::film::trouble() {
            self.status_message = Some(news);
        }
        let missing=engine=="audio.mpv-adapter" && !lx_runtime::mpv::installed();
        let config=(engine,folia,missing);
        if self.engine_config.as_ref()!=Some(&config) {
            let startup=self.engine_config.is_none();
            let switched=self.engine_config.as_ref().is_some_and(|old|old.0!=config.0 || old.2!=config.2);
            let resume=switched && (self.playing || self.loading);
            if switched {
                let _=self.player_tx.send(PlayerCmd::Stop);
                self.player_active=false;
                self.playing=false;
                self.loading=false;
            }
            let _=self.player_tx.send(PlayerCmd::Engine{mpv:config.0=="audio.mpv-adapter" && !missing,own:Some(config.0.clone()).filter(|e|!e.is_empty() && !["audio.rust-native","audio.mpv-adapter",WEB_ENGINE].contains(&e.as_str())),folia,web:config.0==WEB_ENGINE});
            self.engine_config=Some(config);
            if missing {
                self.status_message=Some(lx_runtime::mpv::missing());
            }
            if resume || (startup && self.startup_auto_play) {
                let _=self.resume(gate);
            }
        }

        // Sleep Timer auto-stop check
        if let Some(deadline) = self.sleep_deadline {
            if Instant::now() >= deadline {
                self.sleep_deadline = None;
                self.last_one = self.playing && self.options.finish_song;
                self.status_message = Some(if self.last_one {
                    "定时时间已到，播完这首歌后停止".into()
                } else {
                    if self.playing {
                        self.playing = false;
                        let _ = self.player_tx.send(PlayerCmd::Pause(true));
                    }
                    "定时停止播放时间已到，已自动暂停".into()
                });
            }
        }

        if let Some(settings) = self.desktop.due() {
            self.save_pref(desktop::PREF, &settings);
        }
        if let Some(news) = self.record.poll(gate) {
            self.status_message = Some(news);
        }
        // A recording must not end because the computer sleeps.
        self.awake.keep(self.options.keep_awake || self.record.on(), self.playing || self.record.on());
        self.remember(false);
        self.downloads.poll(gate);
        if let Some(news) = lx_runtime::convert::news() {
            self.status_message = Some(news);
        }

        while let Ok(res) = self.player_rx.try_recv() {
            if !self.player_tx.accepts(&res) {
                continue;
            }
            match res.map_err(|e| e.1) {
                Ok(st) => {
                    if st.finished && !self.loading {
                        self.playing=false;
                        self.player_active=false;
                        self.position_ms=0;
                        if std::mem::take(&mut self.last_one) {
                            self.status_message = Some("定时停止：这首歌已播完".into());
                            continue;
                        }
                        if let Err(e)=self.step(true,false,gate){self.status_message=Some(e);}
                        continue;
                    }
                    let was_loading = self.loading && !self.stalled;
                    self.playing_file = st.file.clone();
                    self.video.plays(st.video.clone(), st.video_note.clone());
                    self.quality_now = sources::playing(&st, &self.preferred_quality);
                    self.quality_off = st.song.as_ref().is_some_and(|s| !s.is_local()) && st.place.as_ref().map_or(true, |p| p.quality != self.preferred_quality);
                    self.stalled = st.waiting;
                    self.browser = st.browser;
                    self.playing = st.playing;
                    self.player_active = st.buffering || st.song.is_some() || st.remote;
                    self.loading = st.loading();
                    if st.playing && !st.buffering {
                        self.error_skip_streak = 0;
                        self.cards.plays();
                        self.tries = 0;
                    }
                    if let Some(moved) = &st.moved {
                        self.device_moved(moved);
                    }
                    if self.player_active {
                        self.position_ms = (st.position.max(0.0) * 1000.).round() as u64;
                        self.position_at = Instant::now();
                    }
                    if st.duration > 0.0 {
                        self.duration_sec = st.duration as u32;
                    }
                    if !self.muted {self.volume = st.volume;}
                    if let Some(song) = st.song {
                        let changed = self
                            .current_song
                            .as_ref()
                            .is_none_or(|old| old.key() != song.key());
                        if (was_loading || changed) && st.playing {
                            if gate.is_plugin_enabled("library.native-sqlite"){self.record_history(&song);}
                            // The bar shows what plays. Only what nobody would expect is told.
                            let other = st.place.as_ref().and_then(|p| p.other.as_ref());
                            let news = self.video.trouble().map(|why| format!("视频打不开，先只播放声音（{why}）")).or_else(|| {
                                let other = other?;
                                let source = other.info().map(|v| text(&v["source"])).unwrap_or_default();
                                Some(format!("原平台无音源，已换用{}的「{} - {}」", lx_contract::platform_name(&source), other.name, other.artist))
                            });
                            if news.is_some() || self.status_message.as_ref().is_some_and(|m| m.contains("正在重试")) {
                                self.status_message = news;
                            }
                        }
                        if changed {
                            self.request_media((*song).clone(),gate);
                        }
                        self.current_song = Some((*song).clone());
                        let left = u64::from(self.duration_sec) * 1000;
                        if self.options.prepare_next && !self.last_one && st.playing && left > 0 && left.saturating_sub(self.position_ms) < 25_000 && self.prepared != song.key() {
                            self.prepared = song.key();
                            if let Some(next) = self.upcoming(gate).filter(|n| !n.is_local() && n.key() != song.key()) {
                                let _ = self.player_tx.send(PlayerCmd::Prepare(Box::new(next)));
                            }
                        }
                    }
                }
                Err(err) => {
                    self.playing = false;
                    self.loading = false;
                    let why = self.why_not(&err);
                    let again = self.current_song.as_ref().is_some_and(|s| !s.is_local())
                        && lx_runtime::lx_source::has_active_scripts()
                        && !err.contains("MPV") && !err.contains("输出设备")
                        // The same files would come again.
                        && !err.starts_with(lx_runtime::attempts::BELOW);
                    if again && self.tries < self.options.retries {
                        self.tries += 1;
                        let tries = self.tries;
                        if self.resume(gate).is_ok() {
                            // There is little room for it in the bar.
                            let short = err.trim_end_matches("，请稍后再试");
                            self.status_message = Some(format!("{short}，正在重试（{tries}/{}）", self.options.retries));
                            continue;
                        }
                    }
                    self.tries = 0;
                    let len = self.playback_view.as_ref().map_or(0, View::len);
                    if self.auto_skip_on_error && self.origin == PlayOrigin::Continuous && !err.contains("MPV") && !err.contains("输出设备")
                        && self.error_skip_streak < len.saturating_sub(1).min(3)
                    {
                        self.error_skip_streak += 1;
                        let was = self.current_song.as_ref().map(|s| (s.key(), s.name.clone())).unwrap_or_default();
                        self.failed = true;
                        let _ = self.handle(&KernelCommand::NextTrack, gate);
                        self.failed = false;
                        // A plugin may have chosen to stay.
                        self.status_message = Some(if !self.loading && self.current_song.as_ref().is_some_and(|s| s.key() == was.0) {
                            self.stay_on(why)
                        } else {
                            format!("「{}」放不了，已换下一首：{}", was.1, why.1)
                        });
                    } else {
                        self.status_message = Some(self.stay_on(why));
                    }
                }
            }
        }

        while let Ok(bg) = self.bg_rx.try_recv() {
            self.take_answer(bg, gate);
        }
        // What was asked for on a device goes on without it, such as a list that is to be played.
        let wait = |rt: &mut Self| {
            while let Some(bg) = rt.catalog_request.poll().or_else(|| rt.search.request.poll()) {
                rt.take_answer(bg, gate);
            }
        };
        if self.others_wait() { self.on_each(wait) } else { wait(self) }
        self.cards.expire();
        self.follow_list();
        if self.shown_at != self.visible_revision() {
            self.show_again();
        }
        self.follow_folia(gate);
    }

    fn projection(&self, gate: &dyn PluginGate) -> RuntimeProjection {
        let tracks = self.shown_tracks.get(self.tracks_key(gate), || {
            let filter_kw = self.playlist_filter.trim().to_lowercase();
            let tracks: Vec<Track> = self
                .current_songs
                .iter()
                .filter(|s| !self.hides(s, gate))
                .filter(|s| has(s, &filter_kw))
                .map(|s| self.song_to_track(s))
                .collect();
            tracks.into()
        });
        let current_track = self.current_song.as_ref().map(|s| self.song_to_track(s));

        const BOARDS: [(&str, &str); 6] = [("wy", "source.netease-public"), ("tx", "source.qq-public"), ("kg", "source.kugou-public"),
            ("kw", "source.kuwo-public"), ("mg", "source.migu-public"), ("qs", "source.soda-public")];
        let on = (BOARDS.map(|(_, plugin)| gate.is_plugin_enabled(plugin)), lx_runtime::bus::version());
        let charts = self.shown_charts.get(on, || {
            let all = catalog::ALL_BOARDS.iter().filter_map(|&(source, name, id)| {
                let at = BOARDS.iter().position(|b| b.0 == source).filter(|at| on.0[*at])?;
                Some(ChartItem { id, source: source.into(), name: name.into(), provider_plugin: BOARDS[at].1.into() })
            });
            let added = lx_runtime::bus::platforms().into_iter().flat_map(|p| p.charts.into_iter().map(move |(id, name)| ChartItem { id, source: p.id.into(), name, provider_plugin: p.plugin.clone() }));
            Arc::new(all.chain(added).collect())
        });

        let equalizer = gate.is_plugin_enabled(sound::EQ);
        let eq_presets = if equalizer { self.sound.curves() } else { vec![] };

        let playback_modes = MODES.iter().map(|(_, label)| (*label).into()).chain(lx_runtime::bus::modes().into_iter().map(|m| m.name)).collect();
        let (downloads, downloads_dir) = self.downloads_snapshot(gate);
        let position = self.position_now();
        let sleep_timer_rem_sec = sleep_left(self.sleep_deadline, self.last_one, Instant::now());

        let fetching = mpv::now();
        RuntimeProjection {
            playlists: self.playlists(gate),
            local_songs: self.local_songs(gate),
            recent: self.recent(gate),
            home: self.home(gate),
            active_playlist_id: self.active_playlist_id.clone(),
            active_playlist_title: self.active_playlist_title.clone(),
            playlist_filter: self.playlist_filter.clone(),
            tracks,
            charts,
            plaza: self.plaza.dto(gate),
            search: self.search.dto(&self.active_playlist_id, gate),
            sound: self.sound.dto(gate),
            last_search_query: self.last_search_query.clone(),
            last_search_source: self.last_search_source.clone(),
            search_history:if gate.is_plugin_enabled("library.search-history"){self.search_history.clone()}else{Vec::new()},
            disliked_count: if gate.is_plugin_enabled("library.dislike-list") { self.disliked.len() + self.rules.len() } else { 0 },
            kept_songs: {
                let (bytes, songs) = lx_runtime::kept::used();
                lx_contract::KeptSongs { bytes, songs }
            },
            dislike_rules: self.rules.text(),
            artwork:self.artwork.clone(),
            browser: self.engine_config.as_ref().filter(|c| c.0 == WEB_ENGINE).map(|_| {
                let task = self.browser.unwrap_or_default();
                lx_contract::BrowserSoundDto { sound: task.sound, intent: task.intent, jump: task.jump, heard: task.heard }
            }),
            host_sound: self.audio_devices.len() > 1,
            engine_note: self.engine_config.as_ref().filter(|c| c.2).map(|_| lx_runtime::mpv::missing()).unwrap_or_default(),
            search_lists_mode: self.search_lists_mode,
            catalog_loading: self.catalog_request.waiting(),
            search_songlists: self.search.shelf.shown(),
            eq_presets,
            playback_modes,
            audio_devices: self.audio_devices.clone(),
            lyrics_lines: self.lyrics_lines.clone(),
            jobs: self.cards.jobs(&self.screens.now).chain(mpv::jobs(&fetching, &downloads)).collect(),
            downloads,
            downloads_dir,
            lists: lx_contract::ListsDto { add_first: self.add_first },
            transfers: self.downloads.dto(if gate.is_plugin_enabled(download::CONVERTER) {
                self.shown_conversions.get(lx_runtime::convert::revision(), || download::conversions().into())
            } else {
                Default::default()
            }),
            effects: self.effects.dto(gate),
            recognition: self.recognition.dto(),
            comments: self.comments.dto(gate),
            lyric_finder: self.finder.dto(gate),
            song_key: self.song_key.dto(gate),
            update: self.update.dto(gate),
            record: self.record.dto(gate),
            mpv: mpv::dto(&fetching),
            sing: self.sing.dto(gate),
            scripts: self.scripts.dto(),
            ui: self.scripts.ui(),
            video: self.video.dto(gate),
            sync: self.devices.dto(),
            cloud: self.devices.cloud_dto(),
            folia: self.folia.dto(),
            accounts: self.accounts.dto(),
            sources: self.sources.dto(gate),
            quality: self.quality_now.0.clone(),
            quality_detail: self.quality_now.1.clone(),
            quality_lowered: self.quality_now.2,
            playing: self.playing,
            loading: self.loading,
            kept_in: self.kept_in(gate),
            current_track,
            position_sec:(position/1000) as u32,
            position_ms:position,
            duration_sec: self.duration_sec,
            volume: self.volume,
            muted:self.muted,
            active_mode_idx: self.mode_now(),
            platforms: Self::added_platforms(),
            speed_percent: self.speed_percent,
            active_eq_preset: if equalizer { self.sound.curve() } else { 0 },
            active_device: self.active_device.clone(),
            preferred_quality: self.preferred_quality.clone(),
            sleep_timer_rem_sec,
            lyric_offset_ms: self.lyric_offset_ms,
            show_translation: self.show_translation,
            show_roman: self.show_roman,
            desktop_lyrics_open: self.desktop.open && gate.is_plugin_enabled(desktop::ID),
            desktop_lyric: self.desktop.settings.clone(),
            hotkeys: self.hotkeys.dto(),
            options: self.options.clone(),
            queue_count: self.queue_count(),
            list: self.playing_list(),
            active_lx_source: self.active_lx_source.clone(),
            auto_skip_on_error: self.auto_skip_on_error,
            startup_auto_play: self.startup_auto_play,
            status_message: self.status_message.clone(),
        }
    }

    fn handle(
        &mut self,
        cmd: &KernelCommand,
        gate: &dyn PluginGate,
    ) -> Result<Option<String>, String> {
        if matches!(cmd,KernelCommand::RenamePlaylist{..}|KernelCommand::DeletePlaylist{..}|KernelCommand::SaveCurrentToPlaylist{..}) && !gate.is_plugin_enabled("library.native-sqlite"){return Err("原生曲库插件已停用".into());}
        match cmd {
            KernelCommand::Lists { action } => {
                let news = self.change_lists(action, gate)?;
                // A question is for the one who asked.
                if news.is_some() && !matches!(action, lx_contract::ListsAction::AskRemove { .. }) {
                    self.status_message = news.clone();
                }
                Ok(news)
            }
            KernelCommand::Mpv { action } => {
                // The program that was chosen is gone: any other will do again.
                if !matches!(action, lx_contract::MpvAction::Stop) && lx_runtime::mpv::check_path(&self.options.mpv_path).is_err() {
                    self.handle(&KernelCommand::Options { action: lx_contract::OptionsAction::Set { settings: serde_json::json!({ "mpv_path": "" }) } }, gate)?;
                }
                let news = self.mpv.apply(action, gate, &self.options)?;
                self.status_message = Some(news.clone());
                Ok(Some(news))
            }
            KernelCommand::Vst3 { action } => {
                let message = self.effects.apply(action)?;
                self.status_message = Some(message.clone());
                Ok(Some(message))
            }
            KernelCommand::Sing { action } => {
                let message = self.sing.voice.apply(action, gate, &self.effects)?;
                self.status_message = Some(message.clone());
                Ok(Some(message))
            }
            KernelCommand::Recognize { action } => {
                let output = if self.active_device == DEFAULT_OUTPUT { String::new() } else { self.active_device.clone() };
                let hint = self.current_song.as_ref().filter(|_| self.playing).map(|song| lx_runtime::recognize::Hint {
                    title: song.name.clone(),
                    artist: song.artist.clone(),
                    album: song.album.clone(),
                    track: match &song.source {
                        SongSource::Online(v) => format!("{}:{}", text(&v["source"]), text(&v["meta"]["songId"])),
                        _ => String::new(),
                    },
                });
                match self.recognition.apply(action, output, hint)? {
                    recognize::Outcome::Notice(message) => {
                        self.status_message = Some(message.clone());
                        Ok(Some(message))
                    }
                    recognize::Outcome::Search(query) => self.handle(
                        &KernelCommand::SearchOnline { query, source: "all".into(), search_lists: false },
                        gate,
                    ),
                }
            }
            KernelCommand::ImportLxSourceOnline { url } => {
                let message = self.sources.fetch(url)?;
                self.status_message = Some(message.clone());
                Ok(Some(message))
            }
            KernelCommand::Comments { action } => {
                let known = match action {
                    lx_contract::CommentAction::Open { track_id: Some(id) } => self.shown_song(id),
                    _ => None,
                };
                self.comments.apply(action, gate, self.current_song.as_ref(), |id| known.clone().filter(|s| s.key() == id))?;
                if matches!(action, lx_contract::CommentAction::Open { .. }) {
                    self.finder.close();
                    self.song_key.close();
                }
                Ok(None)
            }
            KernelCommand::Script { action } => {
                self.scripts.act(action)?;
                Ok(None)
            }
            KernelCommand::Ui { action: lx_contract::UiAction::Songs { title, songs, index } } => {
                let songs = songs.iter().take(5000).map(|v| lx_runtime::bus::song_in(v, "").map_err(|e| e.to_string())).collect::<Result<Vec<_>, _>>()?;
                let index = index.filter(|i| *i < songs.len());
                let tx = self.begin_track_request(format!("正在打开「{title}」…"));
                self.play_after = index.map(Start::At);
                let _ = tx.send(BgResult::SongsLoaded { id: format!("page:{title}"), title: title.clone(), songs, source_plugin: String::new() });
                Ok(None)
            }
            KernelCommand::Ui { action } => {
                let list = match action {
                    lx_contract::UiAction::Press { list, .. } if !list.is_empty() => {
                        let name = self.playlists(gate).iter().find(|l| l.id == *list).map(|l| l.name.clone());
                        serde_json::json!({ "id": list, "name": name })
                    }
                    _ => serde_json::Value::Null,
                };
                let named = match action {
                    lx_contract::UiAction::Press { tracks, .. } => tracks.iter().filter_map(|id| self.shown_song(id)).collect(),
                    _ => Vec::new(),
                };
                self.scripts.ui_act(action, |id| named.iter().find(|s| s.key() == id).cloned(), list)?;
                Ok(None)
            }
            KernelCommand::Record { action } => {
                let output = if self.active_device == DEFAULT_OUTPUT { "" } else { self.active_device.as_str() };
                let (settings, message) = self.record.apply(action, gate, output)?;
                if let Some(settings) = settings {
                    self.save_pref(record::PREF, &settings);
                }
                Ok(message)
            }
            KernelCommand::Update { action } => self.update.apply(action, gate, &self.options),
            KernelCommand::SongKey { action } => {
                if let Some(settings) = self.song_key.apply(action, gate, u64::from(self.duration_sec) * 1000)? {
                    self.save_pref(song_key::PREF, &settings);
                }
                if matches!(action, lx_contract::SongKeyAction::Open) {
                    self.comments.close();
                    self.finder.close();
                }
                Ok(None)
            }
            KernelCommand::LyricFinder { action } => {
                if matches!(action, lx_contract::LyricFinderAction::Open) {
                    self.comments.close();
                    self.song_key.close();
                }
                if !self.finder.apply(action, gate, self.current_song.as_ref())? {
                    return Ok(None);
                }
                let song = self.current_song.clone().ok_or("还没有播放歌曲")?;
                self.lyric_offset_ms = self.finder.playing(&song, gate);
                self.request_lyrics(song, gate);
                let message = match action {
                    lx_contract::LyricFinderAction::Restore => "已恢复自动歌词",
                    _ => "已更换这首歌的歌词",
                };
                self.status_message = Some(message.into());
                Ok(Some(message.into()))
            }
            KernelCommand::Video { action } => {
                if let Some(quality) = self.video.apply(action, gate)?.map(str::to_owned) {
                    self.save_pref(video::PREF, &quality);
                }
                Ok(self.video.lacks().map(|why| {
                    self.status_message = Some(why.clone());
                    why
                }))
            }
            KernelCommand::Sources { action } => {
                let (pref, message) = self.sources.apply(action, gate)?;
                if let Some((key, value)) = pref {
                    self.save_pref(key, &value);
                }
                self.status_message = Some(message.clone());
                Ok(Some(message))
            }
            KernelCommand::Folia { action } => {
                let (key, on, message) = self.folia.apply(action)?;
                self.save_pref(key, if on { "true" } else { "false" });
                self.status_message = Some(message.into());
                Ok(Some(message.into()))
            }
            KernelCommand::Cloud { action } => {
                let message = self.devices.apply_cloud(action, gate.enabled_lx_script_paths())?;
                self.status_message = Some(message.clone());
                Ok(Some(message))
            }
            KernelCommand::Sync { action } => {
                let message = self.devices.apply(action)?;
                if matches!(action, SyncAction::Restore { .. }) {
                    self.reload_shared();
                }
                self.status_message = Some(message.clone());
                Ok(Some(message))
            }
            KernelCommand::Account { action } => match self.accounts.apply(action)? {
                accounts::Outcome::Notice(message) => {
                    self.status_message = Some(message.clone()).filter(|m| !m.is_empty());
                    Ok(self.status_message.clone())
                }
                accounts::Outcome::Open(place) => {
                    let message = format!("正在加载「{}」…", place.name);
                    let tx = self.begin_track_request(message.clone());
                    let plugin = platform_plugin(&place.source)?;
                    tx.run(move || {
                        match place.read() {
                            Ok(songs) => BgResult::SongsLoaded {
                                id: place.key(),
                                title: place.name.clone(),
                                songs,
                                source_plugin: plugin.into(),
                            },
                            Err(e) => BgResult::Error(format!("加载「{}」失败: {e}", place.name)),
                        }
                    });
                    Ok(None)
                }
                accounts::Outcome::Add(place, tracks) => {
                    let songs = tracks
                        .iter()
                        .map(|id| {
                            self.shown_song(id).ok_or_else(|| "未找到目标歌曲".to_string())
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    if songs.is_empty() {
                        return Err("请先选择歌曲".into());
                    }
                    Ok(Some(self.change_platform(place, songs, true)))
                }
            },
            KernelCommand::OpenPlaylist { playlist_id } => {
                self.playlist_filter.clear();
                if let Some(id) = playlist_id.strip_prefix("native:") {
                    if !gate.is_plugin_enabled("library.native-sqlite") {
                        return Err("原生 SQLite 曲库插件已停用，请在插件中心启用".into());
                    }
                    let title = self
                        .build_playlists(gate)
                        .into_iter()
                        .find(|p| p.id == *playlist_id)
                        .map(|p| p.name)
                        .ok_or("歌单不存在")?;
                    self.load_native_list(id, &title)?;
                    self.leave_catalog();
                    Ok(None)
                } else if playlist_id == LOCAL {
                    if !gate.is_plugin_enabled("library.local-folder") {
                        return Err("本地文件夹扫描插件已停用".into());
                    }
                    self.show_local()?;
                    self.leave_catalog();
                    Ok(None)
                } else if let Some(id) = playlist_id.strip_prefix(DOUBLES) {
                    let said = self.handle(&KernelCommand::Lists { action: lx_contract::ListsAction::Doubles { list_id: format!("native:{id}") } }, gate)?;
                    // There are none any more, so this list is not on screen.
                    if self.active_playlist_id != *playlist_id {
                        return Err(said.unwrap_or_else(|| "歌单不存在".into()));
                    }
                    self.leave_catalog();
                    Ok(None)
                } else {
                    self.back_to(playlist_id, gate).map(|()| None)
                }
            }
            KernelCommand::CreatePlaylist { name } => {
                if !gate.is_plugin_enabled("library.native-sqlite") {
                    return Err("原生 SQLite 曲库插件已停用".into());
                }
                let Some(ref p) = self.store_path else {
                    return Err("原生曲库未就绪".into());
                };
                let db = Store::open(p).map_err(|e| e.to_string())?;
                let id = db.name(None, name).map_err(|e| e.to_string())?;
                self.load_native_list(&id, name.trim())?;
                self.leave_catalog();
                let msg = format!("已新建歌单「{}」", name.trim());
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::RenamePlaylist {
                playlist_id,
                new_name,
            } => {
                let raw_id = playlist_id.strip_prefix("native:").unwrap_or(playlist_id);
                let Some(ref p) = self.store_path else {
                    return Err("原生曲库未就绪".into());
                };
                let db = Store::open(p).map_err(|e| e.to_string())?;
                db.name(Some(raw_id), new_name).map_err(|e| e.to_string())?;
                if self.active_playlist_id == format!("native:{raw_id}") {
                    self.active_playlist_title = new_name.trim().into();
                }
                let msg = format!("歌单已重命名为「{}」", new_name.trim());
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::DeletePlaylist { playlist_id } => {
                let raw_id = playlist_id.strip_prefix("native:").unwrap_or(playlist_id);
                let Some(ref p) = self.store_path else {
                    return Err("原生曲库未就绪".into());
                };
                let db = Store::open(p).map_err(|e| e.to_string())?;
                let taken = db.take_list(raw_id).map_err(|e| e.to_string())?;
                if self.active_playlist_id == format!("native:{raw_id}") {
                    let _ = self.load_native_list(LOVE, "我喜欢");
                }
                let msg = "已删除自建歌单".to_string();
                self.cards.taken(&self.screens.now, &msg, taken);
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::SaveCurrentToPlaylist { name } => {
                if self.current_songs.is_empty() {
                    return Err("当前列表没有可收藏的歌曲".into());
                }
                let Some(ref p) = self.store_path else {
                    return Err("原生曲库未就绪".into());
                };
                let db = Store::open(p).map_err(|e| e.to_string())?;
                let base_title = name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&self.active_playlist_title);
                let clean_title: String = base_title.chars().take(48).collect();
                let list_name = if db
                    .lists()
                    .unwrap_or_default()
                    .into_iter()
                    .any(|l| store::shown_name(&l.id, l.name) == clean_title)
                {
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() % 1000)
                        .unwrap_or(1);
                    format!("{} #{}", clean_title, ts)
                } else {
                    clean_title
                };
                let new_id = db.name(None, &list_name).map_err(|e| e.to_string())?;
                let added = db
                    .add(&new_id, &self.current_songs)
                    .map_err(|e| e.to_string())?;
                let msg = format!("已保存为本地歌单「{}」（共 {} 首）", list_name, added);
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::ClearSearchHistory=>{
                if !gate.is_plugin_enabled("library.search-history"){return Err("搜索历史插件已停用".into());}
                self.search_history.clear();
                self.save_pref("search_history","[]");
                self.status_message=Some("搜索历史已清空".into());
                Ok(None)
            }
            KernelCommand::ToggleDislike { .. } | KernelCommand::ClearDislikes | KernelCommand::SetDislikeRules { .. } => {
                if !gate.is_plugin_enabled("library.dislike-list"){return Err("歌曲屏蔽插件已停用".into());}
                let db = self.store_path.as_ref().and_then(|p| Store::open(p).ok()).ok_or("原生曲库未就绪")?;
                let edit = |change: &dyn Fn(&mut Rules)| Rules::edit(&db, change).map_err(|e| e.to_string());
                let message = match cmd {
                    KernelCommand::ToggleDislike { track_id } => {
                        let song = self.shown_song(track_id).ok_or("未找到歌曲")?;
                        let old = self.disliked.remove(track_id);
                        match self.rules.blocking(&song) {
                            Some(rule) => {
                                *self.rules = edit(&|r| r.retain(|x| x != rule))?;
                                "已取消屏蔽"
                            }
                            None if old => "已取消屏蔽",
                            None => {
                                *self.rules = edit(&|r| r.add(&song.name, &song.artist))?;
                                "已屏蔽该曲目，可在设置中恢复"
                            }
                        }
                    }
                    KernelCommand::SetDislikeRules { rules } => {
                        *self.rules = edit(&|r| *r = Rules::parse(rules))?;
                        "屏蔽规则已保存"
                    }
                    _ => {
                        self.disliked.clear();
                        *self.rules = edit(&|r| *r = Rules::default())?;
                        "已清空屏蔽列表"
                    }
                };
                self.save_pref("disliked",&serde_json::to_string(&*self.disliked).unwrap());
                self.status_message=Some(message.into());
                Ok(Some(message.into()))
            }
            KernelCommand::FilterCurrentPlaylist { keyword } => {
                self.playlist_filter = keyword.clone();
                Ok(None)
            }
            KernelCommand::OpenChart { .. } | KernelCommand::OpenSonglist { .. } => {
                let (src, name, id, is_list, play) = match cmd {
                    KernelCommand::OpenSonglist { source, name, playlist_id, play } =>
                        (source.as_str(), name, *playlist_id, true, *play),
                    KernelCommand::OpenChart { source, name, chart_id, play } =>
                        (source.as_deref().unwrap_or("wy"), name, *chart_id, false, *play),
                    _ => unreachable!(),
                };
                let plugin = platform_plugin(src)?;
                if !gate.is_plugin_enabled(plugin) {
                    return Err(format!("{}插件已停用，请在插件中心启用", catalog::platform_label(src)));
                }
                if src == "bili" { return Err("哔哩哔哩没有榜单，请在「平台音乐」登录后打开收藏夹".into()); }
                let label = if is_list { "歌单" } else { "榜单" };
                let kind = if is_list { "songlist" } else { "chart" };
                let message = format!("正在加载{}{}「{}」…", catalog::platform_label(src), label, name);
                let priority = shelf::opening(src);
                let tx = self.begin_track_request(message.clone());
                self.catalog_request.prioritize(priority);
                self.play_after = play.then_some(Start::All);
                let source = src.to_owned();
                // Charts of all platforms have similar names.
                let title = if is_list { name.clone() } else { format!("{} · {name}", catalog::platform_label(src)) };
                tx.run(move || {
                    let result = if is_list {
                        catalog::open_songlist(&source, id)
                    } else {
                        catalog::board(&source, &title, id).run().and_then(|response| match response {
                            Response::Songs(_, songs, _) => Ok(songs),
                            _ => Err("榜单未返回歌曲列表".into()),
                        })
                    };
                    match result {
                        Ok(songs) => BgResult::SongsLoaded {
                            id: format!("{kind}:{source}:{id}"),
                            title, songs, source_plugin: plugin.into(),
                        },
                        Err(e) => BgResult::Error(format!("加载{label}失败: {e}")),
                    }
                });
                Ok(None)
            }
            KernelCommand::Plaza { action } => {
                let place = self.plaza.apply(action, gate)?;
                self.search.leave();
                self.catalog_request.cancel();
                self.play_after = None;
                if let Some(place) = place {
                    self.save_pref(plaza::PREF, &place);
                }
                Ok(None)
            }
            KernelCommand::Search { action } => {
                self.search.apply(action, &self.active_playlist_id, gate)?;
                // The global input is present on every page. Typing in it
                // neither opens search nor dismisses the current playlist.
                if matches!(action, lx_contract::SearchAction::Tips { .. }) {
                    return Ok(None);
                }
                self.plaza.leave();
                if self.catalog_request.leaving_tracks() {
                    self.play_after = None;
                }
                // Popular words can be shown without any result cards.
                // Only returning to the results view or using the list resumes it.
                if !matches!(action, lx_contract::SearchAction::Hot { .. }) {
                    self.search.resume_shelf();
                }
                if matches!(action, lx_contract::SearchAction::Order { .. }) {
                    self.save_pref(search::ORDER, self.search.shelf.order());
                }
                Ok(None)
            }
            // A video address works in the search box as well as in the import dialog.
            KernelCommand::ImportOnlinePlaylist { input: address } | KernelCommand::SearchOnline { query: address, .. }
                if lx_runtime::bili::parse_video(address).is_some() || address.contains("b23.tv/") =>
            {
                let plugin = "source.bilibili-public";
                if !gate.is_plugin_enabled(plugin) {
                    return Err("哔哩哔哩插件已停用，请在插件中心启用".into());
                }
                let message = "正在读取哔哩哔哩视频…".to_string();
                let tx = self.begin_track_request(message.clone());
                let address = address.clone();
                if let KernelCommand::SearchOnline { query, source, .. } = cmd {
                    self.last_search_query = query.clone();
                    self.last_search_source = source.clone();
                    self.search_lists_mode = false;
                }
                tx.run(move || {
                    match lx_runtime::bili::open_video(&address) {
                        Ok(songs) => BgResult::SongsLoaded {
                            id: format!("bili:{address}"),
                            title: songs[0].info().ok().map(|v| text(&v["meta"]["platformData"]["videoTitle"])).unwrap_or_default(),
                            songs,
                            source_plugin: plugin.into(),
                        },
                        Err(e) => BgResult::Error(e.to_string()),
                    }
                });
                Ok(Some(message))
            }
            // And the address of a file with sound or a picture.
            KernelCommand::SearchOnline { query, source, .. } if lx_runtime::transfer::is_media(query) => {
                let song = lx_runtime::transfer::direct(query.trim()).map_err(|e| e.to_string())?;
                self.last_search_query = query.clone();
                self.last_search_source = source.clone();
                self.search_lists_mode = false;
                let tx = self.begin_track_request("正在打开链接…".into());
                let _ = tx.send(BgResult::SongsLoaded { id: format!("link:{}", query.trim()), title: song.name.clone(), songs: vec![song], source_plugin: String::new() });
                Ok(None)
            }
            // So does the address of a playlist.
            KernelCommand::SearchOnline { query, source, .. } if catalog::share_platform(query).is_some() => {
                self.last_search_query = query.clone();
                self.last_search_source = source.clone();
                self.search_lists_mode = false;
                self.handle(&KernelCommand::ImportOnlinePlaylist { input: query.clone() }, gate)
            }
            KernelCommand::ImportOnlinePlaylist { input } => {
                // A bare number is a NetEase playlist unless the platform stands in front of it: `kw:123`.
                let input = input.trim();
                let named = input.split_once(':').filter(|(s, _)| ["wy", "tx", "kg", "kw", "mg", "qs"].contains(s) || lx_runtime::bus::platform(s).is_some());
                let (source, address) = match (catalog::share_platform(input), named) {
                    (Some(source), _) => (source.to_owned(), catalog::share_address(input)),
                    (None, Some((source, id))) => (source.to_owned(), id.trim().to_owned()),
                    (None, None) if input.parse::<u64>().is_ok() => ("wy".to_owned(), input.to_owned()),
                    _ => return Err("请粘贴网易云、QQ、酷狗、酷我、咪咕或汽水音乐的歌单分享链接，或输入「平台:歌单 ID」，例如 kw:1082685104".into()),
                };
                let plugin = platform_plugin(&source)?;
                if !gate.is_plugin_enabled(plugin) {
                    return Err(format!("{}插件已停用，请在插件中心启用", catalog::platform_label(&source)));
                }
                let message = format!("正在读取{}歌单…", catalog::platform_label(&source));
                let priority = shelf::opening(&source);
                let tx = self.begin_track_request(message.clone());
                self.catalog_request.prioritize(priority);
                tx.run(move || {
                    match catalog::open_shared(&source, &address) {
                        Ok(list) if list.songs.is_empty() => BgResult::Error("歌单里没有可用的歌曲".into()),
                        Ok(list) => BgResult::SongsLoaded {
                            id: format!("shared:{source}:{address}"),
                            title: if list.name.is_empty() { format!("{}歌单", catalog::platform_label(&source)) } else { list.name },
                            songs: list.songs,
                            source_plugin: plugin.into(),
                        },
                        Err(e) => BgResult::Error(format!("歌单读取失败: {e}")),
                    }
                });
                Ok(Some(message))
            }
            KernelCommand::SearchOnline {
                query,
                source,
                search_lists,
            } => {
                let q_text = query.trim().to_string();
                if q_text.is_empty() {
                    return Err("请输入搜索关键词".into());
                }
                let sources = if source == "all" {
                    let enabled = Self::enabled_platform_sources(gate);
                    if enabled.is_empty() {
                        return Err("请在插件中心启用至少一个平台".into());
                    }
                    enabled
                } else {
                    if !gate.is_plugin_enabled(platform_plugin(source)?) {
                        return Err(format!("{}插件已停用，请在插件中心启用", catalog::platform_label(source)));
                    }
                    vec![source.clone()]
                };
                if gate.is_plugin_enabled("library.search-history") && q_text.len()<=512 {
                    self.search_history.retain(|q|q!=&q_text);
                    self.search_history.insert(0,q_text.clone());
                    self.search_history.truncate(self.options.history.into());
                    self.save_pref("search_history",&serde_json::to_string(&self.search_history).unwrap());
                }
                self.last_search_query = q_text.clone();
                self.last_search_source = source.clone();
                self.search_lists_mode = *search_lists;
                self.save_pref("search_source", source);
                let kind = if *search_lists { "歌单" } else { "单曲" };
                let message = format!("正在搜索{}{}「{}」…", catalog::platform_label(source), kind, q_text);
                let quest = search::Quest { source: source.clone(), sources, text: q_text, lists: *search_lists, page: 1 };
                self.plaza.leave();
                self.search.begin(quest.clone());
                let tx = if *search_lists {
                    self.status_message = Some(message.clone());
                    self.catalog_request.begin()
                } else {
                    self.begin_track_request(message.clone())
                };
                self.catalog_request.mark_search();
                self.search.quest.page = 0;
                quest.start(tx);
                Ok(None)
            }
            KernelCommand::LoadRelated { track_id, artist_only } => {
                let song = self.shown_song(track_id).ok_or("未找到目标歌曲")?;
                let source = song.info().map(|info| text(&info["source"])).unwrap_or_default();
                let own = platform_plugin(&source).ok().filter(|p| gate.is_plugin_enabled(p));
                // Every platform that is switched on recommends songs, the artist's own are only on that of the song.
                let plugin = own.unwrap_or("library.native-sqlite");
                if *artist_only && own.is_none() {
                    let label = if source.is_empty() { "本地歌曲没有歌手页面".into() } else { format!("{}插件已停用，请在插件中心启用", catalog::platform_label(&source)) };
                    return Err(label);
                }
                // Platforms without artist pages in the catalog are searched by name.
                if *artist_only && source != "wy" {
                    let query = song.artist.split('、').next().unwrap_or_default().to_owned();
                    return self.handle(&KernelCommand::SearchOnline { query, source, search_lists: false }, gate);
                }
                let label = if *artist_only {
                    catalog::related(&song, true).map(|q| q.name).ok_or("该歌曲缺少歌手资料")?
                } else {
                    format!("相似歌曲 · {}", song.name)
                };
                let artist_only = *artist_only;
                let message = format!("正在加载 {label}…");
                let tx = self.begin_track_request(message.clone());
                tx.run(move || {
                    let result = if artist_only {
                        catalog::related(&song, true).ok_or_else(|| "该歌曲缺少歌手资料".into()).and_then(|q| q.run()).and_then(|r| match r {
                            Response::Songs(_, songs, _) => Ok(songs),
                            _ => Err("未找到相关歌曲".into()),
                        })
                    } else {
                        lx_runtime::account::similar_songs(&song)
                    };
                    match result {
                        Ok(songs) => BgResult::SongsLoaded {
                            id: format!("related:{label}"),
                            title: label,
                            songs,
                            source_plugin: plugin.into(),
                        },
                        Err(e) => BgResult::Error(format!("查询失败: {e}")),
                    }
                });
                Ok(None)
            }
            KernelCommand::LoadAlbum { track_id } => {
                let song = self.shown_song(track_id).ok_or("未找到目标歌曲")?;
                let source = song.info().ok().filter(|_| !song.is_local()).map(|info| text(&info["source"])).unwrap_or_default();
                let local = source.is_empty() || source == "local";
                if local && song.album.trim().is_empty() {
                    return Err("这首歌的文件里没有写专辑".into());
                }
                let plugin = if local { "library.local-folder" } else { platform_plugin(&source)? };
                if !gate.is_plugin_enabled(plugin) {
                    return Err(if local { "本地文件夹扫描插件已停用".into() } else { format!("{}插件已停用，请在插件中心启用", catalog::platform_label(&source)) });
                }
                let name = song.album.clone();
                // Others also call an album "Greatest Hits": what lies beside this song or is by the same artist belongs to it.
                let folder = |s: &Song| s.local_path().ok().and_then(|p| p.parent().map(Path::to_owned));
                let (artist, beside) = (song.artist.clone(), local.then(|| folder(&song)).flatten());
                let path = self.store_path.clone();
                let tx = self.begin_track_request(format!("正在加载专辑「{name}」…"));
                tx.run(move || {
                    let found = if local {
                        path.ok_or_else(|| "原生曲库不可用".into()).and_then(|p| Store::open(&p)?.of_this_computer()).map(|mut all| {
                            all.retain(|s| s.album == name && (s.artist == artist || beside.is_some() && folder(s) == beside));
                            all.sort_by_cached_key(|s| in_order(&s.key()));
                            (name.clone(), all)
                        })
                    } else {
                        catalog::album(&source, "", &song).map(|a| (a.name, a.songs))
                    };
                    match found {
                        Ok((title, songs)) if !songs.is_empty() => BgResult::SongsLoaded { id: format!("album:{source}:{title}:{}", songs[0].key()), title, songs, source_plugin: plugin.into() },
                        Ok(_) => BgResult::Error("专辑里没有可以显示的歌曲".into()),
                        Err(e) => BgResult::Error(format!("专辑加载失败: {e}")),
                    }
                });
                Ok(None)
            }
            KernelCommand::PlayTrack { track_id } => {
                let Some(idx) = self.current_songs.iter().position(|s| s.key() == *track_id) else {
                    return Err("未在当前列表找到该歌曲".into());
                };
                let view = self.current_view.clone().ok_or("当前列表不可播放")?;
                self.chose(PlayOrigin::Selection);
                if self.options.fresh_shuffle {
                    self.shuffle = Default::default();
                }
                let song = self.current_songs[idx].clone();
                let message = self.play_index(view, idx, self.active_playlist_id.clone(), gate)?;
                self.keep_tried(&song, gate);
                Ok(message)
            }
            KernelCommand::PlayAll { shuffle, list_id } => self.play_all(*shuffle, list_id, gate),
            KernelCommand::Queue { action } => self.change_queue(action, gate),
            KernelCommand::AddToPlayQueue { track_id } => {
                let action = lx_contract::ListsAction::Queue { track_ids: vec![track_id.clone()] };
                self.handle(&KernelCommand::Lists { action }, gate)
            }
            KernelCommand::AddTrackToPlaylist { track_id, playlist_id } => {
                let action = lx_contract::ListsAction::Add { list_id: playlist_id.clone(), track_ids: vec![track_id.clone()], take: false, new_list: String::new() };
                self.handle(&KernelCommand::Lists { action }, gate)
            }
            KernelCommand::RemoveTrackFromPlaylist { track_id } => {
                let action = lx_contract::ListsAction::Remove { track_ids: vec![track_id.clone()], list_id: String::new(), confirmation: String::new() };
                self.handle(&KernelCommand::Lists { action }, gate)
            }
            KernelCommand::Heard { report: r } => {
                let report = lx_runtime::browser::Report { sound: r.sound, intent: r.intent, jump: r.jump, position: r.position, duration: r.duration, sounding: r.sounding, ended: r.ended, failed: r.failed };
                self.player_tx.send(PlayerCmd::Heard(report)).map_err(|_| "播放器已退出")?;
                Ok(None)
            }
            KernelCommand::TogglePlay => {
                if !self.player_active && !self.loading {
                    self.chose(PlayOrigin::Selection);
                    return self.resume(gate);
                }
                self.player_tx.send(PlayerCmd::Toggle).map_err(|_| "播放器已退出")?;
                Ok(None)
            }
            KernelCommand::NextTrack | KernelCommand::PrevTrack => {
                let next = matches!(cmd, KernelCommand::NextTrack);
                self.step(next,true,gate)
            }
            KernelCommand::Seek{..}|KernelCommand::SeekMs{..}=>{
                let ms=match cmd{
                    KernelCommand::Seek{position_sec}=>*position_sec as u64*1000,
                    KernelCommand::SeekMs{position_ms}=>*position_ms,
                    _=>unreachable!()
                };
                self.seek_to(ms)?;
                Ok(None)
            }
            KernelCommand::SetMuted{muted}=>{
                self.muted=*muted;
                let _=self.player_tx.send(PlayerCmd::Volume(if *muted{0}else{self.volume}));
                Ok(None)
            }
            KernelCommand::SetVolume { volume } => {
                self.muted=false;
                self.volume = (*volume).min(100);
                let _ = self.player_tx.send(PlayerCmd::Volume(self.volume));
                Ok(None)
            }
            KernelCommand::SetEqPreset { index } => {
                let id = self.sound.curve_id(*index).ok_or("没有这个均衡器预设")?;
                self.handle(&KernelCommand::Sound { action: lx_contract::SoundAction::Curve { id } }, gate)
            }
            KernelCommand::Sound { action } => {
                let news = self.sound.apply(action, gate)?;
                if let Some(settings) = self.sound.due() {
                    self.save_pref(sound::PREF, &settings);
                }
                if news.is_some() {
                    self.status_message = news.clone();
                }
                Ok(news)
            }
            KernelCommand::SetPlaybackMode { index } => {
                let own = lx_runtime::bus::modes();
                let idx = (*index) % (MODES.len() + own.len());
                let own = idx.checked_sub(MODES.len()).map(|i| own[i].clone());
                let label = own.as_ref().map_or_else(|| MODES[idx].1.to_owned(), |m| m.name.clone());
                self.own_mode = own.map(|m| m.id);
                if self.own_mode.is_none() {
                    self.active_mode_idx = idx;
                }
                // Shuffling begins with the song that plays.
                self.shuffle = Default::default();
                if let (Some(view), Some(now)) = (&self.playback_view, self.current_idx) {
                    self.shuffle.played(&self.playback_list, view.len(), now);
                }
                let _ = self.player_tx.send(PlayerCmd::Mode(if self.own_mode.is_some() { 1 } else { idx }));
                self.save_pref("play_mode", self.own_mode.as_ref().unwrap_or(&idx.to_string()));
                self.plan_next();
                self.status_message = Some(format!("播放模式已切换为「{label}」"));
                Ok(Some(format!("播放模式 -> {label}")))
            }
            KernelCommand::SetSpeed { speed_percent } => {
                let sp = (*speed_percent).clamp(50, 200);
                self.speed_percent = sp;
                let _ = self.player_tx.send(PlayerCmd::Speed(sp));
                self.save_pref("play_speed", &sp.to_string());
                self.status_message =
                    Some(format!("倍速播放已调整为 {:.2}x", sp as f32 / 100.0));
                Ok(Some(format!("播放倍速 -> {:.2}x", sp as f32 / 100.0)))
            }
            KernelCommand::SetPreferredQuality { quality } => {
                let q = match quality.as_str() {
                    "128k" | "320k" | "flac" | "hires" | "atmos" | "atmos_plus" | "master" => quality.clone(),
                    _ => "320k".into(),
                };
                let changed = std::mem::replace(&mut self.preferred_quality, q.clone()) != q;
                lx_runtime::lx_source::set_preferred_quality(&q);
                // Choosing the same again asks for a song once more that was not to be had like that.
                if changed || self.quality_off {
                    let _ = self.player_tx.send(PlayerCmd::Reload);
                }
                self.save_pref("preferred_quality", &q);
                let label = match q.as_str() {
                    "128k" => "128K 标准音质",
                    "320k" => "320K 高品音质",
                    "flac" => "FLAC 无损音质",
                    "hires" => "Hi-Res 高解析 24Bit",
                    "atmos" => "臻品音质",
                    "atmos_plus" => "臻品音质 2.0",
                    "master" => "母带 Master",
                    _ => "320K 高品音质",
                };
                let msg = format!("默认优先播放音质已设为「{}」", label);
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::SetActiveLxSource { source_id } => {
                let norm = if source_id.trim().is_empty() {
                    "auto".to_string()
                } else {
                    source_id.trim().to_string()
                };
                self.active_lx_source = norm.clone();
                apply_lx_source_pref(&norm);
                self.save_pref("active_lx_source", &norm);
                self.ask_sources();
                let label = match norm.as_str() {
                    "auto" => "自动轮询已启用落雪源".to_string(),
                    "public" => "仅使用公开免费音源".to_string(),
                    other => other.strip_prefix("user.source.").unwrap_or(other).to_string(),
                };
                let msg = format!("当前音乐来源已切换为「{}」", label);
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::SetAutoSkipOnError { enabled } => {
                self.auto_skip_on_error = *enabled;
                self.save_pref(
                    "auto_skip_on_error",
                    if *enabled { "true" } else { "false" },
                );
                let msg = format!(
                    "播放失败自动跳下一首：{}",
                    if *enabled { "已开启" } else { "已关闭" }
                );
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::SetStartupAutoPlay { enabled } => {
                self.startup_auto_play = *enabled;
                self.save_pref(
                    "startup_auto_play",
                    if *enabled { "true" } else { "false" },
                );
                let msg = format!(
                    "启动后自动播放：{}",
                    if *enabled { "已开启" } else { "已关闭" }
                );
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::SetSleepTimer { minutes } => {
                if *minutes == 0 {
                    self.sleep_deadline = None;
                    self.last_one = false;
                    let msg = "已取消定时停止播放".to_string();
                    self.status_message = Some(msg.clone());
                    Ok(Some(msg))
                } else {
                    let mins = (*minutes).min(1440);
                    self.last_one = false;
                    self.sleep_deadline =
                        Some(Instant::now() + Duration::from_secs(mins as u64 * 60));
                    let msg = format!("已开启定时停止：{} 分钟后自动暂停播放", mins);
                    self.status_message = Some(msg.clone());
                    Ok(Some(msg))
                }
            }
            KernelCommand::SetAudioDevice { device } => {
                if !self.audio_devices.contains(device) {
                    return Err("输出设备不可用，请重新选择".into());
                }
                let name = if device == DEFAULT_OUTPUT { "" } else { device };
                self.player_tx.send(PlayerCmd::Device(name.to_owned())).map_err(|_| "播放器已退出")?;
                self.active_device = device.clone();
                self.save_pref("audio_device", name);
                self.status_message = Some(format!("默认音频输出设备 -> {}", device));
                Ok(Some(format!("输出设备 -> {}", device)))
            }
            KernelCommand::AdjustLyricOffset { delta_ms, reset, to_ms } => {
                let to = if *reset { 0 } else { to_ms.unwrap_or(self.lyric_offset_ms.saturating_add(*delta_ms)) };
                self.lyric_offset_ms = to.clamp(-600_000, 600_000);
                if let Some(song) = &self.current_song {
                    self.finder.moved(song, self.lyric_offset_ms, gate)?;
                }
                if self.lyric_text.is_some() {
                    self.compose_lyric();
                }
                let msg = format!("歌词时间轴偏移: {} 秒", lx_contract::seconds(self.lyric_offset_ms, true));
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::ToggleLyricTranslation => {
                self.show_translation = !self.show_translation;
                self.save_pref("lyric_translation",&self.show_translation.to_string());
                let msg = format!(
                    "歌词双语翻译已{}",
                    if self.show_translation { "开启" } else { "隐藏" }
                );
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::ToggleLyricRoman => {
                self.show_roman = !self.show_roman;
                self.save_pref("lyric_roman",&self.show_roman.to_string());
                let msg = format!(
                    "歌词罗马音已{}",
                    if self.show_roman { "开启" } else { "隐藏" }
                );
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::ToggleDesktopLyrics => {
                let on = !self.desktop.open || !gate.is_plugin_enabled(desktop::ID);
                self.handle(&KernelCommand::DesktopLyric { action: lx_contract::DesktopLyricAction::Show { on } }, gate)
            }
            KernelCommand::OpenLink { link } => self.open_link(link, gate),
            KernelCommand::Options { action: lx_contract::OptionsAction::EmptySongs } => {
                lx_runtime::kept::clear();
                self.status_message = Some("已清空歌曲缓存".into());
                Ok(self.status_message.clone())
            }
            KernelCommand::Options { action } => {
                let old = self.options.clone();
                if let Some(token) = options::change(&mut self.options, action)? {
                    self.save_pref(options::INDEX_TOKEN, &token);
                }
                let new = &self.options;
                if *new == old {
                    return Ok(None);
                }
                self.save_pref(options::PREF, &serde_json::to_string(new).unwrap_or_default());
                let mpv = |o: &lx_contract::OptionsDto| (o.mpv_path.clone(), o.mpv_args.clone(), o.mpv_pure, o.mpv_exclusive, o.mpv_rate);
                // Nothing is left behind that is never used again.
                if new.song_cache == 0 && old.song_cache != 0 {
                    lx_runtime::kept::stop();
                }
                if mpv(new) != mpv(&old) {
                    let _ = self.player_tx.send(PlayerCmd::Restart);
                }
                let (characters, badges, history) = (new.traditional != old.traditional, new.show_platform != old.show_platform, usize::from(new.history));
                if characters {
                    self.set_lyrics(self.lyrics_plain.clone());
                }
                if badges {
                    self.on_each(|rt| rt.shown_tracks = Default::default());
                }
                if self.search_history.len() > history {
                    self.search_history.truncate(history);
                    self.save_pref("search_history", &serde_json::to_string(&self.search_history).unwrap_or_default());
                }
                Ok(None)
            }
            KernelCommand::Hotkeys { action } => {
                if !gate.is_plugin_enabled(hotkeys::ID) {
                    return Err("快捷键插件已停用，请在插件中心启用".into());
                }
                let news = self.hotkeys.apply(action)?;
                match action {
                    lx_contract::HotkeyAction::Press { action } => return self.press(action, gate),
                    lx_contract::HotkeyAction::Taken { .. } => {}
                    _ => self.save_pref(hotkeys::PREF, &self.hotkeys.stored()),
                }
                if news.is_some() {
                    self.status_message = news.clone();
                }
                Ok(news)
            }
            KernelCommand::DesktopLyric { action } => {
                if !gate.is_plugin_enabled(desktop::ID) {
                    return Err("桌面歌词插件已停用，请在插件中心启用".into());
                }
                let was = self.desktop.open;
                self.desktop.apply(action)?;
                if self.desktop.open == was {
                    return Ok(None);
                }
                self.save_pref(desktop::OPEN, &self.desktop.open.to_string());
                let news = if self.desktop.open { "桌面歌词已显示" } else { "桌面歌词已关闭" };
                self.status_message = Some(news.into());
                Ok(Some(news.into()))
            }
            KernelCommand::ExportCurrentLrc { target_path } => {
                if self.lyrics_lines.is_empty() {
                    return Err("当前曲目没有可导出的歌词".into());
                }
                let mut out = String::new();
                for line in self.lyrics_lines.iter() {
                    let t = line.time_ms.saturating_add_signed(-(self.lyric_offset_ms as i64));
                    out.push_str(&format!(
                        "[{:02}:{:02}.{:03}]{}\n",
                        t / 60000,
                        (t / 1000) % 60,
                        t % 1000,
                        line.text
                    ));
                    if self.show_translation {
                        if let Some(ref tr) = line.translation {
                            out.push_str(&format!(
                                "[{:02}:{:02}.{:03}]{}\n",
                                t / 60000,
                                (t / 1000) % 60,
                                t % 1000,
                                tr
                            ));
                        }
                    }
                }
                std::fs::write(target_path, out).map_err(|e| e.to_string())?;
                let msg = format!("已导出 LRC 歌词文件: {}", target_path);
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::ConvertTrackToWav { track_id } => {
                let action = lx_contract::DownloadAction::Convert { track_ids: vec![track_id.clone()], files: vec![], folder: String::new(), format: "wav".into(), delete_source: false };
                self.handle(&KernelCommand::Download { action }, gate)
            }
            KernelCommand::ToggleLike { track_id } => {
                if !gate.is_plugin_enabled("library.native-sqlite") {
                    return Err("原生 SQLite 曲库插件已停用".into());
                }
                if let Some(song) = self.shown_song(track_id) {
                    if let Some(ref p) = self.store_path {
                        let db = Store::open(p).map_err(|e| e.to_string())?;
                        if self.favorites_keys.contains(track_id) {
                            let taken = db.take(LOVE, Some(std::slice::from_ref(track_id))).map_err(|e| e.to_string())?;
                            self.cards.taken(&self.screens.now, "已取消喜欢", taken);
                            self.favorites_keys.remove(track_id);
                        } else {
                            db.add(LOVE, &[song]).map_err(|e| e.to_string())?;
                            self.favorites_keys.insert(track_id.clone());
                        }
                    }
                }
                Ok(None)
            }
            KernelCommand::ImportLocalPaths { paths, play } => {
                if !gate.is_plugin_enabled("library.local-folder") {
                    return Err("本地文件夹扫描插件已停用".into());
                }
                let mut audio_files = Vec::new();
                for p in paths {
                    collect_audio_files(Path::new(p), &mut audio_files);
                }
                // The file manager names the chosen songs in an order of its own.
                if *play {
                    audio_files.sort_by_cached_key(|p| in_order(&p.file_name().unwrap_or_default().to_string_lossy()));
                }
                let songs: Vec<Song> = audio_files.into_iter().map(media::tags).collect();
                let count = songs.len();
                if count == 0 {
                    return Err("未发现支持的音频文件 (mp3/flac/wav/m4a/ogg/aac)".into());
                }
                let path = self.store_path.as_ref().ok_or("原生曲库未就绪")?;
                let new = Store::open(path).and_then(|db| db.add_local(&songs)).map_err(|e| e.to_string())?;
                self.show_local()?;
                self.leave_catalog();
                self.refresh_favorites_cache();
                if *play {
                    // They play by themselves, not with everything else of this computer.
                    let view = Library::Songs(Arc::new(songs)).search("").map_err(|e| e.to_string())?;
                    self.chose(if count == 1 { PlayOrigin::Selection } else { PlayOrigin::Continuous });
                    let done = self.play_index(view, 0, "local:opened".into(), gate)?;
                    self.playback_title = "打开的文件".into();
                    return Ok(done);
                }
                let msg = match (new, count - new) {
                    (0, _) => "这些歌已经在本地音乐里了".to_owned(),
                    (new, 0) => format!("已添加 {new} 首本地歌曲"),
                    (new, old) => format!("已添加 {new} 首本地歌曲，{old} 首已经有了"),
                };
                self.status_message = Some(msg.clone());
                Ok(Some(msg))
            }
            KernelCommand::EnqueueDownload { track_id } => {
                let action = lx_contract::DownloadAction::Add { track_ids: vec![track_id.clone()], quality: String::new() };
                self.handle(&KernelCommand::Download { action }, gate)
            }
            KernelCommand::ControlDownload { task_id, action } => {
                use lx_contract::DownloadAction::*;
                let ids = vec![*task_id];
                let action = match action.as_str() {
                    "pause" => Pause { ids },
                    "resume" => Start { ids },
                    "cancel" => Remove { ids },
                    _ => return Err("不支持的下载控制动作".into()),
                };
                self.handle(&KernelCommand::Download { action }, gate)
            }
            KernelCommand::Download { action } => {
                let news = self.download(action, gate)?;
                if news.is_some() {
                    self.status_message = news.clone();
                }
                Ok(news)
            }
            KernelCommand::BrowseWebDav{url,user,pass}=>{
                if !gate.is_plugin_enabled("library.webdav-remote"){return Err("WebDAV 曲库插件已关闭".into());}
                let (url,user,pass)=(url.clone(),user.clone(),pass.clone());
                let tx=self.begin_track_request("正在读取 WebDAV 目录…".into());
                tx.run(move || {
                    match lx_runtime::dav::browse(&url,&user,&pass) {
                        Ok((access,songs))=>BgResult::DavFolder(access,songs),
                        Err(e)=>BgResult::Error(format!("打开 WebDAV 失败，{e}")),
                    }
                });
                Ok(None)
            }
            KernelCommand::WebDav{url,user,pass,upload}=>{
                if !gate.is_plugin_enabled("integration.webdav-sync"){return Err("同步与备份插件已停用".into());}
                if self.backup_pending{return Err("已有 WebDAV 请求正在执行".into());}
                let path=self.store_path.clone().ok_or("原生曲库未就绪")?;
                let work=backup::Work::WebDav{url:url.clone(),user:user.clone(),pass:pass.clone(),upload:*upload};
                let tx=self.bg_tx.clone();
                std::thread::Builder::new().name("lx-webdav".into()).spawn(move||{
                    let result=Store::open(&path).and_then(|db|work.run(&db)).map_err(|e|e.to_string());
                    let _=tx.send(BgResult::BackupDone(result));
                }).map_err(|e|e.to_string())?;
                self.backup_pending=true;
                self.status_message=Some("正在连接 WebDAV…".into());
                Ok(None)
            }
            KernelCommand::ExportBackup { target_path } => {
                if !gate.is_plugin_enabled("integration.webdav-sync") {
                    return Err("同步与备份插件已停用".into());
                }
                let Some(ref p) = self.store_path else {
                    return Err("原生曲库未就绪".into());
                };
                let db = Store::open(p).map_err(|e| e.to_string())?;
                backup::export_all(Path::new(target_path), &db).map_err(|e| e.to_string())?;
                self.status_message = Some(format!("已导出备份到 {}", target_path));
                Ok(Some(format!("已导出备份到 {}", target_path)))
            }
            KernelCommand::ImportBackup { source_path } => {
                if !gate.is_plugin_enabled("integration.webdav-sync") {
                    return Err("同步与备份插件已停用".into());
                }
                let Some(ref p) = self.store_path else {
                    return Err("原生曲库未就绪".into());
                };
                let db = Store::open(p).map_err(|e| e.to_string())?;
                let (lists, tracks) = backup::import_file(&db, Path::new(source_path))
                    .map_err(|e| e.to_string())?;
                self.refresh_favorites_cache();
                self.status_message =
                    Some(format!("已导入备份：{} 个歌单，{} 首歌曲", lists, tracks));
                Ok(Some(format!("已导入备份：{} 个歌单，{} 首歌曲", lists, tracks)))
            }
            _ => Ok(None),
        }
    }

    fn config(&self, plugin: &str) -> serde_json::Value {
        self.config_of(plugin)
    }
    fn usual_config(&self, plugin: &str) -> serde_json::Value {
        config::usual(plugin)
    }
    fn config_help(&self, plugin: &str) -> serde_json::Value {
        config::help(plugin)
    }
    fn configure(&mut self, plugin: &str, changes: &serde_json::Map<String, serde_json::Value>, gate: &dyn PluginGate) -> Result<(), String> {
        self.set_config(plugin, changes, gate)
    }

    fn shutdown(&mut self) {
        if let Some(settings) = self.desktop.unsaved() {
            self.save_pref(desktop::PREF, &settings);
        }
        if let Some(settings) = self.sound.unsaved() {
            self.save_pref(sound::PREF, &settings);
        }
        self.remember(true);
        self.record.close();
        let _ = self.player_tx.send(PlayerCmd::Stop);
        self.folia.close();
        self.recognition.close();
        self.devices.close();
        lx_runtime::mpv::install::stop();
        self.accounts.close();
        self.sources.close();
        self.effects.close();
        self.sing.voice.close();
    }

    fn market_fetch(&mut self, want: lx_contract::MarketWant) -> Result<(), String> {
        market::start(want)
    }
    fn market_give_up(&mut self) {
        market::give_up();
    }
    fn market_arrived(&mut self) -> Vec<lx_contract::MarketArrival> {
        market::arrived()
    }
    fn unpack(&self, raw: &[u8]) -> Result<Vec<lx_contract::PackageFile>, String> {
        market::unpack(raw).map_err(|e| e.to_string())
    }
    fn pack(&self, files: &[lx_contract::PackageFile]) -> Result<Vec<u8>, String> {
        market::pack(files).map_err(|e| e.to_string())
    }
    fn take_engine(&mut self) -> Option<String> {
        self.mpv.take_engine()
    }
    fn wants_plugins(&mut self) -> bool {
        self.devices.wants_plugins()
    }
    fn share_plugins(&mut self, all: Vec<lx_contract::SharedPlugin>) {
        self.devices.share_plugins(all);
    }
    fn take_plugins(&mut self) -> Vec<lx_contract::FetchedPlugin> {
        self.devices.take_plugins()
    }
    fn wants_settings(&mut self) -> bool {
        self.devices.wants_settings()
    }
    fn settings(&mut self, now: &KernelSnapshot) -> Option<Moved> {
        self.devices.settings(now)
    }
    fn take_sources(&mut self) -> Vec<lx_contract::FetchedSource> {
        let (mut all, trouble) = self.sources.arrived();
        if trouble.is_some() {
            self.status_message = trouble;
        }
        all.extend(self.devices.take_sources());
        all.append(&mut self.moved_scripts);
        all
    }

    fn asset(&self, name: &str) -> Option<&'static [u8]> {
        crate::themes::picture(name)
    }
    fn picture(&self, raw: &[u8]) -> Option<Vec<u8>> {
        media::picture_file(raw)
    }
    fn frames(&self, raw: &[u8]) -> Option<&'static str> {
        media::frames(raw)
    }
    fn original_dir(&self) -> String {
        self.original.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
    }
    fn moving(&mut self, action: &MovingAction, now: &KernelSnapshot) -> Result<Moved, String> {
        let on = |id: &str| now.plugins.iter().any(|p| p.manifest.id == id && p.enabled);
        let store = |own: &Self| Store::open(own.store_path.as_deref().ok_or("原生曲库未就绪")?).map_err(|e| e.to_string());
        match action {
            MovingAction::SaveSettings { path } => {
                backup::save_json(Path::new(path), &moving::own(now)).map_err(|e| e.to_string())?;
                Ok(Moved { commands: vec![], text: format!("已保存设置到 {path}") })
            }
            MovingAction::File { path } => {
                if !on("integration.webdav-sync") {
                    return Err("同步与备份插件已停用".into());
                }
                let doc = backup::read_file(Path::new(path)).map_err(|e| e.to_string())?;
                let settings = moving::from_file(&doc, now);
                let only = settings.is_some() && !matches!(doc["type"].as_str(), Some("allData" | "allData_v2"));
                let mut news = vec![];
                if !only {
                    let (lists, songs) = backup::import_file(&store(self)?, Path::new(path)).map_err(|e| e.to_string())?;
                    self.refresh_favorites_cache();
                    news.push(format!("{lists} 个歌单，{songs} 首歌曲"));
                }
                if settings.is_some() {
                    news.push("设置".into());
                }
                Ok(Moved { commands: settings.unwrap_or_default(), text: format!("已导入{}", news.join("和")) })
            }
            MovingAction::Original { folder, parts } => {
                if !on(ORIGINAL) {
                    return Err("读取原版数据的插件已停用，请在插件中心启用".into());
                }
                if let Some(bad) = parts.iter().find(|p| !lx_contract::PARTS.iter().any(|(id, _)| id == p)) {
                    return Err(format!("没有「{bad}」这一项"));
                }
                let dir = moving::folder(folder)?;
                let all = |part: &str| parts.is_empty() || parts.iter().any(|p| p == part);
                let (mut commands, mut news, mut bad) = (vec![], vec![], vec![]);
                let db = store(self)?;
                if dir.join("lx.data.db").is_file() {
                    if all("lists") {
                        match original::lists(&dir, &db) {
                            Ok(n) => {
                                self.refresh_favorites_cache();
                                let left = if n.skipped > 0 { format!("（{} 首无法读取）", n.skipped) } else { String::new() };
                                news.push(format!("{} 个歌单中的 {} 首新歌曲{left}", n.lists, n.songs));
                            }
                            Err(e) => bad.push(format!("歌单（{e}）")),
                        }
                    }
                    if all("dislikes") && on("library.dislike-list") {
                        match original::dislikes(&dir) {
                            Ok(rules) => {
                                let mut merged = Rules::parse(&now.dislike_rules);
                                let before = merged.len();
                                Rules::parse(&rules).iter().for_each(|r| {
                                    let (name, singer) = r.split_once('@').unwrap_or((r, ""));
                                    merged.add(name, singer);
                                });
                                if merged.len() > before {
                                    news.push(format!("{} 条不喜欢规则", merged.len() - before));
                                    commands.push(KernelCommand::SetDislikeRules { rules: merged.text() });
                                }
                            }
                            Err(e) => bad.push(format!("不喜欢的歌曲（{e}）")),
                        }
                    }
                    if all("lyrics") {
                        match original::lyrics(&dir, &db) {
                            Ok(0) => {}
                            Ok(n) => news.push(format!("{n} 首歌的歌词")),
                            Err(e) => bad.push(format!("歌词（{e}）")),
                        }
                    }
                }
                if all("sources") {
                    let scripts = original::scripts(&dir);
                    if !scripts.is_empty() {
                        news.push(format!("{} 个音源", scripts.len()));
                    }
                    self.moved_scripts.extend(scripts.into_iter().map(|(name, text)| lx_contract::FetchedSource { name, text, ..Default::default() }));
                }
                // Before the settings, which say what is to sound in the end.
                if all("effects") {
                    let (more, n) = moving::effects(&original::file(&dir, "sound_effect"), now);
                    commands.extend(more);
                    if n > 0 {
                        news.push(format!("{n} 个音效预设"));
                    }
                }
                if all("settings") {
                    let more = moving::from_original(&original::settings(&dir), now, true);
                    if !more.is_empty() {
                        news.push("设置".into());
                    }
                    commands.extend(more);
                }
                if all("hotkeys") {
                    let more = moving::hotkeys(&original::file(&dir, "hot_key"));
                    if !more.is_empty() {
                        news.push("快捷键".into());
                    }
                    commands.extend(more);
                }
                let mut text = if news.is_empty() { "原版中没有需要导入的内容".into() } else { format!("已从原版导入：{}", news.join("、")) };
                if !bad.is_empty() {
                    text = format!("{text}。没有读出{}", bad.join("、"));
                }
                Ok(Moved { commands, text })
            }
        }
    }
    fn open_api(&self) -> Option<(u16, bool)> {
        self.options.api_on.then_some((self.options.api_port, self.options.api_lan))
    }
    fn microphone(&self) -> Option<u8> {
        lx_runtime::recognize::level().map(|v| (v * 100.) as u8)
    }
    fn spectrum(&self) -> Option<Vec<u8>> {
        let elsewhere = self.engine_config.as_ref().is_some_and(|c| c.0 != "audio.rust-native");
        (!elsewhere).then(|| lx_runtime::sound::bars().iter().map(|v| (v * 100.) as u8).collect())
    }
    fn queue(&self, first: Option<usize>, count: usize, gate: &dyn PluginGate) -> lx_contract::PlayQueueDto {
        self.show_queue(first, count, gate)
    }
    fn find_in_queue(&self, words: &str, count: usize, gate: &dyn PluginGate) -> lx_contract::PlayQueueDto {
        self.find_queued(words, count, gate)
    }
    fn sound(&self, sound: u64) -> Option<lx_contract::OpenSound> {
        let open = lx_runtime::browser::find(sound)?;
        Some(Box::new(move || {
            let song = open().map_err(|e| e.to_string())?;
            Ok(lx_contract::SoundFile { bytes: Box::new(song.bytes), length: song.length, mime: song.mime })
        }))
    }
    fn code_reader(&self) -> Option<fn(&[u8]) -> Result<Option<String>, String>> {
        Some(|picture| lx_runtime::qr::read(picture).map_err(|e| format!("无法读取图片：{e}")))
    }
    fn find_covers(&self) -> Option<fn(&[String]) -> Vec<String>> {
        Some(lx_runtime::covers::find)
    }
    fn soft_picture(&self) -> Option<fn(&[u8], u32) -> Option<Vec<u8>>> {
        Some(|raw, blur| lx_runtime::media::jpeg(lx_runtime::media::soften(&lx_runtime::media::window_picture(raw)?, blur)))
    }
    fn song_picture(&self) -> Option<fn(&str) -> Option<Vec<u8>>> {
        Some(lx_runtime::media::song_picture)
    }
    fn tones(&self) -> Option<fn(&str) -> Option<[String; 2]>> {
        Some(tones)
    }
    fn fonts(&self) -> Option<fn() -> Vec<lx_contract::FontDto>> {
        Some(|| {
            let all = lx_runtime::fonts::installed().into_iter().filter(|f| lx_contract::is_font_name(&f.family));
            let mut all: Vec<_> = all.map(|f| {
                let name = lx_contract::names_in(&f.names).map(|n| n.name).filter(|n| !n.is_ascii()).unwrap_or(f.name);
                lx_contract::FontDto { family: f.family, name, chinese: f.chinese, plugin: String::new(), variable: false }
            }).collect();
            all.sort_by_key(|f| (!f.chinese, f.name.is_ascii(), f.name.to_lowercase()));
            all
        })
    }
    fn font_file(&self, path: &Path, on: bool) {
        lx_runtime::fonts::file(path, on);
    }
    fn episode(&self, url: &str, always: bool) -> Option<lx_contract::OpenEpisode> {
        let url = url.to_owned();
        Some(Box::new(move || {
            let film = lx_runtime::film::relabel::open(&url, always).map_err(|e| e.to_string())?;
            Ok(film.map(|f| lx_contract::SoundFile { length: f.length(), bytes: Box::new(f), mime: "video/mp4" }))
        }))
    }
    fn film(&self, song: &str) -> Option<lx_contract::OpenSound> {
        let song = self.current_song.clone().filter(|s| s.key() == song && self.video.shows())?;
        let wanted = self.video.wanted().to_owned();
        Some(Box::new(move || {
            let film = lx_runtime::video::film(&song, &wanted).map_err(|e| e.to_string())?;
            Ok(lx_contract::SoundFile { bytes: Box::new(film.bytes), length: film.length, mime: film.mime })
        }))
    }
}

/// Two songs of its own came with the player once. Takes them and their files away. Their keys.
fn drop_samples(store: &Path, db: &Store) -> Vec<String> {
    let Some(dir) = store.parent().map(|d| d.join("Samples")).filter(|d| d.is_dir()) else { return vec![] };
    let mut keys = Vec::new();
    for file in ["morning-piano-demo.wav", "midnight-synth-demo.wav"].map(|f| dir.join(f)) {
        let _ = std::fs::remove_file(&file);
        let [name, artist, album, length] = Default::default();
        keys.push(Song { name, artist, album, length, source: SongSource::File(file) }.key());
    }
    // Only if nothing else lies there.
    let _ = std::fs::remove_dir(dir);
    for list in db.lists().unwrap_or_default() {
        let _ = db.remove_keys(&list.id, &keys);
    }
    keys
}

fn collect_audio_files(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
            let e = ext.to_ascii_lowercase();
            if lx_contract::SONG_FILES.contains(&e.as_str()) || lx_runtime::video::is_video(path) {
                out.push(path.to_path_buf());
            }
        }
    } else if path.is_dir() {
        if let Ok(rd) = std::fs::read_dir(path) {
            // Only Windows gives them in an order of its own.
            let mut all: Vec<_> = rd.flatten().filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink())).map(|e| (in_order(&e.file_name().to_string_lossy()), e.path())).collect();
            all.sort();
            all.iter().for_each(|(_, path)| collect_audio_files(path, out));
        }
    }
}
/// For sorting names as people do: `2` comes before `10`, and capitals do not count.
fn in_order(name: &str) -> Vec<(u64, String)> {
    let mut parts = vec![(0u64, String::new())];
    let mut digits = false;
    for c in name.chars() {
        if let Some(d) = c.to_digit(10) {
            if !digits {
                parts.push((0, String::new()));
            }
            if let Some(last) = parts.last_mut() {
                last.0 = last.0.saturating_mul(10).saturating_add(d.into());
            }
        } else if let Some(last) = parts.last_mut() {
            last.1.extend(c.to_lowercase());
        }
        digits = c.is_ascii_digit();
    }
    parts
}

fn text(v: &serde_json::Value) -> String {
    v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_owned)
}

fn apply_lx_source_pref(source_id: &str) {
    let stem = match source_id {
        "" | "auto" => "auto",
        "public" => "public",
        other => other.strip_prefix("user.source.").unwrap_or(other),
    };
    lx_runtime::lx_source::set_preferred_script_stem(stem);
}

fn parse_duration_sec(length: &str) -> u32 {
    let mut parts = length.trim().split(':');
    let a = parts.next().and_then(|s| s.parse::<u32>().ok());
    let b = parts.next().and_then(|s| s.parse::<u32>().ok());
    match (a, b) {
        (Some(m), Some(s)) => m * 60 + s,
        _ => 0,
    }
}

#[test]
fn songs_of_a_folder_come_by_name() {
    let mut names = ["10 - a.mp3", "b2.mp3", "2 - z.mp3", "B1.mp3", "01 - c.mp3", "b10.mp3", "第二首.mp3", "第一首.mp3"];
    names.sort_by_key(|n| in_order(n));
    assert_eq!(names, ["01 - c.mp3", "2 - z.mp3", "10 - a.mp3", "B1.mp3", "b2.mp3", "b10.mp3", "第一首.mp3", "第二首.mp3"]);
}
/// What the sleep timer has left, in seconds. 0: the time is up, and the music stops after this song.
fn sleep_left(deadline: Option<Instant>, last_one: bool, now: Instant) -> Option<u32> {
    if last_one {
        return Some(0);
    }
    deadline.map(|end| (end.saturating_duration_since(now).as_secs() as u32).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Until the last song is over there must be something to turn off (it could not be, in the browser).
    #[test]
    fn sleep_timer_shows_until_the_last_song_ends() {
        let now = Instant::now();
        assert_eq!(sleep_left(None, false, now), None);
        assert_eq!(sleep_left(Some(now + Duration::from_secs(90)), false, now), Some(90));
        assert_eq!(sleep_left(Some(now), false, now), Some(1));
        assert_eq!(sleep_left(None, true, now), Some(0));
    }

    #[test]
    fn only_latest_catalog_request_can_publish() {
        let mut request = CatalogRequest::default();
        let slow = request.begin();
        let latest = request.begin();
        assert!(slow.send(BgResult::Error("stale".into())).is_err());
        assert!(request.poll().is_none());
        assert!(latest.send(BgResult::Error("current".into())).is_ok());
        assert!(matches!(request.poll(), Some(BgResult::Error(m)) if m == "current"));
        assert!(!request.waiting());
    }

    /// `cargo test --release -p lx-plugins-official snapshot_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn snapshot_cost() {
        let dir = std::env::temp_dir().join(format!("lx-cost-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        std::env::set_var("LX_NATIVE_DATA_DIR", &dir);
        std::env::set_var("APPDATA", &dir);
        let mut runtime = OfficialRuntime::new();
        let song = |n: usize| Song::from_info(serde_json::json!({"id": format!("wy_{n}"), "source": "wy", "name": format!("歌曲 {n}"), "singer": "歌手", "interval": "03:20",
            "meta": {"songId": n, "albumName": "专辑", "picUrl": "https://example.com/a.jpg", "_qualitys": {"flac": {}}}})).unwrap();
        *runtime.current_songs = (0..5000).map(song).collect();
        let mut kernel = lx_kernel::Kernel::new(dir.join("plugins"));
        kernel.mount_bundle(&crate::OfficialPresetBundle);
        kernel.mount_runtime(Box::new(runtime));
        kernel.bootstrap();
        // A window that finds a change every time draws without end.
        let look = |k: &mut lx_kernel::Kernel| lx_contract::memo::Look::of(&k.snapshot(""));
        let (first, second) = (look(&mut kernel), look(&mut kernel));
        assert_eq!(second.changes(&first), Vec::<String>::new());
        assert!(first == second);
        for _ in 0..3 {
            let start = Instant::now();
            let n = 50;
            for _ in 0..n {
                assert_eq!(kernel.snapshot("").tracks.len(), 5000);
            }
            let each = start.elapsed() / n;
            let start = Instant::now();
            for _ in 0..n {
                kernel.poll_runtime();
            }
            println!("snapshot {each:?}, poll {:?}", start.elapsed() / n);
        }
        drop(kernel);
        let _ = std::fs::remove_dir_all(dir);
    }
}
