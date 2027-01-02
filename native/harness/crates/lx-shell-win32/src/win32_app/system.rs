//! What Windows shows of the player: the media card with its buttons, and the button in the taskbar
//! with progress and three small buttons.
use super::*;
use lx_contract::Artwork;
use std::{cell::RefCell, time::Instant};
use windows::{
    core::{factory, w, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        Foundation::HWND as Window,
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            WinRT::ISystemMediaTransportControlsInterop,
        },
        UI::{Shell::*, WindowsAndMessaging::HICON as Icon},
    },
};

/// Keeps the screen on while somebody reads along, if the user wants that. Only what is seen counts.
pub(super) unsafe fn bright(h: HWND, snap: Option<&KernelSnapshot>) {
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED};
    thread_local! { static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    let Some(snap) = snap else { return };
    let reads = || STATE.with(|c| c.try_borrow().is_ok_and(|g| g.as_ref().is_some_and(|st| st.page == "lyrics")));
    let on = snap.options.lyric_awake && snap.playback.playing && IsIconic(h) == 0 && IsWindowVisible(h) != 0 && reads();
    if on != ON.replace(on) {
        SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
    }
}

type Done<T = ()> = windows::core::Result<T>;
/// The media card asks for something: a button in `wparam`, or `SEEK` with milliseconds in `lparam`.
pub(super) const EVENT: u32 = WM_APP + 6;
const SEEK: usize = 100;
const PREV: u32 = 0x6001;
const PLAY: u32 = 0x6002;
const NEXT: u32 = 0x6003;

thread_local! {
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    static CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The card did not work once, so it is left alone.
    static BROKEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct Card {
    controls: SystemMediaTransportControls,
    song: String,
    art: Option<Arc<Artwork>>,
    playing: Option<bool>,
    /// Position last told, and when.
    told: Option<(u64, u32, Instant)>,
}
impl Card {
    fn new(h: HWND) -> Done<Self> {
        let controls: SystemMediaTransportControls = unsafe { factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?.GetForWindow(Window(h as isize))? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        // These come on other threads.
        let to = h as isize;
        controls.ButtonPressed(&TypedEventHandler::<_, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, args| {
            if let Some(args) = args {
                unsafe { PostMessageW(to as HWND, EVENT, args.Button()?.0 as usize, 0) };
            }
            Done::Ok(())
        }))?;
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::<_, PlaybackPositionChangeRequestedEventArgs>::new(move |_, args| {
            if let Some(args) = args {
                unsafe { PostMessageW(to as HWND, EVENT, SEEK, (args.RequestedPlaybackPosition()?.Duration / 10_000) as isize) };
            }
            Done::Ok(())
        }))?;
        Done::Ok(Self { controls, song: String::new(), art: None, playing: None, told: None })
    }
    fn update(&mut self, snap: &KernelSnapshot) -> Done {
        let now = &snap.playback;
        let Some(track) = &now.current_track else { return self.controls.SetIsEnabled(false) };
        let same_art = match (&self.art, &snap.artwork) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if self.song != track.id || !same_art {
            let shown = self.controls.DisplayUpdater()?;
            shown.ClearAll()?;
            shown.SetType(MediaPlaybackType::Music)?;
            let words = shown.MusicProperties()?;
            words.SetTitle(&HSTRING::from(&track.title))?;
            words.SetArtist(&HSTRING::from(&track.artist))?;
            words.SetAlbumTitle(&HSTRING::from(&track.album))?;
            if let Some(art) = &snap.artwork {
                shown.SetThumbnail(&picture(art)?)?;
            }
            shown.Update()?;
            self.song = track.id.clone();
            self.art = snap.artwork.clone();
            self.told = None;
        }
        if self.playing != Some(now.playing) {
            self.controls.SetIsEnabled(true)?;
            self.controls.SetPlaybackStatus(if now.playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
            self.playing = Some(now.playing);
            self.told = None;
        }
        // Windows moves on by itself in between.
        let expected = self.told.map(|(at, length, when)| (at + if now.playing { when.elapsed().as_millis() as u64 * u64::from(now.speed_percent) / 100 } else { 0 }, length, when));
        if expected.is_none_or(|(at, length, when)| at.abs_diff(now.position_ms) > 1500 || length != now.duration_sec || now.playing && when.elapsed().as_secs() >= 5) {
            let line = SystemMediaTransportControlsTimelineProperties::new()?;
            let span = |ms: u64| TimeSpan { Duration: ms as i64 * 10_000 };
            let end = span(u64::from(now.duration_sec) * 1000);
            line.SetStartTime(span(0))?;
            line.SetMinSeekTime(span(0))?;
            line.SetEndTime(end)?;
            line.SetMaxSeekTime(end)?;
            line.SetPosition(span(now.position_ms.min(u64::from(now.duration_sec) * 1000)))?;
            self.controls.UpdateTimelineProperties(&line)?;
            self.told = Some((now.position_ms, now.duration_sec, Instant::now()));
        }
        Done::Ok(())
    }
}
/// The cover as a small bitmap.
fn picture(art: &Artwork) -> Done<RandomAccessStreamReference> {
    let step = (art.width.max(art.height) / 300).max(1);
    let (w, h) = (art.width / step, art.height / step);
    let mut out = Vec::with_capacity((54 + w * h * 4) as usize);
    out.extend(b"BM");
    for v in [54 + w * h * 4, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 0x20_0001, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for y in 0..h {
        for x in 0..w {
            let at = ((y * step * art.width + x * step) * 4) as usize;
            out.extend(&art.bgra[at..at + 4]);
        }
    }
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(&out)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

struct Bar {
    list: ITaskbarList3,
    icons: [HICON; 4],
    /// The small buttons are there.
    buttons: bool,
    playing: Option<bool>,
    /// Tenths of a percent and the kind of progress.
    shown: (u64, i32),
}
impl Bar {
    unsafe fn new() -> Option<Self> {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
        list.HrInit().ok()?;
        let tall = GetSystemMetrics(SM_CYSMICON).max(16);
        let left: &[&[(f32, f32)]] = &[&[(0.12, 0.14), (0.26, 0.14), (0.26, 0.86), (0.12, 0.86)], &[(0.88, 0.14), (0.88, 0.86), (0.32, 0.5)]];
        let play: &[&[(f32, f32)]] = &[&[(0.2, 0.08), (0.9, 0.5), (0.2, 0.92)]];
        let pause: &[&[(f32, f32)]] = &[&[(0.18, 0.1), (0.4, 0.1), (0.4, 0.9), (0.18, 0.9)], &[(0.6, 0.1), (0.82, 0.1), (0.82, 0.9), (0.6, 0.9)]];
        let right: &[&[(f32, f32)]] = &[&[(0.74, 0.14), (0.88, 0.14), (0.88, 0.86), (0.74, 0.86)], &[(0.12, 0.14), (0.68, 0.5), (0.12, 0.86)]];
        Some(Self { list, icons: [left, play, pause, right].map(|shape| icon(tall, shape)), buttons: false, playing: None, shown: (0, TBPF_NOPROGRESS.0) })
    }
    unsafe fn update(&mut self, h: HWND, snap: &KernelSnapshot) {
        let window = Window(h as isize);
        let now = &snap.playback;
        if self.playing != Some(now.playing) {
            let button = |id: u32, icon: usize, tip: &str| {
                let mut text = [0u16; 260];
                text.iter_mut().zip(tip.encode_utf16()).for_each(|(to, c)| *to = c);
                THUMBBUTTON { dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS, iId: id, iBitmap: 0, hIcon: Icon(self.icons[icon] as isize), szTip: text, dwFlags: THBF_ENABLED }
            };
            let all = [button(PREV, 0, "上一首"), if now.playing { button(PLAY, 2, "暂停") } else { button(PLAY, 1, "播放") }, button(NEXT, 3, "下一首")];
            let done = if self.buttons { self.list.ThumbBarUpdateButtons(window, &all) } else { self.list.ThumbBarAddButtons(window, &all) };
            if done.is_ok() {
                self.buttons = true;
                self.playing = Some(now.playing);
            }
        }
        let length = u64::from(now.duration_sec) * 1000;
        let shown = match length {
            // What is waited for goes first, it is soon over.
            _ if snap.jobs.iter().any(|j| j.id == "mpv" && j.state == "running") => (snap.jobs.iter().find(|j| j.id == "mpv").map_or(0, |j| u64::from(j.percent) * 5), TBPF_NORMAL.0),
            _ if !snap.options.taskbar_progress || now.current_track.is_none() || length == 0 || now.position_ms == 0 => (0, TBPF_NOPROGRESS.0),
            _ => (now.position_ms.min(length) * 500 / length, if now.playing { TBPF_NORMAL.0 } else { TBPF_PAUSED.0 }),
        };
        if shown != self.shown {
            if shown.1 != self.shown.1 {
                let _ = self.list.SetProgressState(window, TBPFLAG(shown.1));
            }
            if shown.1 != TBPF_NOPROGRESS.0 {
                let _ = self.list.SetProgressValue(window, shown.0, 500);
            }
            self.shown = shown;
        }
    }
}
impl Drop for Bar {
    fn drop(&mut self) {
        for icon in self.icons {
            unsafe { DestroyIcon(icon) };
        }
    }
}
/// A white icon from polygons in a unit square, with smooth edges.
unsafe fn icon(size: i32, shapes: &[&[(f32, f32)]]) -> HICON {
    const FINE: i32 = 4;
    let inside = |shape: &[(f32, f32)], x: f32, y: f32| {
        let mut odd = false;
        for (i, a) in shape.iter().enumerate() {
            let b = shape[(i + 1) % shape.len()];
            if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
                odd = !odd;
            }
        }
        odd
    };
    let mut dots = Vec::with_capacity((size * size) as usize);
    for i in 0..size * size {
        let mut hits = 0;
        for f in 0..FINE * FINE {
            let at = |cell: i32, part: i32| (cell as f32 + (part as f32 + 0.5) / FINE as f32) / size as f32;
            let (x, y) = (at(i % size, f % FINE), at(i / size, f / FINE));
            hits += shapes.iter().any(|s| inside(s, x, y)) as u32;
        }
        let a = hits * 255 / (FINE * FINE) as u32;
        dots.push(a << 24 | a << 16 | a << 8 | a);
    }
    let color = CreateBitmap(size, size, 1, 32, dots.as_ptr().cast());
    let mask = CreateBitmap(size, size, 1, 1, vec![0u8; ((size + 15) / 16 * 2 * size) as usize].as_ptr().cast());
    let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&info);
    DeleteObject(color as _);
    DeleteObject(mask as _);
    icon
}

/// Whether the media card takes the media keys of the keyboard.
pub(super) fn has_card() -> bool {
    CARD.with_borrow(Option::is_some)
}
pub(super) unsafe fn follow(h: HWND, snap: &KernelSnapshot) {
    if CREATED.get() == 0 {
        CREATED.set(RegisterWindowMessageW(w!("TaskbarButtonCreated").as_ptr()));
        // The first one was sent before this program listened.
        BAR.set(Bar::new());
    }
    BAR.with_borrow_mut(|bar| if let Some(bar) = bar { bar.update(h, snap) });
    let wanted = snap.options.media_card && !BROKEN.get();
    CARD.with_borrow_mut(|card| {
        if !wanted {
            close(card);
            return;
        }
        if card.is_none() {
            match Card::new(h) {
                Done::Ok(new) => *card = Some(new),
                Err(_) => return BROKEN.set(true),
            }
        }
        if card.as_mut().is_some_and(|c| c.update(snap).is_err()) {
            close(card);
            BROKEN.set(true);
        }
    });
}
fn close(card: &mut Option<Card>) {
    if let Some(card) = card.take() {
        let _ = card.controls.DisplayUpdater().and_then(|d| d.ClearAll().and_then(|_| d.Update()));
        let _ = card.controls.SetIsEnabled(false);
    }
}
pub(super) fn end() {
    CARD.with_borrow_mut(close);
    BAR.set(None);
}
/// The taskbar made a new button for the window, after a restart of the taskbar for example.
pub(super) unsafe fn renewed(msg: u32) -> bool {
    let new = msg != 0 && msg == CREATED.get();
    if new {
        BAR.set(Bar::new());
    }
    new
}
pub(super) unsafe fn event(h: HWND, what: usize, value: isize) {
    if what == SEEK {
        return tray::run(h, KernelCommand::SeekMs { position_ms: value.max(0) as u64 });
    }
    let playing = picked::state().is_some_and(|s| s.playback.playing);
    match Button(what as i32) {
        Button::Play if !playing => tray::run(h, KernelCommand::TogglePlay),
        Button::Pause | Button::Stop if playing => tray::run(h, KernelCommand::TogglePlay),
        Button::Next => tray::run(h, KernelCommand::NextTrack),
        Button::Previous => tray::run(h, KernelCommand::PrevTrack),
        _ => {}
    }
}
/// A small button in the taskbar was pressed.
pub(super) unsafe fn clicked(h: HWND, id: u32) -> bool {
    let cmd = match id {
        PREV => KernelCommand::PrevTrack,
        PLAY => KernelCommand::TogglePlay,
        NEXT => KernelCommand::NextTrack,
        _ => return false,
    };
    tray::run(h, cmd);
    true
}

#[test]
fn icons_are_drawn() {
    unsafe {
        let icon = icon(16, &[&[(0., 0.), (1., 0.), (1., 1.), (0., 1.)]]);
        assert!(!icon.is_null());
        DestroyIcon(icon);
    }
}
