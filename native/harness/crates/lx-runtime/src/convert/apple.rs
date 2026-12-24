//! The encoders of macOS: FLAC, ALAC and AAC. Looked up while it runs, so that building needs no files of Apple's.
use super::Format;
use crate::Result;
use std::{ffi::{c_void, CStr}, os::unix::ffi::OsStrExt, path::Path, ptr::{null, null_mut}};

type Ref = *mut c_void;
const fn code(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}
/// AudioStreamBasicDescription
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Shape {
    rate: f64,
    format: u32,
    flags: u32,
    packet_bytes: u32,
    packet_frames: u32,
    frame_bytes: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
/// AudioBuffer
#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *const c_void,
}
/// AudioBufferList with one buffer. It starts at an address for its pointer, not right behind the count.
#[repr(C)]
struct Buffers {
    count: u32,
    first: Buffer,
}
const _: () = assert!(std::mem::offset_of!(Buffers, first) == 8 && size_of::<Buffers>() == 24);

unsafe fn find(name: &CStr) -> Result<*mut c_void> {
    static OPEN: std::sync::Once = std::sync::Once::new();
    OPEN.call_once(|| {
        libc::dlopen(c"/System/Library/Frameworks/AudioToolbox.framework/AudioToolbox".as_ptr(), libc::RTLD_LAZY | libc::RTLD_GLOBAL);
    });
    let at = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
    if at.is_null() { Err(format!("系统缺少音频编码功能（{}）", name.to_string_lossy()).into()) } else { Ok(at) }
}
macro_rules! system {
    ($name:literal, fn($($t:ty),*) -> $r:ty) => { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($t),*) -> $r>(find($name)?) };
}
fn check(status: i32) -> Result<()> {
    match status {
        0 => Ok(()),
        -34 => Err("磁盘空间不足".into()),
        -54 | -61 | -5000 => Err("没有写入权限".into()),
        _ => {
            let name = status.to_be_bytes();
            let name = if name.iter().all(u8::is_ascii_graphic) { String::from_utf8_lossy(&name).into_owned() } else { status.to_string() };
            Err(format!("系统编码器出错（{name}）").into())
        }
    }
}

pub struct Encoder {
    raw: Ref,
    channels: u32,
    frame: usize,
}
impl Encoder {
    pub fn open(to: &Path, format: Format, channels: u16, rate: u32, bits: u16) -> Result<Self> {
        let (kind, name) = match format {
            Format::Flac => (code(b"flac"), code(b"flac")),
            Format::Alac => (code(b"m4af"), code(b"alac")),
            Format::Aac => (code(b"m4af"), code(b"aac ")),
            _ => return Err("系统没有这种编码器".into()),
        };
        let channels = u32::from(channels);
        // The lossless ones are told the depth: 1 is 16 bits, 3 is 24.
        let flags = if format.lossy() { 0 } else if bits > 16 { 3 } else { 1 };
        let mut wanted = Shape { rate: rate.into(), format: name, flags, channels, ..Default::default() };
        let frame = channels as usize * bits as usize / 8;
        // Whole numbers with a sign, packed.
        let given = Shape { rate: rate.into(), format: code(b"lpcm"), flags: 4 | 8, packet_bytes: frame as u32, packet_frames: 1, frame_bytes: frame as u32, channels, bits: bits.into(), reserved: 0 };
        let path = to.as_os_str().as_bytes();
        unsafe {
            let describe = system!(c"AudioFormatGetProperty", fn(u32, u32, *const c_void, *mut u32, *mut c_void) -> i32);
            let mut size = size_of::<Shape>() as u32;
            check(describe(code(b"fmti"), 0, null(), &mut size, (&raw mut wanted).cast()))?;
            let address = system!(c"CFURLCreateFromFileSystemRepresentation", fn(*const c_void, *const u8, isize, u8) -> *const c_void)(null(), path.as_ptr(), path.len() as isize, 0);
            if address.is_null() {
                return Err("无效的输出路径".into());
            }
            let mut raw = null_mut();
            // Overwrites what is left of an earlier attempt.
            let made = system!(c"ExtAudioFileCreateWithURL", fn(*const c_void, u32, *const Shape, *const c_void, u32, *mut Ref) -> i32)(address, kind, &wanted, null(), 1, &mut raw);
            system!(c"CFRelease", fn(*const c_void) -> ())(address);
            check(made)?;
            // Closes the file whatever happens next.
            let own = Self { raw, channels, frame };
            let set = system!(c"ExtAudioFileSetProperty", fn(Ref, u32, u32, *const c_void) -> i32);
            check(set(raw, code(b"cfmt"), size_of::<Shape>() as u32, (&raw const given).cast()))?;
            if format == Format::Aac {
                let mut converter: Ref = null_mut();
                let mut size = size_of::<Ref>() as u32;
                check(system!(c"ExtAudioFileGetProperty", fn(Ref, u32, *mut u32, *mut c_void) -> i32)(raw, code(b"acnv"), &mut size, (&raw mut converter).cast()))?;
                let speed = 96_000 * channels;
                // A rate that does not go with this speed keeps the usual one.
                if system!(c"AudioConverterSetProperty", fn(Ref, u32, u32, *const c_void) -> i32)(converter, code(b"brat"), 4, (&raw const speed).cast()) == 0 {
                    let none: *const c_void = null();
                    check(set(raw, code(b"accf"), size_of::<Ref>() as u32, (&raw const none).cast()))?;
                }
            }
            Ok(own)
        }
    }
    pub fn write(&mut self, pcm: &[u8]) -> Result<()> {
        for part in pcm.chunks(self.frame * 8192) {
            let data = Buffers { count: 1, first: Buffer { channels: self.channels, bytes: part.len() as u32, data: part.as_ptr().cast() } };
            unsafe { check(system!(c"ExtAudioFileWrite", fn(Ref, u32, *const Buffers) -> i32)(self.raw, (part.len() / self.frame) as u32, &data))? };
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<()> {
        self.close()
    }
    fn close(&mut self) -> Result<()> {
        let raw = std::mem::replace(&mut self.raw, null_mut());
        if raw.is_null() {
            return Ok(());
        }
        unsafe { check(system!(c"ExtAudioFileDispose", fn(Ref) -> i32)(raw)) }
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
