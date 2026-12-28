//! On Android 8.1 the embedded mpv core aborts while starting its timer.
//! Only use the bundled FFmpeg 6 decoder. The WebView owns the playback clock.
use super::{symbols, Ptr, Str};
use std::{ffi::CStr, ptr::null_mut, sync::OnceLock};

// Public prefixes of AVPacket and AVFrame. Reject different ABI majors before use.
#[repr(C)]
struct Packet {
    buf: Ptr,
    pts: i64,
    dts: i64,
    data: *mut u8,
}
#[repr(C)]
struct Frame {
    data: [*mut u8; 8],
    linesize: [i32; 8],
    extended: Ptr,
    width: i32,
    height: i32,
    samples: i32,
    format: i32,
}
macro_rules! api {
    ($($name:ident: $ty:ty),+ $(,)?) => {
        struct Av { $($name: $ty),+ }
        unsafe fn load()->Option<Av> {
            let symbol=symbols()?;
            let av=Av { $($name:{
                let ptr=symbol(CStr::from_bytes_with_nul(concat!(stringify!($name),"\0").as_bytes()).ok()?);
                if ptr.is_null(){return None}
                std::mem::transmute::<Ptr,$ty>(ptr)
            }),+ };
            ((av.avcodec_version)()>>16==60 && (av.avutil_version)()>>16==58).then_some(av)
        }
    }
}
api! {
    avcodec_version:unsafe extern "C" fn()->u32,
    avutil_version:unsafe extern "C" fn()->u32,
    avcodec_find_decoder_by_name:unsafe extern "C" fn(Str)->Ptr,
    avcodec_alloc_context3:unsafe extern "C" fn(Ptr)->Ptr,
    avcodec_free_context:unsafe extern "C" fn(*mut Ptr),
    av_opt_set_int:unsafe extern "C" fn(Ptr,Str,i64,i32)->i32,
    avcodec_open2:unsafe extern "C" fn(Ptr,Ptr,*mut Ptr)->i32,
    av_frame_alloc:unsafe extern "C" fn()->*mut Frame,
    av_frame_free:unsafe extern "C" fn(*mut *mut Frame),
    av_packet_alloc:unsafe extern "C" fn()->*mut Packet,
    av_packet_free:unsafe extern "C" fn(*mut *mut Packet),
    av_new_packet:unsafe extern "C" fn(*mut Packet,i32)->i32,
    av_packet_unref:unsafe extern "C" fn(*mut Packet),
    avcodec_send_packet:unsafe extern "C" fn(Ptr,*const Packet)->i32,
    avcodec_receive_frame:unsafe extern "C" fn(Ptr,*mut Frame)->i32,
    av_get_pix_fmt:unsafe extern "C" fn(Str)->i32,
    sws_getContext:unsafe extern "C" fn(i32,i32,i32,i32,i32,i32,i32,Ptr,Ptr,Ptr)->Ptr,
    sws_scale:unsafe extern "C" fn(Ptr,*const *mut u8,*const i32,i32,i32,*const *mut u8,*const i32)->i32,
    sws_freeContext:unsafe extern "C" fn(Ptr),
}
struct Session<'a> {
    av: &'a Av,
    ctx: Ptr,
    packet: *mut Packet,
    frame: *mut Frame,
    scaler: Ptr,
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.scaler.is_null() {
                (self.av.sws_freeContext)(self.scaler)
            }
            (self.av.av_packet_free)(&mut self.packet);
            (self.av.av_frame_free)(&mut self.frame);
            (self.av.avcodec_free_context)(&mut self.ctx);
        }
    }
}
fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (part, tail) = bytes.split_at_checked(n)?;
    *bytes = tail;
    Some(part)
}
fn number(b: &[u8]) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize)
}
fn atom<'a>(mut data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    while !data.is_empty() {
        let size = number(data)?;
        if size < 8 {
            return None;
        }
        let block = take(&mut data, size)?;
        if &block[4..8] == name {
            return Some(&block[8..]);
        }
    }
    None
}
// Convert the HEVC configuration and length-prefixed video samples to Annex B.
// Only the single-track, independent fragments of the host bridge are accepted.
fn samples(data: &[u8], count: usize) -> Option<Vec<Vec<u8>>> {
    let mut track = atom(data, b"moov")?;
    for name in [b"trak", b"mdia", b"minf", b"stbl", b"stsd"] {
        track = atom(track, name)?;
    }
    let entries = track.get(8..)?;
    let video = atom(entries, b"hvc1").or_else(|| atom(entries, b"hev1"))?;
    let mut hvcc = atom(video.get(78..)?, b"hvcC")?;
    let head = take(&mut hvcc, 23)?;
    let size = (head[21] & 3) as usize + 1;
    let mut buf = Vec::new();
    for _ in 0..head[22] {
        let set = take(&mut hvcc, 3)?;
        for _ in 0..u16::from_be_bytes([set[1], set[2]]) {
            let n = u16::from_be_bytes(take(&mut hvcc, 2)?.try_into().ok()?);
            buf.extend_from_slice(&[0, 0, 0, 1]);
            buf.extend_from_slice(take(&mut hvcc, n as usize)?);
        }
    }
    let run = atom(atom(atom(data, b"moof")?, b"traf")?, b"trun")?;
    if number(run)? & 0xffffff != 0xf01 || number(run.get(4..)?)? != count || count > 240 {
        return None;
    }
    let mut mdat = atom(data, b"mdat")?;
    let mut result = Vec::with_capacity(count);
    for i in 0..count {
        let mut sample = take(&mut mdat, number(run.get(16 + i * 16..)?)?)?;
        while !sample.is_empty() {
            let n = take(&mut sample, size)?
                .iter()
                .fold(0usize, |n, b| n * 256 + *b as usize);
            if n < 2 {
                return None;
            }
            buf.extend_from_slice(&[0, 0, 0, 1]);
            buf.extend_from_slice(take(&mut sample, n)?);
        }
        result.push(std::mem::take(&mut buf));
    }
    mdat.is_empty().then_some(result)
}

pub(super) fn decode(
    data: &[u8],
    w: i32,
    h: i32,
    count: usize,
    mut out: impl FnMut(&[u8]) -> bool,
) -> Result<usize, String> {
    static AV: OnceLock<Option<Av>> = OnceLock::new();
    let frames = samples(data, count).ok_or("Bad video samples")?;
    unsafe {
        let a = AV
            .get_or_init(|| load())
            .as_ref()
            .ok_or("FFmpeg 6 unavailable")?;
        let codec = (a.avcodec_find_decoder_by_name)(c"hevc".as_ptr());
        if codec.is_null() {
            return Err("HEVC unavailable".into());
        }
        let mut s = Session {
            av: a,
            ctx: (a.avcodec_alloc_context3)(codec),
            frame: (a.av_frame_alloc)(),
            packet: (a.av_packet_alloc)(),
            scaler: null_mut(),
        };
        if s.ctx.is_null() || s.frame.is_null() || s.packet.is_null() {
            return Err("Decoder allocation".into());
        }
        (a.av_opt_set_int)(s.ctx, c"threads".as_ptr(), 2, 0);
        (a.av_opt_set_int)(s.ctx, c"max_pixels".as_ptr(), 4096 * 2160, 0);
        if (a.avcodec_open2)(s.ctx, codec, null_mut()) < 0 {
            return Err("Decoder init".into());
        }
        let mut pixels = vec![0u8; (w * h * 4) as usize + 64];
        let mut format = None;
        let mut produced = 0;
        for sample in frames.iter().map(Some).chain(std::iter::once(None)) {
            let mut pkt = null_mut();
            if let Some(bytes) = sample {
                pkt = s.packet;
                if (a.av_new_packet)(pkt, bytes.len() as i32) < 0 {
                    return Err("Packet".into());
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), (*pkt).data, bytes.len());
            }
            let status = (a.avcodec_send_packet)(s.ctx, pkt);
            (a.av_packet_unref)(s.packet);
            if status < 0 {
                return Err(format!("Send {status}"));
            }
            loop {
                let r = (a.avcodec_receive_frame)(s.ctx, s.frame);
                if r == -11 || r == -541478725 {
                    break;
                }
                if r < 0 {
                    return Err(format!("Receive {r}"));
                }
                let f = &*s.frame;
                let shape = (f.width, f.height, f.format);
                if !(1..=4096).contains(&f.width)
                    || !(1..=4096).contains(&f.height)
                    || format.is_some_and(|v| v != shape)
                {
                    return Err("Video dimensions".into());
                }
                if s.scaler.is_null() {
                    format = Some(shape);
                    let rgba = (a.av_get_pix_fmt)(c"rgba".as_ptr());
                    s.scaler = (a.sws_getContext)(
                        f.width,
                        f.height,
                        f.format,
                        w,
                        h,
                        rgba,
                        2,
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    );
                    if s.scaler.is_null() {
                        return Err("Scale init".into());
                    }
                }
                let dst = [pixels.as_mut_ptr(), null_mut(), null_mut(), null_mut()];
                if (a.sws_scale)(
                    s.scaler,
                    f.data.as_ptr(),
                    f.linesize.as_ptr(),
                    0,
                    f.height,
                    dst.as_ptr(),
                    [w * 4, 0, 0, 0].as_ptr(),
                ) != h
                {
                    return Err("Scale frame".into());
                }
                if !out(&pixels[..(w * h * 4) as usize]) {
                    return Err("Client closed".into());
                }
                produced += 1;
                if produced == count {
                    return Ok(produced);
                }
            }
        }
        Err(format!("Short video {produced}/{count}"))
    }
}
