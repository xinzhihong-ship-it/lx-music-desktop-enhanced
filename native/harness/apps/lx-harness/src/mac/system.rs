//! What macOS shows of the player: the card in the Control Centre with the media keys, the icon in the menu
//! bar with the sung line, progress in the Dock, and shortcuts that work in every program.
use super::above::{act_now, later, options, pooled};
use super::*;
use lx_contract::{Artwork, KernelSnapshot};
use lx_shell_web::Done;
use std::cell::RefCell;
use std::sync::atomic::AtomicBool;

#[derive(Default)]
struct System {
    card: Card,
    bar: Option<Bar>,
    /// Hundredths, or none without a bar.
    dock: Option<u8>,
    keys: Vec<Key>,
    links: bool,
}
thread_local!(static ALL: RefCell<System> = RefCell::default());
static PLAYING: AtomicBool = AtomicBool::new(false);
static LOVED: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);
static LINE: AtomicBool = AtomicBool::new(false);

/// Whether the state is wanted more often than usual.
pub fn hurry() -> bool {
    LINE.load(Ordering::Relaxed) && PLAYING.load(Ordering::Relaxed)
}
/// The mark of an entry in a menu, if it has one.
pub unsafe fn mark(action: Sel) -> Option<bool> {
    [("lxLove:", &LOVED), ("lxLock:", &LOCKED), ("lxLine:", &LINE)].iter().find(|(name, _)| action == sel(name)).map(|(_, on)| on.load(Ordering::Relaxed))
}
pub unsafe extern "C" fn love(_: Id, _: Sel, _: Id) {
    press(if LOVED.load(Ordering::Relaxed) { "unlove" } else { "love" });
}
pub unsafe extern "C" fn lock(_: Id, _: Sel, _: Id) {
    press("lyric-lock");
}
pub unsafe extern "C" fn line(_: Id, _: Sel, _: Id) {
    act_now(options(serde_json::json!({ "menu_lyric": !LINE.load(Ordering::Relaxed) })));
}

/// What plays, in one line.
fn song(snap: &KernelSnapshot) -> String {
    let artist = |t: &lx_contract::Track| if t.artist == "未知歌手" { String::new() } else { t.artist.clone() };
    snap.playback.current_track.as_ref().map_or_else(|| "LX Music".to_owned(), |t| [t.title.clone(), artist(t)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" - "))
}
pub unsafe fn follow(snap: &KernelSnapshot, when: Instant) {
    let now = &snap.playback;
    let on = |id: &str| snap.plugins.iter().any(|p| p.enabled && p.manifest.id == id);
    PLAYING.store(now.playing, Ordering::Relaxed);
    LOVED.store(now.current_track.as_ref().is_some_and(|t| t.liked), Ordering::Relaxed);
    LOCKED.store(snap.desktop_lyric.locked, Ordering::Relaxed);
    LINE.store(snap.options.menu_lyric, Ordering::Relaxed);
    let since = if now.playing && !now.loading { when.elapsed().as_millis() as u64 * u64::from(now.speed_percent) / 100 } else { 0 };
    let at = now.position_ms + since;
    if !WINDOW.is_null() {
        thread_local! {static SHOWN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };}
        let name = song(snap);
        if SHOWN.with_borrow(|old| *old != name) {
            send!(WINDOW, "setTitle:", Id => text(&name); ());
            send!(WINDOW, "layoutIfNeeded"; ());
            SHOWN.set(name);
        }
        super::frame::keep_lights();
    }
    ALL.with_borrow_mut(|all| {
        // Sound from a browser has a card of the browser.
        all.card.follow(snap, at, snap.options.media_card && now.browser.is_none(), on("integration.tray-hotkeys") && snap.hotkeys.media);
        if snap.options.menu_bar || snap.options.menu_lyric {
            all.bar.get_or_insert_with(|| Bar::new()).follow(snap, at);
        } else if let Some(bar) = all.bar.take() {
            bar.close();
        }
        let length = u64::from(now.duration_sec) * 1000;
        let part = (snap.options.taskbar_progress && now.current_track.is_some() && length > 0 && at > 0).then(|| (at.min(length) * 100 / length) as u8);
        // What is waited for goes first, it is soon over.
        let part = snap.jobs.iter().find(|j| j.id == "mpv" && j.state == "running").map(|j| j.percent).or(part);
        if part != all.dock {
            all.dock = part;
            dock(part);
        }
        let wanted = if on("integration.tray-hotkeys") && snap.hotkeys.global_on { snap.hotkeys.list.iter().filter(|h| !h.global.is_empty()).map(|h| (h.action.clone(), h.global.clone())).collect() } else { vec![] };
        if !all.keys.iter().map(|k| (&k.action, &k.key)).eq(wanted.iter().map(|(a, k)| (a, k))) {
            all.keys.drain(..).for_each(Key::release);
            all.keys = wanted.into_iter().enumerate().map(|(i, (action, key))| Key::new(i as u32, action, key)).collect();
            let taken: Vec<&String> = all.keys.iter().filter(|k| k.held == 0).map(|k| &k.action).collect();
            if !taken.iter().copied().eq(snap.hotkeys.list.iter().filter(|h| h.taken).map(|h| &h.action)) {
                act(serde_json::json!({ "cmd": "hotkeys", "action": { "op": "taken", "actions": taken } }));
            }
        }
        let links = snap.options.links && on("integration.links");
        if links && !all.links {
            links_are_ours();
        }
        all.links = links;
    });
}

// ---- The card and the media keys.

#[derive(Default)]
struct Card {
    /// The remote commands, once the framework is there.
    keys: Option<[usize; 6]>,
    on: bool,
    song: String,
    art: Option<Arc<Artwork>>,
    /// The picture now and the one before, which somebody may still ask for.
    pictures: Vec<usize>,
    playing: Option<bool>,
    answers: Option<bool>,
    /// Position, length, speed and when that was told.
    told: Option<(u64, u32, u16, Instant)>,
}
const COMMANDS: [&str; 6] = ["playCommand", "pauseCommand", "togglePlayPauseCommand", "nextTrackCommand", "previousTrackCommand", "changePlaybackPositionCommand"];
static PICTURE: AtomicUsize = AtomicUsize::new(0);

impl Card {
    unsafe fn follow(&mut self, snap: &KernelSnapshot, at: u64, wanted: bool, answers: bool) {
        let now = &snap.playback;
        let Some(track) = now.current_track.as_ref().filter(|_| wanted) else {
            if self.on {
                let center = send!(class("MPNowPlayingInfoCenter"), "defaultCenter");
                send!(center, "setNowPlayingInfo:", Id => NIL; ());
                send!(center, "setPlaybackState:", usize => 3; ());
                self.answer(false);
                (self.on, self.playing, self.told) = (false, None, None);
                self.song.clear();
            }
            return;
        };
        if self.keys.is_none() {
            let there = libc::dlopen(c"/System/Library/Frameworks/MediaPlayer.framework/MediaPlayer".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
            if there.is_null() {
                return;
            }
            let center = send!(class("MPRemoteCommandCenter"), "sharedCommandCenter");
            self.keys = Some(COMMANDS.map(|name| {
                let command = send!(center, "valueForKey:", Id => text(name));
                send!(command, "addTarget:action:", Id => HELPER, Sel => sel("lxRemote:"); ());
                command as usize
            }));
        }
        self.answer(answers);
        let same_art = match (&self.art, &snap.artwork) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        // macOS moves on by itself in between.
        let expected = self.told.is_some_and(|(p, length, speed, since)| {
            let p = p + if now.playing { since.elapsed().as_millis() as u64 * u64::from(speed) / 100 } else { 0 };
            p.abs_diff(at) < 1500 && length == now.duration_sec && speed == now.speed_percent
        });
        if self.on && self.song == track.id && same_art && expected && self.playing == Some(now.playing) {
            return;
        }
        if !same_art {
            self.art = snap.artwork.clone();
            let image = snap.artwork.as_ref().map(|a| (draw::cover(a), Size(f64::from(a.width), f64::from(a.height)))).filter(|(i, _)| !i.0.is_null());
            let image = image.map_or(NIL, |(i, size)| send!(send!(class("NSImage"), "alloc"), "initWithCGImage:size:", Id => i.0, Size => size));
            PICTURE.store(image as usize, Ordering::Relaxed);
            self.pictures.push(image as usize);
            if self.pictures.len() > 2 {
                draw::Held(self.pictures.remove(0) as Id);
            }
        }
        let info = send!(class("NSMutableDictionary"), "dictionary");
        let put = |key: &str, value: Id| {
            let key = draw::named(key);
            if !key.is_null() && !value.is_null() {
                send!(info, "setObject:forKey:", Id => value, Id => key; ());
            }
        };
        let number = |v: f64| send!(class("NSNumber"), "numberWithDouble:", f64 => v);
        put("MPMediaItemPropertyTitle", text(&track.title));
        put("MPMediaItemPropertyArtist", text(&track.artist));
        put("MPMediaItemPropertyAlbumTitle", text(&track.album));
        put("MPMediaItemPropertyPlaybackDuration", number(f64::from(now.duration_sec)));
        put("MPNowPlayingInfoPropertyElapsedPlaybackTime", number(at as f64 / 1000.));
        put("MPNowPlayingInfoPropertyPlaybackRate", number(if now.playing { f64::from(now.speed_percent) / 100. } else { 0. }));
        if let (Some(a), true) = (&self.art, PICTURE.load(Ordering::Relaxed) != 0) {
            let art = send!(class("MPMediaItemArtwork"), "alloc");
            let art = send!(art, "initWithBoundsSize:requestHandler:", Size => Size(f64::from(a.width), f64::from(a.height)), Id => painter());
            put("MPMediaItemPropertyArtwork", send!(art, "autorelease"));
        }
        let center = send!(class("MPNowPlayingInfoCenter"), "defaultCenter");
        send!(center, "setNowPlayingInfo:", Id => info; ());
        send!(center, "setPlaybackState:", usize => if now.playing { 1 } else { 2 }; ());
        (self.on, self.playing, self.told) = (true, Some(now.playing), Some((at, now.duration_sec, now.speed_percent, Instant::now())));
        self.song.clone_from(&track.id);
    }
    unsafe fn answer(&mut self, on: bool) {
        if self.answers != Some(on) {
            for command in self.keys.iter().flatten() {
                send!(*command as Id, "setEnabled:", bool => on; ());
            }
            self.answers = Some(on);
        }
    }
}
/// A block without a memory that gives the picture, for the one method that takes nothing else.
unsafe fn painter() -> Id {
    #[repr(C)]
    struct Whole {
        kind: *const c_void,
        flags: i32,
        _none: i32,
        invoke: unsafe extern "C" fn(Id, Size) -> Id,
        about: *const [usize; 2],
    }
    unsafe extern "C" fn give(_: Id, _: Size) -> Id {
        PICTURE.load(Ordering::Relaxed) as Id
    }
    static ABOUT: [usize; 2] = [0, std::mem::size_of::<Whole>()];
    static BLOCK: OnceLock<usize> = OnceLock::new();
    *BLOCK.get_or_init(|| {
        let kind = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"_NSConcreteGlobalBlock".as_ptr()) };
        Box::into_raw(Box::new(Whole { kind, flags: 1 << 28, _none: 0, invoke: give, about: &ABOUT })) as usize
    }) as Id
}
/// A media key, a headset or the card.
pub unsafe extern "C" fn remote(_: Id, _: Sel, event: Id) -> isize {
    let from = send!(event, "command") as usize;
    let which = ALL.with_borrow(|all| all.card.keys.and_then(|k| k.iter().position(|c| *c == from)));
    let playing = PLAYING.load(Ordering::Relaxed);
    let toggle = || {
        PLAYING.store(!playing, Ordering::Relaxed);
        play(NIL, std::ptr::null(), NIL);
    };
    match which {
        Some(0) if !playing => toggle(),
        Some(1) if playing => toggle(),
        Some(2) => toggle(),
        Some(3) => next(NIL, std::ptr::null(), NIL),
        Some(4) => previous(NIL, std::ptr::null(), NIL),
        Some(5) => act(serde_json::json!({ "cmd": "seek-ms", "position_ms": (send!(event, "positionTime"; f64).max(0.) * 1000.) as u64 })),
        _ => {}
    }
    0
}

// ---- The icon in the menu bar.

struct Bar {
    item: Id,
    /// The first entry of the menu, which names the song.
    song: Id,
    shown: [String; 2],
}
impl Bar {
    unsafe fn new() -> Self {
        let item = send!(send!(class("NSStatusBar"), "systemStatusBar"), "statusItemWithLength:", f64 => -1.);
        draw::CFRetain(item);
        let button = send!(item, "button");
        let note = send!(class("NSImage"), "imageWithSystemSymbolName:accessibilityDescription:", Id => text("music.note"), Id => text("LX Music"));
        send!(note, "setTemplate:", bool => true; ());
        send!(button, "setImage:", Id => note; ());
        send!(button, "setImagePosition:", usize => 2; ());
        let menu = new_menu("");
        let song = send!(menu, "addItemWithTitle:action:keyEquivalent:", Id => text("LX Music"), Sel => std::ptr::null(), Id => text(""));
        for (name, action) in [
            ("", ""), ("播放 / 暂停", "lxPlay:"), ("上一首", "lxPrevious:"), ("下一首", "lxNext:"), ("收藏到我喜欢", "lxLove:"), ("", ""),
            ("桌面歌词", "lxDesk:"), ("锁定桌面歌词", "lxLock:"), ("歌词岛", "lxIsland:"), ("菜单栏歌词", "lxLine:"), ("", ""),
            ("打开应用窗口", "lxWindow:"), ("在浏览器中打开", "lxBrowser:"), ("设置…", "lxSettings:"), ("", ""),
        ] {
            entry(menu, name, action, "", HELPER);
        }
        entry(menu, "退出 LX Music", "terminate:", "", NIL);
        send!(item, "setMenu:", Id => menu; ());
        send!(menu, "release"; ());
        Self { item, song, shown: Default::default() }
    }
    unsafe fn follow(&mut self, snap: &KernelSnapshot, at: u64) {
        let track = snap.playback.current_track.as_ref();
        let name = song(snap);
        let line = match track {
            Some(t) if snap.options.menu_lyric => {
                let at = at.saturating_add_signed(snap.playback.lyric_offset_ms.into());
                let sung = snap.lyrics_lines.iter().take_while(|l| l.time_ms <= at).filter(|l| !l.text.trim().is_empty()).last();
                sung.map_or_else(|| t.title.clone(), |l| l.text.trim().to_owned())
            }
            _ => String::new(),
        };
        let wanted = [short(&name, 48), if line.is_empty() { line } else { format!(" {}", short(&line, 40)) }];
        if wanted[0] != self.shown[0] {
            send!(self.song, "setTitle:", Id => text(&wanted[0]); ());
        }
        if wanted[1] != self.shown[1] {
            send!(send!(self.item, "button"), "setTitle:", Id => text(&wanted[1]); ());
        }
        self.shown = wanted;
    }
    unsafe fn close(self) {
        send!(send!(class("NSStatusBar"), "systemStatusBar"), "removeStatusItem:", Id => self.item; ());
        send!(self.item, "release"; ());
    }
}
/// Not wider than so many Latin letters. A Chinese one counts twice.
fn short(s: &str, most: usize) -> String {
    let wide = |c: char| if (c as u32) < 0x1100 { 1 } else { 2 };
    if s.chars().map(wide).sum::<usize>() <= most {
        return s.into();
    }
    let mut left = most - 1;
    let kept: String = s.chars().take_while(|c| { let fits = wide(*c) <= left; left = left.saturating_sub(wide(*c)); fits }).collect();
    kept.trim_end().to_owned() + "…"
}

// ---- The Dock.

pub unsafe fn register() {
    above::view_class(c"LXDockView", &[("drawRect:", paint_dock as *const c_void, "v@:{CGRect={CGPoint=dd}{CGSize=dd}}")]);
}
static PART: AtomicUsize = AtomicUsize::new(0);
unsafe fn dock(part: Option<u8>) {
    let tile = send!(send!(class("NSApplication"), "sharedApplication"), "dockTile");
    let mut view = send!(tile, "contentView");
    match part {
        Some(part) => {
            PART.store(part.into(), Ordering::Relaxed);
            if view.is_null() {
                view = send!(send!(class("LXDockView"), "alloc"), "initWithFrame:", Rect => Rect(0., 0., 128., 128.));
                send!(tile, "setContentView:", Id => view; ());
                send!(view, "release"; ());
            }
        }
        None => send!(tile, "setContentView:", Id => NIL; ()),
    }
    send!(tile, "display"; ());
}
unsafe extern "C" fn paint_dock(_: Id, _: Sel, _: Rect) {
    let all = Rect(0., 0., 128., 128.);
    let icon = send!(send!(class("NSApplication"), "sharedApplication"), "applicationIconImage");
    send!(icon, "drawInRect:fromRect:operation:fraction:respectFlipped:hints:", Rect => all, Rect => Rect(0., 0., 0., 0.), usize => 2, f64 => 1., bool => true, Id => NIL; ());
    let (c, wide) = (above::context(), 88.);
    draw::round_box(c, Rect(20., 98., wide, 9.), 4.5, [0; 3], 0.55);
    draw::round_box(c, Rect(21., 99., ((wide - 2.) * PART.load(Ordering::Relaxed) as f64 / 100.).max(7.), 7.), 3.5, draw::WHITE, 0.95);
}

// ---- Shortcuts in every program.

struct Key {
    action: String,
    key: String,
    /// What the system gave for it, 0 if it refused.
    held: usize,
}
/// Keys by their place on the keyboard.
const CODES: &[(&str, u32)] = &[
    ("a", 0), ("s", 1), ("d", 2), ("f", 3), ("h", 4), ("g", 5), ("z", 6), ("x", 7), ("c", 8), ("v", 9), ("b", 11), ("q", 12), ("w", 13), ("e", 14), ("r", 15), ("y", 16), ("t", 17),
    ("1", 18), ("2", 19), ("3", 20), ("4", 21), ("6", 22), ("5", 23), ("=", 24), ("9", 25), ("7", 26), ("-", 27), ("8", 28), ("0", 29), ("]", 30), ("o", 31), ("u", 32), ("[", 33), ("i", 34), ("p", 35),
    ("enter", 36), ("l", 37), ("j", 38), ("'", 39), ("k", 40), (";", 41), ("\\", 42), (",", 43), ("/", 44), ("n", 45), ("m", 46), (".", 47), ("tab", 48), ("space", 49), ("`", 50), ("backspace", 51),
    ("numdot", 65), ("nummul", 67), ("numadd", 69), ("numdiv", 75), ("numsub", 78), ("num0", 82), ("num1", 83), ("num2", 84), ("num3", 85), ("num4", 86), ("num5", 87), ("num6", 88), ("num7", 89), ("num8", 91), ("num9", 92),
    ("f5", 96), ("f6", 97), ("f7", 98), ("f3", 99), ("f8", 100), ("f9", 101), ("f11", 103), ("f13", 105), ("f16", 106), ("f14", 107), ("f10", 109), ("f12", 111), ("f15", 113), ("insert", 114), ("home", 115),
    ("pageup", 116), ("delete", 117), ("f4", 118), ("end", 119), ("f2", 120), ("pagedown", 121), ("f1", 122), ("left", 123), ("right", 124), ("down", 125), ("up", 126), ("f17", 64), ("f18", 79), ("f19", 80), ("f20", 90),
];
fn code(key: &str) -> Option<(u32, u32)> {
    let (held, last) = key.rsplit_once('+').unwrap_or(("", key));
    let code = CODES.iter().find(|(name, _)| *name == last)?.1;
    Some((code, held.split('+').fold(0, |all, m| all | match m { "win" => 0x100, "shift" => 0x200, "alt" => 0x800, "ctrl" => 0x1000, _ => 0 })))
}
draw::from_system! {
    fn GetApplicationEventTarget() -> Id;
    fn InstallEventHandler(target: Id, code: *const c_void, count: usize, kinds: *const [u32; 2], data: Id, out: *mut Id) -> i32;
    fn RegisterEventHotKey(code: u32, held: u32, id: Mark, target: Id, options: u32, out: *mut Id) -> i32;
    fn UnregisterEventHotKey(key: Id) -> i32;
    fn GetEventParameter(event: Id, name: u32, kind: u32, real: *mut u32, size: usize, length: *mut usize, out: *mut c_void) -> i32;
    fn GetEventKind(event: Id) -> u32;
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Mark(u32, u32);
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const OURS: u32 = u32::from_be_bytes(*b"lxmu");

impl Key {
    unsafe fn new(id: u32, action: String, key: String) -> Self {
        static READY: OnceLock<bool> = OnceLock::new();
        let ready = *READY.get_or_init(|| unsafe {
            !libc::dlopen(c"/System/Library/Frameworks/Carbon.framework/Carbon".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL).is_null()
                && InstallEventHandler(GetApplicationEventTarget(), struck as *const c_void, 2, [[KEYBOARD, 5], [KEYBOARD, 6]].as_ptr(), NIL, std::ptr::null_mut()) == 0
        });
        let mut held = NIL;
        if let Some((code, with)) = code(&key).filter(|_| ready) {
            if RegisterEventHotKey(code, with, Mark(OURS, id), GetApplicationEventTarget(), 0, &mut held) != 0 {
                held = NIL;
            }
        }
        Self { action, key, held: held as usize }
    }
    fn release(self) {
        if self.held != 0 {
            unsafe { UnregisterEventHotKey(self.held as Id) };
        }
    }
}
/// The action whose key is held down. Volume and position go on meanwhile.
static HELD: Mutex<Option<String>> = Mutex::new(None);
unsafe extern "C" fn struck(_: Id, event: Id, _: Id) -> i32 {
    let mut id = Mark(0, 0);
    GetEventParameter(event, u32::from_be_bytes(*b"----"), u32::from_be_bytes(*b"hkid"), std::ptr::null_mut(), 8, std::ptr::null_mut(), (&mut id as *mut Mark).cast());
    if id.0 != OURS {
        return -9874;
    }
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    *held = None;
    if GetEventKind(event) == 5 {
        let action = ALL.with_borrow(|all| all.keys.get(id.1 as usize).map(|k| k.action.clone()));
        if let Some(action) = action {
            if lx_contract::hotkey_repeats(&action) {
                *held = Some(action.clone());
                later("lxHeld:", 0.4);
            }
            drop(held);
            pooled(|| press(&action));
        }
    }
    0
}
pub unsafe extern "C" fn held(_: Id, _: Sel, _: Id) {
    let action = HELD.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(action) = action {
        press(&action);
        later("lxHeld:", 0.09);
    }
}
/// Does what a shortcut stands for.
pub unsafe fn press(action: &str) {
    if !on_window(action) {
        act_now(serde_json::json!({ "cmd": "hotkeys", "action": { "op": "press", "action": action } }));
    }
}

// ---- Links.

unsafe fn links_are_ours() {
    let set = libc::dlsym(libc::RTLD_DEFAULT, c"LSSetDefaultHandlerForURLScheme".as_ptr());
    let own = send!(send!(class("NSBundle"), "mainBundle"), "bundleIdentifier");
    if !set.is_null() && !own.is_null() {
        let set: unsafe extern "C" fn(Id, Id) -> i32 = std::mem::transmute(set);
        set(text("lxmusic"), own);
    }
}
/// Asks to be the app that opens songs. macOS lets the user decide, in a window of its own for every kind,
/// so this is only for a click, asks for the common kinds and for none that is ours already.
/// `No`: all of them are ours already.
pub unsafe fn open_songs() -> Done {
    // Checks name no kind: nobody is asked and the choices of the user stay as they are.
    let kinds = std::env::var("LX_SONG_FILES").unwrap_or_else(|_| "mp3 flac m4a wav".into());
    if kinds.trim().is_empty() {
        return Done::No;
    }
    let find = |name: &CStr| libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
    let (kind, get, set) = (find(c"UTTypeCreatePreferredIdentifierForTag"), find(c"LSCopyDefaultRoleHandlerForContentType"), find(c"LSSetDefaultRoleHandlerForContentType"));
    let own = read(send!(send!(class("NSBundle"), "mainBundle"), "bundleIdentifier"));
    if kind.is_null() || get.is_null() || set.is_null() || own.is_empty() {
        journal::note("这个系统不能更改默认打开歌曲的程序");
        return Done::Failed;
    }
    let kind: unsafe extern "C" fn(Id, Id, Id) -> Id = std::mem::transmute(kind);
    let get: unsafe extern "C" fn(Id, u32) -> Id = std::mem::transmute(get);
    let set: unsafe extern "C" fn(Id, u32, Id) -> i32 = std::mem::transmute(set);
    const ALL: u32 = u32::MAX;
    let (mut asked, mut refused) = (false, false);
    for ending in kinds.split_whitespace() {
        let kind = kind(text("public.filename-extension"), text(ending), text("public.data"));
        if kind.is_null() || read(get(kind, ALL)).eq_ignore_ascii_case(&own) {
            continue;
        }
        let code = set(kind, ALL, text(&own));
        if code == 0 {
            asked = true;
        } else {
            refused = true;
            journal::note(&format!("macOS 没有更改默认打开 {ending} 的程序（{code}）"));
        }
    }
    match (asked, refused) {
        (true, _) => Done::Yes,
        (_, true) => Done::Failed,
        _ => Done::No,
    }
}
pub unsafe extern "C" fn open_urls(_: Id, _: Sel, _: Id, urls: Id) {
    let mut songs = Vec::new();
    for i in 0..send!(urls, "count"; usize) {
        let url = send!(urls, "objectAtIndex:", usize => i);
        if send!(url, "isFileURL"; bool) {
            songs.push(read(send!(url, "path")));
            continue;
        }
        let address = read(send!(url, "absoluteString"));
        if !address.starts_with("lxmusic:") {
            continue;
        }
        if lx_contract::quiet_link(&address) {
            act(serde_json::json!({ "cmd": "open-link", "link": address }));
        } else {
            in_page(&format!("openLink({{value:{}}})", serde_json::json!(address)));
        }
    }
    if !songs.is_empty() {
        // Songs play at once, folders are only added.
        let play = songs.iter().any(|p| !std::path::Path::new(p).is_dir());
        act(serde_json::json!({ "cmd": "import-local-paths", "paths": songs, "play": play }));
        if BROWSER {
            show();
        } else {
            in_page("setPage('library')");
        }
    }
}

/// For checks: what the system has been told.
pub unsafe fn report() -> serde_json::Value {
    ALL.with_borrow(|all| {
        let info = if all.card.on { send!(send!(class("MPNowPlayingInfoCenter"), "defaultCenter"), "nowPlayingInfo") } else { NIL };
        let get = |key: &str| if info.is_null() { NIL } else { send!(info, "objectForKey:", Id => draw::named(key)) };
        let value = |key: &str| { let v = get(key); if v.is_null() { None } else { Some(send!(v, "doubleValue"; f64)) } };
        let art = get("MPMediaItemPropertyArtwork");
        let art = !art.is_null() && !send!(art, "imageWithSize:", Size => Size(64., 64.)).is_null();
        let there = !WINDOW.is_null();
        serde_json::json!({
            "window": { "seen": there && send!(WINDOW, "isVisible"; bool), "small": there && send!(WINDOW, "isMiniaturized"; bool), "full": there && send!(WINDOW, "styleMask"; usize) & 1 << 14 != 0 },
            "top": frame::report(),
            "card": { "on": all.card.on, "title": read(get("MPMediaItemPropertyTitle")), "at": value("MPNowPlayingInfoPropertyElapsedPlaybackTime"), "rate": value("MPNowPlayingInfoPropertyPlaybackRate"), "art": art, "answers": all.card.answers },
            "bar": all.bar.as_ref().map(|b| serde_json::json!({ "song": b.shown[0], "line": b.shown[1], "entries": send!(send!(b.item, "menu"), "numberOfItems"; isize), "icon": !send!(send!(b.item, "button"), "image").is_null() })),
            "dock": all.dock,
            "keys": all.keys.iter().map(|k| (k.action.clone(), k.key.clone(), k.held != 0)).collect::<Vec<_>>(),
        })
    })
}
