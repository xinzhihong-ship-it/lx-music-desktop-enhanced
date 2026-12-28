//! Video-only fallback for app WebViews. No URLs, commands, paths or subtitles
//! from the client. Each call owns one bounded, independently decodable fragment.
use std::{
    ffi::{c_char, c_void, CStr, CString},
    ptr::{null, null_mut},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
type Ptr = *mut c_void;
type Str = *const c_char;
#[repr(C)]
struct Param(i32, Ptr);
#[repr(C)]
struct Stream {
    cookie: Ptr,
    read: unsafe extern "C" fn(Ptr, Ptr, u64) -> i64,
    seek: Ptr,
    size: Ptr,
    close: extern "C" fn(Ptr),
    cancel: Ptr,
}
struct Input<'a> {
    data: &'a [u8],
    pos: Mutex<usize>,
}
unsafe extern "C" fn read(p: Ptr, to: Ptr, len: u64) -> i64 {
    let src = &*p.cast::<Input>();
    let Ok(mut pos) = src.pos.lock() else {
        return -1;
    };
    let n = (src.data.len() - *pos).min(len as usize);
    if n != 0 {
        std::ptr::copy_nonoverlapping(src.data.as_ptr().add(*pos), to.cast(), n);
        *pos += n
    }
    n as i64
}
extern "C" fn end(_: Ptr) {}
type Open = unsafe extern "C" fn(Ptr, Str, *mut Stream) -> i32;
unsafe extern "C" fn open(cookie: Ptr, uri: Str, info: *mut Stream) -> i32 {
    if CStr::from_ptr(uri).to_bytes() != b"lxclip://fragment" {
        return -1;
    }
    *info = Stream {
        cookie,
        read,
        seek: null_mut(),
        size: null_mut(),
        close: end,
        cancel: null_mut(),
    };
    0
}
#[cfg(windows)]
unsafe fn symbols() -> Option<impl Fn(&CStr) -> Ptr> {
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: Ptr, flags: u32) -> Ptr;
        fn GetProcAddress(h: Ptr, name: Str) -> Ptr;
    }
    use std::os::windows::ffi::OsStrExt;
    let path = std::env::current_exe().ok()?.parent()?.join("libmpv-2.dll");
    let p: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let module = LoadLibraryExW(p.as_ptr(), null_mut(), 0x1100);
    if module.is_null() {
        return None;
    }
    Some(move |name: &CStr| GetProcAddress(module, name.as_ptr()))
}
#[cfg(unix)]
unsafe fn symbols() -> Option<impl Fn(&CStr) -> Ptr> {
    #[link(name = "dl")]
    extern "C" {
        fn dlopen(name: Str, flags: i32) -> Ptr;
        fn dlsym(h: Ptr, name: Str) -> Ptr;
    }
    let module = dlopen(
        if cfg!(target_os = "android") {
            c"libmpv.so"
        } else {
            c"libmpv.so.2"
        }
        .as_ptr(),
        2,
    );
    if module.is_null() {
        return None;
    }
    Some(move |name: &CStr| dlsym(module, name.as_ptr()))
}
macro_rules! api {
    ($($field:ident: $ty:ty),+ $(,)?)=>{
        struct Api{$($field:$ty),+}
        unsafe fn load()->Option<Api>{
            let symbol=symbols()?;
            Some(Api{$($field:{
                let f=symbol(CStr::from_bytes_with_nul(concat!("mpv_",stringify!($field),"\0").as_bytes()).ok()?);
                if f.is_null(){return None}
                std::mem::transmute::<Ptr,$ty>(f)
            }),+})
        }
    }
}
api! {
    create:unsafe extern "C" fn()->Ptr,
    set_option_string:unsafe extern "C" fn(Ptr,Str,Str)->i32,
    initialize:unsafe extern "C" fn(Ptr)->i32,
    stream_cb_add_ro:unsafe extern "C" fn(Ptr,Str,Ptr,Open)->i32,
    render_context_create:unsafe extern "C" fn(*mut Ptr,Ptr,*mut Param)->i32,
    render_context_set_update_callback:unsafe extern "C" fn(Ptr,extern "C" fn(Ptr),Ptr),
    render_context_update:unsafe extern "C" fn(Ptr)->u64,
    render_context_get_info:unsafe extern "C" fn(Ptr,Param)->i32,
    render_context_render:unsafe extern "C" fn(Ptr,*mut Param)->i32,
    render_context_free:unsafe extern "C" fn(Ptr),
    wait_event:unsafe extern "C" fn(Ptr,f64)->*const i32,
    command:unsafe extern "C" fn(Ptr,*const Str)->i32,
    terminate_destroy:unsafe extern "C" fn(Ptr)
}
struct Player<'a> {
    api: &'a Api,
    mpv: Ptr,
    ctx: Ptr,
}
impl Drop for Player<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.ctx.is_null() {
                (self.api.render_context_free)(self.ctx)
            }
            (self.api.terminate_destroy)(self.mpv)
        }
    }
}
extern "C" fn wake(p: Ptr) {
    unsafe { (*p.cast::<std::thread::Thread>()).unpark() }
}
static API: OnceLock<Option<Api>> = OnceLock::new();
static ACTIVE: Mutex<()> = Mutex::new(());
#[cfg(target_os = "android")]
#[path = "clip_av.rs"]
mod clip_av;

pub fn decode(
    bytes: &[u8],
    w: i32,
    h: i32,
    limit: usize,
    out: impl FnMut(&[u8]) -> bool,
) -> Result<usize, String> {
    if !(16..=960).contains(&w)
        || !(16..=960).contains(&h)
        || w * h > 540 * 960
        || !(1..=240).contains(&limit)
        || bytes.len() > 8 * 1024 * 1024
        || bytes.get(4..8) != Some(b"ftyp")
    {
        return Err("invalid input".into());
    }
    let _guard = ACTIVE.try_lock().map_err(|_| "busy")?;
    #[cfg(target_os = "android")]
    return clip_av::decode(bytes, w, h, limit, out);
    #[cfg(not(target_os = "android"))]
    decode_player(bytes, w, h, limit, out)
}

#[cfg(not(target_os = "android"))]
fn decode_player(
    bytes: &[u8],
    w: i32,
    h: i32,
    limit: usize,
    mut out: impl FnMut(&[u8]) -> bool,
) -> Result<usize, String> {
    let mut input = Input {
        data: bytes,
        pos: Mutex::new(0),
    };
    let thread = std::thread::current();
    let api = API
        .get_or_init(|| unsafe { load() })
        .as_ref()
        .ok_or("libmpv unavailable")?;
    // Keep the thread handle and fragment alive until terminate_destroy joins mpv.
    unsafe {
        let mpv = (api.create)();
        if mpv.is_null() {
            return Err("create".into());
        }
        let mut p = Player {
            api,
            mpv,
            ctx: null_mut(),
        };
        for (key, value) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("audio", "no"),
            ("sid", "no"),
            ("sub-auto", "no"),
            ("audio-file-auto", "no"),
            ("cover-art-auto", "no"),
            ("input-default-bindings", "no"),
            ("demuxer", "lavf"),
            ("demuxer-lavf-format", "mov"),
            ("demuxer-lavf-o", "enable_drefs=0,use_absolute_path=0"),
            ("vo", "libmpv"),
            ("hwdec", "no"),
            ("framedrop", "no"),
            ("untimed", "yes"),
            // The audio clock belongs to the WebView. Do not let libmpv run
            // ahead and discard frames while the consumer is backpressured.
            ("pause", "yes"),
            ("vd-lavc-threads", "2"),
            ("osd-level", "0"),
            ("cache", "no"),
            ("demuxer-max-bytes", "8MiB"),
        ] {
            if (api.set_option_string)(
                mpv,
                CString::new(key).unwrap().as_ptr(),
                CString::new(value).unwrap().as_ptr(),
            ) < 0
            {
                return Err(key.into());
            }
        }
        if (api.initialize)(mpv) < 0 {
            return Err("init".into());
        }
        if (api.stream_cb_add_ro)(
            mpv,
            c"lxclip".as_ptr(),
            (&mut input as *mut Input).cast(),
            open,
        ) < 0
        {
            return Err("stream".into());
        }
        if (api.render_context_create)(
            &mut p.ctx,
            mpv,
            [Param(1, c"sw".as_ptr() as Ptr), Param(0, null_mut())].as_mut_ptr(),
        ) < 0
        {
            return Err("renderer".into());
        }
        (api.render_context_set_update_callback)(
            p.ctx,
            wake,
            (&thread as *const std::thread::Thread) as Ptr,
        );
        if (api.command)(
            mpv,
            [c"loadfile".as_ptr(), c"lxclip://fragment".as_ptr(), null()].as_ptr(),
        ) < 0
        {
            return Err("load".into());
        }
        let mut size = [w, h];
        let mut stride = (w as usize * 4 + 63) & !63;
        let mut buf = vec![0u8; stride * h as usize + 64];
        let start = buf.as_ptr().align_offset(64);
        let dst = &mut buf[start..start + stride * h as usize];
        let mut block = 0i32;
        let mut count = 0;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(25) {
            if (api.render_context_update)(p.ctx) & 1 != 0 {
                let mut info = [0u64; 2];
                if (api.render_context_get_info)(p.ctx, Param(11, info.as_mut_ptr().cast())) < 0 {
                    return Err("frame info".into());
                }
                let mut args = [
                    Param(17, size.as_mut_ptr().cast()),
                    Param(18, c"rgb0".as_ptr() as Ptr),
                    Param(19, (&mut stride as *mut usize).cast()),
                    Param(20, dst.as_mut_ptr().cast()),
                    Param(12, (&mut block as *mut i32).cast()),
                    Param(0, null_mut()),
                ];
                if (api.render_context_render)(p.ctx, args.as_mut_ptr()) < 0 {
                    return Err("render".into());
                }
                if info[0] & 7 == 1 {
                    // mpv leaves the fourth component undefined. Strip stride padding.
                    for y in 0..h as usize {
                        let off = y * stride;
                        dst.copy_within(off..off + w as usize * 4, y * w as usize * 4);
                    }
                    let rgba = &mut dst[..w as usize * h as usize * 4];
                    for pixel in rgba.chunks_exact_mut(4) {
                        pixel[3] = 255
                    }
                    if !out(rgba) {
                        return Err("client closed".into());
                    }
                    count += 1;
                    if count < limit
                        && (api.command)(mpv, [c"frame-step".as_ptr(), null()].as_ptr()) < 0
                    {
                        return Err("frame-step".into());
                    }
                    if count == limit {
                        break;
                    }
                }
            }
            loop {
                match *(api.wait_event)(mpv, 0.) {
                    0 => break,
                    1 | 7 => {
                        return if count > 0 {
                            Ok(count)
                        } else {
                            Err("no frames".into())
                        }
                    }
                    _ => {}
                }
            }
            std::thread::park_timeout(Duration::from_millis(3));
        }
        if count > 0 {
            Ok(count)
        } else {
            Err("timed out".into())
        }
    }
}

// Only one input in flight. Avoid parallel large request bodies on memory-limited phones.
static SLOT: Mutex<()> = Mutex::new(());
pub fn is_fragment(mut b: &[u8]) -> bool {
    for tag in [b"ftyp", b"moov", b"moof", b"mdat"] {
        if b.len() < 8 || &b[4..8] != tag {
            return false;
        }
        let n = u32::from_be_bytes(b[..4].try_into().unwrap()) as usize;
        if n < 8 || n > b.len() {
            return false;
        }
        if tag == b"moov" && !b[..n].windows(4).any(|x| x == b"hvcC") {
            return false;
        }
        b = &b[n..];
    }
    b.is_empty()
}
pub fn serve(
    stream: &mut std::net::TcpStream,
    reader: &mut impl std::io::Read,
    spec: &str,
    length: usize,
) -> std::io::Result<()> {
    use std::io::Write;
    let Ok(_single) = SLOT.try_lock() else {
        return stream.write_all(b"HTTP/1.1 409 Busy\r\nConnection: close\r\n\r\n");
    };
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut args = spec.split('x');
    let mut parse = || args.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    let (w, h, n) = (parse(), parse(), parse());
    let mut bytes = vec![0u8; length];
    reader.read_exact(&mut bytes)?;
    if !is_fragment(&bytes) || args.next().is_some() {
        return stream.write_all(b"HTTP/1.1 400 Bad clip\r\nConnection: close\r\n\r\n");
    }
    let mut started = false;
    let status = decode(&bytes, w, h, n as usize, |rgba| {
        if !started {
            if stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").is_err(){return false}
            started = true;
        }
        stream.write_all(rgba).is_ok()
    });
    if let Err(reason) = status {
        if !started {
            write!(
                stream,
                "HTTP/1.1 422 Video unavailable\r\nConnection: close\r\n\r\n{reason}"
            )?
        }
    }
    Ok(())
}
