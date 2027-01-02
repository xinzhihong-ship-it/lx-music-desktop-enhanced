//! The player inside an app for phones, tablets and cars. The app starts it with `start`, shows its page
//! in a web view, tells the system what `state` says and passes on what somebody presses with `act`.
//! `android.rs` and `ios.rs` offer the same to Java and Swift.
use lx_contract::{lang, KernelCommand, KernelSnapshot};
use lx_kernel::Kernel;
use lx_plugins_official::{OfficialPresetBundle, OfficialRuntime};
use lx_runtime::store::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;
#[path = "../../lx-harness/src/journal.rs"]
mod journal;

/// The page knows by its beginning what the app can do.
const LABEL: &str = if cfg!(target_os = "android") { "Android App + Web" } else { "iOS App + Web" };
/// The system counts the place in the song on by itself. More than this beside it, and it is told again.
const DRIFT: u64 = 1500;

struct Phone {
    kernel: Arc<Mutex<Kernel>>,
    url: String,
}
static PHONE: OnceLock<Phone> = OnceLock::new();
/// What the page asked the app to do, see `/api/window`.
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Grows with everything that may change what `state` says.
static TURN: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn turn() {
    *hold(&TURN.0) += 1;
    TURN.1.notify_all();
}

/// Folders of the app and of the user.
pub struct Places<'a> {
    /// What the app keeps for itself, and what may be deleted at any time.
    pub data: &'a Path,
    pub cache: &'a Path,
    /// Where the user has files, and where downloads go.
    pub home: &'a Path,
    pub music: &'a Path,
}

/// The address of the page. Another program of the phone does not know its token.
pub fn start(places: &Places) -> Result<String, String> {
    static ONCE: Mutex<()> = Mutex::new(());
    let _one = hold(&ONCE);
    if let Some(phone) = PHONE.get() {
        return Ok(phone.url.clone());
    }
    for (key, folder) in [("HOME", places.home), ("XDG_CONFIG_HOME", places.data), ("TMPDIR", places.cache), ("LX_MUSIC_DIR", places.music)] {
        std::env::set_var(key, folder);
    }
    follow(places);
    let token = lx_runtime::process::uuid().map_err(|e| e.to_string())?;
    std::env::set_var("LX_WEB_TOKEN", &token);
    journal::catch_panics();
    let mut kernel = Kernel::new(places.data.join("lx-native").join("plugins"));
    kernel.mount_bundle(&OfficialPresetBundle);
    kernel.mount_runtime(Box::new(OfficialRuntime::new()));
    kernel.bootstrap();
    let kernel = Arc::new(Mutex::new(kernel));
    // Playback goes on while the page is away.
    std::thread::spawn({
        let kernel = kernel.clone();
        move || {
            let mut seen = 0;
            loop {
                lx_runtime::pulse::wait(&mut seen, Duration::from_secs(1));
                hold(&kernel).poll_runtime();
                turn();
            }
        }
    });
    lx_shell_web::window_does(|what| {
        hold(&ASKED).push(what.into());
        turn();
        true
    });
    let web = lx_shell_web::spawn_web_shell(kernel.clone(), "127.0.0.1:0", LABEL.into())?;
    lx_shell_web::spawn_open_api(kernel.clone(), "Open API".into());
    journal::note(&format!("启动 {}（{LABEL}）", env!("CARGO_PKG_VERSION")));
    let url = format!("{}/?token={token}", web.url);
    let _ = PHONE.set(Phone { kernel, url: url.clone() });
    Ok(url)
}

/// Every update of an app on an iPhone gives its folders a new name.
fn follow(places: &Places) {
    let (note, now) = (places.data.join("place.txt"), places.home.to_string_lossy());
    let old = std::fs::read_to_string(&note).unwrap_or_default();
    if old == now {
        return;
    }
    let done = if old.is_empty() { Ok(()) } else { lx_runtime::store::path().and_then(|p| Store::open(&p)?.relocate(&old, &now)) };
    if done.is_ok() {
        let _ = std::fs::write(note, now.as_bytes());
    }
}

fn phone() -> Result<&'static Phone, String> {
    PHONE.get().ok_or_else(|| "播放器还没有启动".into())
}
/// Does what a command of the page would do.
pub fn act(command: &str) -> Result<String, String> {
    let command: KernelCommand = serde_json::from_str(command).map_err(|e| e.to_string())?;
    let done = hold(&phone()?.kernel).execute(command);
    turn();
    done
}
/// Play or stop, whatever it does now. Keys of a headset and of the system mean one of both.
pub fn sound(on: bool) -> Result<String, String> {
    let mut kernel = hold(&phone()?.kernel);
    let now = kernel.snapshot(LABEL).playback;
    let done = if (now.playing || now.loading) == on { Ok(String::new()) } else { kernel.execute(KernelCommand::TogglePlay) };
    drop(kernel);
    turn();
    done
}
/// Keeps the place in the song before the system ends the app.
pub fn stop() {
    if let Some(phone) = PHONE.get() {
        hold(&phone.kernel).shutdown();
        journal::note("退出");
    }
}
/// The folders of the phone that the page offers, with the names the user knows.
pub fn folders(all: Vec<(String, PathBuf)>) {
    lx_shell_web::offer_folders(all);
}

/// What was said last, and when.
struct Told {
    all: Value,
    at: u64,
    when: Instant,
}
static TOLD: Mutex<Option<Told>> = Mutex::new(None);

/// What the app shows and tells the system, once it is another than before. `None` after `limit`.
/// With `fresh` it says everything at once.
pub fn state(limit: Duration, fresh: bool) -> Option<Value> {
    let end = Instant::now() + limit;
    if fresh {
        *hold(&TOLD) = None;
    }
    let mut seen = 0;
    loop {
        let phone = PHONE.get()?;
        let snap = hold(&phone.kernel).snapshot(LABEL);
        let (all, until) = said(&snap);
        let asked = std::mem::take(&mut *hold(&ASKED));
        let now = Instant::now();
        let mut told = hold(&TOLD);
        let at = snap.playback.position_ms;
        let moved = told.as_ref().is_none_or(|t| {
            let on = if all["playing"] == true { t.when.elapsed().as_millis() as u64 * u64::from(snap.playback.speed_percent) / 100 } else { 0 };
            (t.at + on).abs_diff(at) > DRIFT
        });
        if moved || !asked.is_empty() || told.as_ref().is_some_and(|t| t.all != all) {
            *told = Some(Told { all: all.clone(), at, when: now });
            let mut all = all;
            all["at"] = at.into();
            all["asked"] = asked.into();
            return Some(all);
        }
        drop(told);
        if now >= end {
            return None;
        }
        // The next line of the lyrics is due before anybody wakes this.
        let rest = until.map_or(end - now, |ms| (end - now).min(Duration::from_millis(ms.max(20))));
        let count = hold(&TURN.0);
        let count = TURN.1.wait_timeout_while(count, rest, |n| *n == seen).unwrap_or_else(|e| e.into_inner()).0;
        seen = *count;
    }
}
/// Everything but the place in the song, and how long until the next line is sung.
fn said(snap: &KernelSnapshot) -> (Value, Option<u64>) {
    let (p, o) = (&snap.playback, &snap.options);
    let running = p.playing && !p.loading;
    let song = p.current_track.as_ref();
    let shown = p.desktop_lyrics_open && snap.system == "android" && snap.plugins.iter().any(|x| x.enabled && x.manifest.id == "lyrics.desktop-overlay");
    // Nobody looks at the lines otherwise, and the phone sleeps longer.
    let wanted = song.is_some() && (shown || o.title_lyric);
    let at = p.position_ms.saturating_add_signed(i64::from(p.lyric_offset_ms));
    let next = snap.lyrics_lines.partition_point(|l| l.time_ms <= at);
    let line = wanted.then(|| snap.lyrics_lines.get(next.checked_sub(1)?)).flatten();
    let following = snap.lyrics_lines.get(next).filter(|_| wanted);
    let until = following.filter(|_| running).map(|l| (l.time_ms - at) * 100 / u64::from(p.speed_percent.max(1)) + 5);
    let translated = |l: &lx_contract::LyricLineDto| if p.show_translation { l.translation.clone() } else { None };
    let d = &snap.desktop_lyric;
    let all = json!({
        "song": song.map(|t| json!({ "id": t.id, "title": t.title, "artist": t.artist, "album": t.album, "liked": t.liked })),
        "playing": p.playing,
        "loading": p.loading,
        // The sound comes out of this phone.
        "here": p.browser.is_none(),
        "length": u64::from(p.duration_sec) * 1000,
        "speed": p.speed_percent,
        "mode": p.active_mode_idx,
        "art": snap.artwork.as_ref().map_or(0, |a| Arc::as_ptr(a) as *const u8 as usize),
        "line": line.map(|l| &l.text),
        "second": line.and_then(translated).or_else(|| following.filter(|_| d.mode != "single").map(|l| l.text.clone())),
        "float": shown.then(|| json!({
            "size": d.size, "color": d.color, "played": if d.played.is_empty() { &snap.theme.accent } else { &d.played },
            // Start and length of each word, and where it stands in the line as Java and Swift count letters.
            "words": line.filter(|_| d.words).map(|l| {
                let place = |byte: usize| l.text.get(..byte).unwrap_or(&l.text).encode_utf16().count();
                l.words.iter().map(|w| (l.time_ms + w.start, w.duration, place(w.from), place(w.to))).collect::<Vec<_>>()
            }),
            "shift": p.lyric_offset_ms,
            "shadow": d.shadow, "opacity": d.opacity, "align": d.align, "locked": d.locked, "single": d.mode == "single", "fade": d.pause_fade, "hide": d.pause_hide,
        })),
        "dark": snap.theme.dark,
        "color": snap.theme.bg_canvas,
        "card": o.media_card,
        "title_lyric": o.title_lyric,
        "boot": o.boot,
        "car": if snap.plugins.iter().any(|x| x.enabled && x.manifest.id == "integration.car") { o.car.as_str() } else { "off" },
        "unplug": o.stop_on_unplug,
        // The microphone is in use, or is about to be.
        "mic": snap.record.on && snap.record.settings.what != "music" || snap.record.testing || snap.recognition.stage == "listening",
        "language": snap.language.base,
        "lists": snap.playlists.iter().map(|l| l.count).sum::<usize>() + snap.playlists.len(),
    });
    (all, until)
}
/// Texts of the app in the language of the interface. `locale` is that of the phone.
pub fn say(locale: &str, texts: &[&str]) -> Vec<String> {
    let dto = PHONE.get().map(|p| hold(&p.kernel).snapshot(LABEL).language).unwrap_or_default();
    let base = if dto.base.is_empty() || dto.base == "auto" { lang::nearest(locale) } else { &dto.base };
    let words = lang::Language::open(base, &dto.strings);
    texts.iter().map(|t| words.as_ref().and_then(|w| w.say(t)).map_or_else(|| (*t).to_owned(), |s| s.to_string())).collect()
}
/// The cover of the playing song: width, height and its points as red, green, blue and full cover.
pub fn cover() -> Option<(u32, u32, Vec<u8>)> {
    let art = hold(&PHONE.get()?.kernel).snapshot(LABEL).artwork?;
    let points = art.bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    Some((art.width, art.height, points))
}

/// Lists and songs for the screen of a car: `[{id, title, sub, songs}]`. `songs` is there for lists.
pub fn browse(id: &str) -> Vec<Value> {
    let Some(phone) = PHONE.get() else { return vec![] };
    match id {
        "" => {
            let snap = hold(&phone.kernel).snapshot(LABEL);
            snap.playlists.iter().filter(|l| l.count > 0).map(|l| json!({ "id": l.id, "title": l.name, "songs": l.count })).collect()
        }
        list => {
            let read = || Store::open(&lx_runtime::store::path()?)?.entries(list.strip_prefix("native:").unwrap_or_default());
            let songs = read().unwrap_or_default().into_iter().map(|(_, s, _)| s);
            // More than a car can show at once makes the system refuse all of them.
            songs.take(500).map(|s| json!({ "id": format!("{list}\n{}", s.key()), "title": s.name, "sub": s.artist })).collect()
        }
    }
}
/// Plays a song that `browse` named, or a list from its beginning.
pub fn play(id: &str) -> Result<String, String> {
    let (list, song) = id.split_once('\n').unwrap_or((id, ""));
    let mut kernel = hold(&phone()?.kernel);
    let done = kernel.execute(KernelCommand::OpenPlaylist { playlist_id: list.into() }).and_then(|_| {
        kernel.execute(if song.is_empty() { KernelCommand::PlayAll { shuffle: false, list_id: String::new() } } else { KernelCommand::PlayTrack { track_id: song.into() } })
    });
    drop(kernel);
    turn();
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All in one: the player of a process starts once.
    #[test]
    fn an_app_starts_it_and_hears_what_changes() {
        let root = std::env::temp_dir().join(format!("lx-mobile-{}", std::process::id()));
        let [data, cache, home, music] = ["data", "cache", "home", "home/Music"].map(|n| root.join(n));
        for folder in [&data, &cache, &music] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::env::set_var("LX_NATIVE_DATA_DIR", data.join("lx-native"));
        assert!(act(r#"{"cmd":"toggle-play"}"#).is_err() && state(Duration::ZERO, true).is_none());
        let places = Places { data: &data, cache: &cache, home: &home, music: &music };
        let url = start(&places).unwrap();
        assert!(url.contains("/?token=") && start(&places).unwrap() == url);

        let first = state(Duration::ZERO, true).unwrap();
        assert!(first["song"].is_null() && first["car"] == "auto" && first["playing"] == false && first["asked"] == json!([]), "{first}");
        assert!(state(Duration::from_millis(300), false).is_none(), "nothing happened");
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(200));
            act(r#"{"cmd":"options","action":{"op":"set","settings":{"boot":true,"car":"on"}}}"#).unwrap();
        });
        let next = state(Duration::from_secs(5), false).unwrap();
        assert!(next["boot"] == true && next["car"] == "on");

        act(r#"{"cmd":"create-playlist","name":"路上听"}"#).unwrap();
        assert!(browse("").iter().all(|l| l["title"] != "路上听"), "empty lists are of no use in a car");
        assert!(browse("nothing like it").is_empty());
        let mut wav = b"RIFF\x24\x7d\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\0\x7d\0\0".to_vec();
        wav.resize(44 + 32000, 0);
        for name in ["甲 - 第一首.wav", "乙 - 第二首.wav"] {
            std::fs::write(music.join(name), &wav).unwrap();
        }
        act(&json!({ "cmd": "import-local-paths", "paths": [music] }).to_string()).unwrap();
        // Import opens local music without populating the trial list or any other playlist.
        let snap = hold(&phone().unwrap().kernel).snapshot(LABEL);
        assert_eq!(snap.active_playlist_id, "local:all");
        assert_eq!((snap.local_songs, snap.tracks.len()), (2, 2));
        assert!(snap.playlists.iter().all(|l| l.count == 0));
        assert!(browse("").is_empty());

        let list = snap.playlists.iter().find(|l| l.name == "路上听").unwrap();
        assert!(list.id.starts_with("native:"));
        act(&json!({"cmd":"lists","action":{"op":"add","list_id":list.id}}).to_string()).unwrap();
        assert_eq!(browse(""), vec![json!({"id":list.id,"title":"路上听","songs":2})]);
        let songs = browse(&list.id);
        assert_eq!(songs.len(), 2);
        act(r#"{"cmd":"set-volume","volume":0}"#).unwrap();
        // A computer without a sound device cannot play it, but it is chosen.
        act(r#"{"cmd":"set-auto-skip-on-error","enabled":false}"#).unwrap();
        let _ = play(songs[1]["id"].as_str().unwrap());
        assert_eq!(state(Duration::ZERO, true).unwrap()["song"]["title"], songs[1]["title"]);
        let _ = act(r#"{"cmd":"toggle-play"}"#);
        assert!(play("love\nid:nothing").is_err());
        act(r#"{"cmd":"activate-plugin","plugin_id":"language.en-us"}"#).unwrap();
        assert_eq!(say("en-US", &["播放", "没有这样的话"]), ["Play", "没有这样的话"]);
        stop();

        let store = Store::open(&lx_runtime::store::path().unwrap()).unwrap();
        store.set("relocated", &format!("{{\"folder\":\"{}/a\"}}", home.display())).unwrap();
        store.relocate(&home.to_string_lossy(), "/new/home").unwrap();
        assert_eq!(store.get("relocated").unwrap(), "{\"folder\":\"/new/home/a\"}");
        drop(store);
        let _ = std::fs::remove_dir_all(root);
    }
}
