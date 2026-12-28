// Build on a Windows test host using rustc --edition=2021 --test.
// Pass the absolute paths of FFmpeg 6 avutil, avcodec and swscale DLLs
// (including their dependencies in the same directory) via LX_AV_TEST_DLLS.
#![cfg(windows)]
use std::ffi::{c_char, c_void, CStr};
use std::os::windows::ffi::OsStrExt;
type Ptr = *mut c_void;
type Str = *const c_char;
#[path = "../../crates/lx-shell-web/src/clip_av.rs"]
#[allow(non_snake_case)]
mod clip_av;

unsafe fn symbols() -> Option<impl Fn(&CStr) -> Ptr> {
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: Ptr, flags: u32) -> Ptr;
        fn GetProcAddress(module: Ptr, symbol: Str) -> Ptr;
    }
    let paths = std::env::var_os("LX_AV_TEST_DLLS")?;
    let mut libs = Vec::new();
    for path in std::env::split_paths(&paths) {
        let name: Vec<_> = path
            .canonicalize()
            .ok()?
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let lib = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), 0x1100);
        if lib.is_null() {
            return None;
        }
        libs.push(lib)
    }
    Some(move |symbol: &CStr| {
        libs.iter()
            .map(|h| GetProcAddress(*h, symbol.as_ptr()))
            .find(|p| !p.is_null())
            .unwrap_or(std::ptr::null_mut())
    })
}

#[test]
fn malformed_before_loading() {
    for bytes in [
        b"".as_slice(),
        b"0000ftyp",
        b"\x00\x00\x00\x00moov",
        b"\xff\xff\xff\xffmoov",
    ] {
        assert_eq!(
            clip_av::decode(bytes, 128, 76, 25, |_| panic!()).unwrap_err(),
            "Bad video samples"
        );
    }
}

fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [
        ((body.len() + 8) as u32).to_be_bytes().as_slice(),
        kind,
        body,
    ]
    .concat()
}

#[test]
#[ignore]
fn software_frame_output() {
    let ffmpeg = std::env::var_os("FFMPEG").unwrap_or("ffmpeg".into());
    let output = std::process::Command::new(ffmpeg)
        .args([
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=160x96:rate=25",
            "-frames:v",
            "25",
            "-c:v",
            "libx265",
            "-x265-params",
            "log-level=error:pools=1:keyint=25:min-keyint=25:open-gop=0:bframes=0",
            "-tag:v",
            "hvc1",
            "-movflags",
            "+empty_moov+frag_keyframe+default_base_moof",
            "-f",
            "mp4",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let data = output.stdout;
    let at = |name: &[u8; 4]| data.windows(4).position(|s| s == name).unwrap();
    let num = |i| u32::from_be_bytes(data[i..i + 4].try_into().unwrap());
    let trun = at(b"trun");
    assert_eq!(num(trun + 4), 0x205);
    assert_eq!(num(trun + 8), 25);
    // Expand the test encoder's compact run to the bridge's fixed sample layout.
    let mut run = vec![0x1000f01u32, 25, 0];
    for i in 0..25 {
        run.extend([512, num(trun + 20 + i * 4), 0, 0])
    }
    let mut input = data[..at(b"moof") - 4].to_vec();
    input.extend(atom(
        b"moof",
        &atom(
            b"traf",
            &atom(
                b"trun",
                &run.into_iter()
                    .flat_map(u32::to_be_bytes)
                    .collect::<Vec<_>>(),
            ),
        ),
    ));
    let start = at(b"mdat") - 4;
    input.extend_from_slice(&data[start..start + num(start) as usize]);
    let mut pictures = std::collections::HashSet::new();
    let n = clip_av::decode(&input, 128, 76, 25, |pixels| {
        assert_eq!(pixels.len(), 128 * 76 * 4);
        assert!(pictures.insert(pixels.to_vec()));
        true
    })
    .unwrap();
    assert_eq!(n, 25);
    assert_eq!(pictures.len(), 25);
    input.pop();
    assert!(clip_av::decode(&input, 128, 76, 25, |_| panic!()).is_err());
}
