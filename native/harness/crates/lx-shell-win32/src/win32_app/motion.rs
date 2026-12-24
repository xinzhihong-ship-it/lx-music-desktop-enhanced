//! Videos and pictures with frames behind the window. A thread of its own decodes them, on the graphics
//! chip where that works. The window itself is drawn only when something in it changes, once on black and
//! once on white: the difference says how much of the background each point lets through, so a new frame
//! only has to be laid under the finished picture.
use super::*;
use canvas::Canvas;
use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, Condvar};
use std::time::{Duration, Instant};

/// There is a new frame.
pub(super) const EVENT: u32 = WM_APP + 8;
/// More points than this do not show behind the content of a window.
const POINTS: u32 = 1280 * 720;
const ROWS: i32 = 32;
/// Without anybody watching for this long, the decoder goes too.
const REST: Duration = Duration::from_secs(8);
/// The file in use cannot be played.
static TROUBLE: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Frame {
    size: (usize, usize),
    /// Blue, green, red and nothing.
    points: Vec<u32>,
}
#[derive(Default)]
struct Shared {
    /// Whether it plays, and whether it is over.
    state: Mutex<(bool, bool)>,
    news: Condvar,
    frame: Mutex<Frame>,
    /// The window has not shown the last frame yet.
    fresh: AtomicBool,
    /// Least time between two frames, so that a large window does not keep a processor busy.
    rest: AtomicU32,
}
impl Shared {
    fn set(&self, plays: bool, over: bool) {
        let mut state = self.state.lock().unwrap();
        if *state != (plays, over) {
            *state = (plays, over);
            self.news.notify_all();
        }
    }
    /// Waits until then. `false` when it is over.
    fn until(&self, then: Instant) -> bool {
        let mut state = self.state.lock().unwrap();
        while !state.1 {
            let Some(left) = then.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { return true };
            state = self.news.wait_timeout(state, left).unwrap().0;
        }
        false
    }
}
#[derive(Default)]
pub(super) struct Motion {
    path: String,
    shared: Option<Arc<Shared>>,
    /// What lies behind the window while it is drawn: nothing, or black and white in turn.
    pub base: Option<u8>,
    through: Canvas,
    strip: Canvas,
    /// For every column of the window the point left of it and how far it is on to the next.
    columns: Vec<(u32, u32)>,
    of: (usize, i32, i32),
}
impl Drop for Motion {
    fn drop(&mut self) {
        if let Some(s) = &self.shared {
            s.set(false, true);
        }
    }
}
pub(super) fn trouble() -> bool {
    TROUBLE.load(Relaxed)
}
/// Whether another window lies over all of this one.
unsafe fn covered(hwnd: HWND) -> bool {
    let mut own = RECT::default();
    GetWindowRect(hwnd, &mut own);
    let mut above = GetWindow(hwnd, GW_HWNDPREV);
    for _ in 0..200 {
        if above.is_null() {
            return false;
        }
        let mut r = RECT::default();
        GetWindowRect(above, &mut r);
        // A window with holes or one that lets light through does not hide anything for certain.
        let solid = GetWindowLongW(above, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED | WS_EX_TRANSPARENT) == 0;
        if solid && IsWindowVisible(above) != 0 && IsIconic(above) == 0 && r.left <= own.left && r.top <= own.top && r.right >= own.right && r.bottom >= own.bottom {
            let mut cloaked = 0u32;
            windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(above, windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAKED as _, &mut cloaked as *mut u32 as *mut _, 4);
            if cloaked == 0 {
                return true;
            }
        }
        above = GetWindow(above, GW_HWNDPREV);
    }
    false
}
/// Starts, holds or ends what the theme wants to see.
pub(super) unsafe fn follow(hwnd: HWND, st: &mut UiState, snap: &KernelSnapshot, hidden: bool) {
    let film = lx_contract::moving(&snap.theme.picture).and_then(|_| {
        let same = st.motion.shared.is_some() && st.motion.path.ends_with(&snap.theme.picture);
        if same { Some(st.motion.path.clone()) } else { st.kernel.lock().unwrap().theme_film(&snap.appearance.active).map(|f| f.0.to_string_lossy().replace('\\', "/")) }
    });
    let Some(path) = film else {
        if st.motion.shared.is_some() {
            st.motion = Motion::default();
            TROUBLE.store(false, Relaxed);
        }
        return;
    };
    if path != st.motion.path {
        TROUBLE.store(false, Relaxed);
        let shared = Arc::new(Shared::default());
        st.motion = Motion::default();
        st.motion.path = path.clone();
        st.motion.shared = Some(shared.clone());
        let window = hwnd as usize;
        let _ = std::thread::Builder::new().name("background".into()).spawn(move || run(std::path::Path::new(&path), &shared, window));
    }
    let plays = snap.options.animations && !hidden && st.page != "lyrics" && st.screen.full.is_none() && !covered(hwnd);
    if let Some(s) = &st.motion.shared {
        s.set(plays, false);
    }
    if hidden {
        st.motion.through = Canvas::default();
        st.motion.strip = Canvas::default();
    }
}
/// Whether the window has to be drawn for a background that moves.
pub(super) fn on(st: &UiState) -> bool {
    st.motion.shared.is_some() && st.page != "lyrics" && st.screen.full.is_none()
}

unsafe fn bytes<'a>(dc: HDC, w: i32, h: i32) -> &'a mut [u8] {
    let mut info: DIBSECTION = std::mem::zeroed();
    let bitmap = GetCurrentObject(dc, OBJ_BITMAP as _);
    if GetObjectW(bitmap, size_of::<DIBSECTION>() as i32, &mut info as *mut DIBSECTION as *mut _) == 0 || info.dsBm.bmBits.is_null() {
        return &mut [];
    }
    std::slice::from_raw_parts_mut(info.dsBm.bmBits as *mut u8, w as usize * h as usize * 4)
}
/// Draws the window twice and notes what lies between the two.
pub(super) unsafe fn paint(hdc: HDC, w: i32, h: i32, part: RECT, st: &mut UiState, mut draw: impl FnMut(HDC, &mut UiState)) {
    let black = st.canvas.get(hdc, w, h);
    let white = st.motion.through.get(hdc, w, h);
    for (dc, base) in [(white, 255), (black, 0)] {
        st.motion.base = Some(base);
        draw(dc, st);
    }
    st.motion.base = None;
    GdiFlush();
    let (dark, light) = (bytes(black, w, h), bytes(white, w, h));
    let (from, to) = (part.left.clamp(0, w) as usize * 4, part.right.clamp(0, w) as usize * 4);
    for y in part.top.clamp(0, h) as usize..part.bottom.clamp(0, h) as usize {
        let row = y * w as usize * 4;
        for (l, d) in light[row + from..row + to].iter_mut().zip(&dark[row + from..row + to]) {
            *l = l.saturating_sub(*d);
        }
    }
    show(hdc, w, h, part, st);
}
/// Puts the last frame below the picture of the window. `false` if that has to be drawn first.
unsafe fn show(hdc: HDC, w: i32, h: i32, part: RECT, st: &mut UiState) -> bool {
    if !st.canvas.holds(w, h) || !st.motion.through.holds(w, h) {
        return false;
    }
    let m = &mut st.motion;
    let Some(shared) = m.shared.clone() else { return false };
    let (above, through) = (bytes(st.canvas.get(hdc, w, h), w, h), bytes(m.through.get(hdc, w, h), w, h));
    let out = m.strip.get(hdc, w, ROWS);
    let points = bytes(out, w, ROWS);
    let frame = shared.frame.lock().unwrap();
    shared.fresh.store(false, Relaxed);
    let (fw, fh) = frame.size;
    let wide = w as usize;
    // Fills the window and stands in its middle.
    let scale = if fw > 0 { (w as f32 / fw as f32).max(h as f32 / fh as f32) } else { 1. };
    let at = |i: i32, size: i32, of: usize| (((i as f32 + 0.5 - size as f32 / 2.) / scale + of as f32 / 2. - 0.5).clamp(0., of.max(1) as f32 - 1.) * 256.) as u32;
    if m.of != (fw, w, h) {
        m.of = (fw, w, h);
        m.columns = (0..w).map(|x| at(x, w, fw)).map(|v| ((v >> 8).min((fw as u32).saturating_sub(2)), if fw > 1 && v >> 8 == fw as u32 - 1 { 256 } else { v & 255 })).collect();
    }
    let blend = |a: u32, b: u32, part: u32| {
        let two = |a: u32, b: u32| ((a & 0xFF00FF) * (256 - part) + (b & 0xFF00FF) * part) >> 8 & 0xFF00FF;
        two(a, b) | two(a >> 8, b >> 8) << 8
    };
    let (mut line, mut under) = (vec![0u32; fw], vec![0u32; wide]);
    let (from, to) = (part.left.clamp(0, w), part.right.clamp(0, w));
    let mut top = part.top.clamp(0, h);
    let end = part.bottom.clamp(0, h);
    while top < end {
        let rows = ROWS.min(end - top);
        for i in 0..rows {
            let y = top + i;
            if fw > 1 {
                let v = at(y, h, fh);
                let (row, part) = ((v >> 8) as usize, v & 255);
                let (a, b) = (&frame.points[row * fw..][..fw], &frame.points[(row + 1).min(fh - 1) * fw..][..fw]);
                for ((l, a), b) in line.iter_mut().zip(a).zip(b) {
                    *l = blend(*a, *b, part);
                }
                for (u, (x, part)) in under[from as usize..to as usize].iter_mut().zip(&m.columns[from as usize..to as usize]) {
                    *u = blend(line[*x as usize], line[*x as usize + 1], *part);
                }
            }
            let row = y as usize * wide * 4;
            let under = std::slice::from_raw_parts(under.as_ptr() as *const u8, wide * 4);
            let span = from as usize * 4..to as usize * 4;
            let target = &mut points[i as usize * wide * 4..][..wide * 4][span.clone()];
            for (((o, a), t), u) in target.iter_mut().zip(&above[row..][..wide * 4][span.clone()]).zip(&through[row..][..wide * 4][span.clone()]).zip(&under[span]) {
                *o = a.saturating_add(((u16::from(*t) * u16::from(*u) + 255) >> 8) as u8);
            }
        }
        GdiFlush();
        BitBlt(hdc, from, top, to - from, rows, out, from, 0, SRCCOPY);
        top += rows;
    }
    true
}
/// A frame has come.
pub(super) unsafe fn next(hwnd: HWND, st: &mut UiState) {
    if !on(st) || IsIconic(hwnd) != 0 {
        return;
    }
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let (w, h) = (r.right.max(1), r.bottom.max(1));
    let began = Instant::now();
    let dc = GetDC(hwnd);
    let shown = show(dc, w, h, r, st);
    ReleaseDC(hwnd, dc);
    if !shown {
        InvalidateRect(hwnd, null(), 0);
    } else if let Some(s) = &st.motion.shared {
        // A tenth of one processor is enough for a background.
        s.rest.store((began.elapsed().as_millis() as u32 * 10).min(200), Relaxed);
    }
}

/// The largest size for a frame that keeps its shape.
fn fit(w: u32, h: u32) -> (u32, u32) {
    let part = (POINTS as f32 / (w.max(1) as f32 * h.max(1) as f32)).sqrt().min(1.);
    let even = |n: u32| ((n as f32 * part) as u32 / 2 * 2).max(2);
    if part < 1. { (even(w), even(h)) } else { (w, h) }
}
enum Source {
    Film(film::Film),
    Frames(Box<dyn Iterator<Item = (Duration, Frame)>>),
}
fn open(path: &std::path::Path) -> Option<Source> {
    let ending = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if ending != "gif" && ending != "webp" {
        return film::Film::open(path).inspect_err(|e| eprintln!("background video: {e}")).ok().map(Source::Film);
    }
    Some(Source::Frames(Box::new(lx_runtime::media::play_frames(path)?.map(|(stays, image)| {
        let (w, h) = fit(image.width(), image.height());
        let full = (image.width(), image.height());
        let raw = image.into_raw();
        let points = (0..h).flat_map(|y| {
            let row = (y as u64 * full.1 as u64 / h as u64) as usize * full.0 as usize;
            let raw = &raw;
            (0..w).map(move |x| {
                let p = &raw[(row + (x as u64 * full.0 as u64 / w as u64) as usize) * 4..][..4];
                // White behind what is transparent, as for pictures that stand still.
                let on = |c: u8| (u32::from(c) * u32::from(p[3]) + 255 * (255 - u32::from(p[3]))) / 255;
                on(p[2]) | on(p[1]) << 8 | on(p[0]) << 16
            })
        }).collect();
        (stays, Frame { size: (w as usize, h as usize), points })
    }))))
}
fn run(path: &std::path::Path, shared: &Shared, window: usize) {
    let mut source = None;
    let (mut due, mut shown, mut failed) = (Instant::now(), None::<Instant>, 0);
    loop {
        // The first frame comes in any case, for a window that wants it to stand still.
        if shown.is_some() {
            let mut state = shared.state.lock().unwrap();
            let since = Instant::now();
            while !state.0 && !state.1 {
                state = shared.news.wait_timeout(state, if source.is_some() { REST } else { Duration::from_secs(3600) }).unwrap().0;
                if since.elapsed() >= REST {
                    source = None;
                }
            }
            if since.elapsed().as_millis() > 50 {
                due = Instant::now();
            }
        }
        if shared.state.lock().unwrap().1 {
            return;
        }
        if source.is_none() {
            source = open(path);
        }
        let next = match &mut source {
            Some(Source::Film(film)) => film.next(),
            Some(Source::Frames(all)) => all.next(),
            None => None,
        };
        let Some((stays, frame)) = next else {
            // The end of the frames, or something that cannot be read.
            source = None;
            failed += 1;
            if failed > 2 {
                TROUBLE.store(shown.is_none(), Relaxed);
                unsafe { PostMessageW(window as HWND, EVENT, 0, 0) };
                return;
            }
            continue;
        };
        failed = 0;
        if !shared.until(due) {
            return;
        }
        let late = due.elapsed();
        due = if late > Duration::from_millis(250) { Instant::now() } else { due } + stays;
        let rest = Duration::from_millis(shared.rest.load(Relaxed).into());
        if shown.is_some_and(|t| t.elapsed() + Duration::from_millis(4) < rest) {
            continue;
        }
        shown = Some(Instant::now());
        *shared.frame.lock().unwrap() = frame;
        if !shared.fresh.swap(true, Relaxed) {
            unsafe { PostMessageW(window as HWND, EVENT, 0, 0) };
        }
    }
}

/// Videos through Media Foundation.
mod film {
    use super::{fit, Frame};
    use std::time::Duration;
    use windows::{
        core::{Interface, Result, HSTRING, PROPVARIANT},
        Win32::{
            Foundation::HMODULE,
            Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*},
            Media::MediaFoundation::*,
            System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
        },
    };

    const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    pub struct Film {
        /// Taken away before the chip is.
        reader: std::mem::ManuallyDrop<IMFSourceReader>,
        chip: Option<ID3D11Device>,
        size: (u32, u32),
        stays: Duration,
        empty: bool,
    }
    unsafe fn chip() -> Result<(ID3D11Device, IMFDXGIDeviceManager)> {
        let mut device = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, None, D3D11_SDK_VERSION, Some(&mut device), None, None)?;
        let device: ID3D11Device = device.ok_or_else(windows::core::Error::from_win32)?;
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager: IMFDXGIDeviceManager = manager.ok_or_else(windows::core::Error::from_win32)?;
        manager.ResetDevice(&device, token)?;
        Ok((device, manager))
    }
    impl Drop for Film {
        fn drop(&mut self) {
            unsafe {
                std::mem::ManuallyDrop::drop(&mut self.reader);
                if let Some(chip) = self.chip.take() {
                    // What the driver keeps for later is a hundred megabytes.
                    if let Ok(context) = chip.GetImmediateContext() {
                        context.ClearState();
                        context.Flush();
                    }
                    if let Ok(dxgi) = chip.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice3>() {
                        dxgi.Trim();
                    }
                }
                let _ = MFShutdown();
            }
        }
    }
    impl Film {
        pub fn open(path: &std::path::Path) -> Result<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
                let path = HSTRING::from(path.as_os_str());
                chip().and_then(|c| Self::with(&path, Some(c))).or_else(|_| Self::with(&path, None))
            }
        }
        unsafe fn with(path: &HSTRING, chip: Option<(ID3D11Device, IMFDXGIDeviceManager)>) -> Result<Self> {
            let mut wishes = None;
            MFCreateAttributes(&mut wishes, 5)?;
            let wishes = wishes.ok_or_else(windows::core::Error::from_win32)?;
            // Turns, scales and converts the picture as well.
            wishes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            // Fewer frames in advance.
            wishes.SetUINT32(&MF_LOW_LATENCY, 1)?;
            if let Some((_, manager)) = &chip {
                wishes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, manager)?;
                wishes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            }
            let reader = MFCreateSourceReaderFromURL(path, &wishes)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(STREAM, true)?;
            let native = reader.GetNativeMediaType(STREAM, 0)?;
            let size = native.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (w, h) = fit((size >> 32) as u32, size as u32);
            let rate = native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or((30 << 32) | 1);
            let (mut of, mut per) = ((rate >> 32).max(1), (rate & 0xFFFF_FFFF).max(1));
            // Half of the frames are enough for a background with more than thirty a second.
            while of > per * 31 {
                per *= 2;
            }
            if of > u64::from(u32::MAX) || per > u64::from(u32::MAX) {
                (of, per) = (30, 1);
            }
            let want = MFCreateMediaType()?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            want.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(w) << 32 | u64::from(h))?;
            want.SetUINT64(&MF_MT_FRAME_RATE, of << 32 | per)?;
            reader.SetCurrentMediaType(STREAM, None, &want)?;
            let now = reader.GetCurrentMediaType(STREAM)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
            Ok(Self { reader: std::mem::ManuallyDrop::new(reader), chip: chip.map(|c| c.0), size: ((now >> 32) as u32, now as u32), stays: Duration::from_nanos(per * 1_000_000_000 / of), empty: true })
        }
        /// The next frame and how long it stays. After the last comes the first.
        pub fn next(&mut self) -> Option<(Duration, Frame)> {
            unsafe {
                for _ in 0..500 {
                    let (mut flags, mut time, mut sample) = (0, 0, None);
                    self.reader.ReadSample(STREAM, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)).ok()?;
                    if let Some(frame) = sample.and_then(|s| self.frame(&s)) {
                        self.empty = false;
                        return Some((self.stays, frame));
                    }
                    if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                        return None;
                    }
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        // Without a single frame it would go round for ever.
                        if std::mem::replace(&mut self.empty, true) {
                            return None;
                        }
                        self.reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &PROPVARIANT::from(0i64)).ok()?;
                    }
                }
                None
            }
        }
        unsafe fn frame(&self, sample: &IMFSample) -> Option<Frame> {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let picture: IMF2DBuffer = sample.GetBufferByIndex(0).ok()?.cast().ok()?;
            let (mut first, mut pitch) = (std::ptr::null_mut(), 0);
            picture.Lock2D(&mut first, &mut pitch).ok()?;
            let mut points = Vec::with_capacity(w * h);
            for y in 0..h {
                points.extend_from_slice(std::slice::from_raw_parts(first.offset(y as isize * pitch as isize) as *const u32, w));
            }
            let _ = picture.Unlock2D();
            Some(Frame { size: (w, h), points })
        }
    }
}
