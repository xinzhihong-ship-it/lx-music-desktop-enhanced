//! The fonts of this computer. Those of plugins are made known to this process only.
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

/// The name programs ask for, that in the language of the system, and whether it has Chinese characters.
#[derive(Debug, Clone)]
pub struct Font {
    pub family: String,
    pub name: String,
    pub chinese: bool,
    /// The `name` table of the font, where the system only gives one name.
    pub names: Vec<u8>,
}
static KNOWN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
type Listed = Option<(Instant, Vec<Font>)>;
static LISTED: Mutex<Listed> = Mutex::new(None);

/// Chinese ones first. Takes a moment the first time.
pub fn installed() -> Vec<Font> {
    let mut listed = LISTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, fonts)) = listed.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(20)) {
        return fonts.clone();
    }
    let mut fonts = system::all();
    fonts.sort_by_key(|f| (!f.chinese, f.name.is_ascii(), f.name.to_lowercase()));
    fonts.dedup_by(|a, b| a.family == b.family);
    *listed = Some((Instant::now(), fonts.clone()));
    fonts
}
/// Fonts in files, for the windows of this program. A file that is let go can be moved.
pub fn file(path: &Path, on: bool) {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.contains(path) == on {
        return;
    }
    system::file(path, on);
    if on {
        known.insert(path.into());
    } else {
        known.remove(path);
    }
    *LISTED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::{collections::BTreeMap, os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Graphics::Gdi::*;

    pub fn all() -> Vec<Font> {
        unsafe extern "system" fn found(font: *const LOGFONTW, _: *const TEXTMETRICW, kind: u32, list: isize) -> i32 {
            let raw = &(*font).lfFaceName;
            let name = String::from_utf16_lossy(&raw[..raw.iter().position(|c| *c == 0).unwrap_or(raw.len())]);
            // Names with @ are the same fonts turned for vertical text. The old ones of dots cannot be scaled.
            if !name.starts_with('@') && kind & RASTER_FONTTYPE == 0 {
                *(*(list as *mut BTreeMap<String, bool>)).entry(name).or_default() |= [GB2312_CHARSET, CHINESEBIG5_CHARSET].contains(&(*font).lfCharSet);
            }
            1
        }
        let mut list: BTreeMap<String, bool> = BTreeMap::new();
        unsafe {
            let dc = GetDC(null_mut());
            let ask = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..std::mem::zeroed() };
            EnumFontFamiliesExW(dc, &ask, Some(found), &mut list as *mut _ as isize, 0);
            ReleaseDC(null_mut(), dc);
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let all = list.into_iter().map(|(name, chinese)| Font { names: if chinese { names(dc, &name) } else { Vec::new() }, family: name.clone(), name, chinese }).collect();
            DeleteDC(dc);
            all
        }
    }
    unsafe fn names(dc: HDC, family: &str) -> Vec<u8> {
        let mut font = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..std::mem::zeroed() };
        for (to, from) in font.lfFaceName[..31].iter_mut().zip(family.encode_utf16()) {
            *to = from;
        }
        let font = CreateFontIndirectW(&font);
        let old = SelectObject(dc, font as HGDIOBJ);
        let table = u32::from_le_bytes(*b"name");
        let size = GetFontData(dc, table, 0, null_mut(), 0);
        let mut raw = vec![0; if size == u32::MAX || size > 1 << 20 { 0 } else { size as usize }];
        if !raw.is_empty() {
            GetFontData(dc, table, 0, raw.as_mut_ptr() as *mut _, size);
        }
        SelectObject(dc, old);
        DeleteObject(font as HGDIOBJ);
        raw
    }
    pub fn file(path: &Path, on: bool) {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            if on {
                AddFontResourceExW(path.as_ptr(), FR_PRIVATE, std::ptr::null());
            } else {
                RemoveFontResourceExW(path.as_ptr(), FR_PRIVATE, std::ptr::null());
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use std::{ffi::c_void, os::unix::ffi::OsStrExt, ptr::null};
    type Ref = *const c_void;

    /// Core Text brings the other one along. Looked up here, so that building needs no files of Apple's.
    fn find(name: &std::ffi::CStr) -> usize {
        static OPEN: std::sync::Once = std::sync::Once::new();
        OPEN.call_once(|| unsafe {
            libc::dlopen(c"/System/Library/Frameworks/CoreText.framework/CoreText".as_ptr(), libc::RTLD_LAZY | libc::RTLD_GLOBAL);
        });
        let at = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) } as usize;
        assert!(at != 0, "{name:?}");
        at
    }
    macro_rules! from_system {
        ($(fn $name:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {$(
            #[allow(non_snake_case)]
            unsafe fn $name($($a: $t),*) $(-> $r)? {
                static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
                let at = *AT.get_or_init(|| find(std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()).unwrap()));
                let call: unsafe extern "C" fn($($t),*) $(-> $r)? = std::mem::transmute(at);
                call($($a),*)
            }
        )*};
    }
    from_system! {
        fn CFRelease(v: Ref);
        fn CFArrayGetCount(v: Ref) -> isize;
        fn CFArrayGetValueAtIndex(v: Ref, i: isize) -> Ref;
        fn CFStringGetLength(v: Ref) -> isize;
        fn CFStringGetCString(v: Ref, to: *mut u8, room: isize, encoding: u32) -> bool;
        fn CFDictionaryCreate(a: Ref, keys: *const Ref, values: *const Ref, n: isize, k: *const c_void, v: *const c_void) -> Ref;
        fn CFURLCreateFromFileSystemRepresentation(a: Ref, path: *const u8, length: isize, folder: bool) -> Ref;
        fn CTFontManagerCopyAvailableFontFamilyNames() -> Ref;
        fn CTFontManagerRegisterFontsForURL(url: Ref, scope: u32, error: *mut Ref) -> bool;
        fn CTFontManagerUnregisterFontsForURL(url: Ref, scope: u32, error: *mut Ref) -> bool;
        fn CTFontDescriptorCreateWithAttributes(v: Ref) -> Ref;
        fn CTFontDescriptorCopyAttribute(d: Ref, name: Ref) -> Ref;
        fn CTFontDescriptorCopyLocalizedAttribute(d: Ref, name: Ref, language: *mut Ref) -> Ref;
    }
    /// What the system hands over, given back at the end.
    struct Own(Ref);
    impl Drop for Own {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }
    unsafe fn text(v: Ref) -> String {
        if v.is_null() {
            return String::new();
        }
        let mut raw = vec![0u8; CFStringGetLength(v) as usize * 4 + 1];
        if !CFStringGetCString(v, raw.as_mut_ptr(), raw.len() as isize, 0x0800_0100) {
            return String::new();
        }
        raw.truncate(raw.iter().position(|b| *b == 0).unwrap_or(0));
        String::from_utf8(raw).unwrap_or_default()
    }
    unsafe fn items(v: &Own) -> Vec<Ref> {
        if v.0.is_null() { Vec::new() } else { (0..CFArrayGetCount(v.0)).map(|i| CFArrayGetValueAtIndex(v.0, i)).collect() }
    }
    pub fn all() -> Vec<Font> {
        unsafe {
            let (of_family, of_languages) = (*(find(c"kCTFontFamilyNameAttribute") as *const Ref), *(find(c"kCTFontLanguagesAttribute") as *const Ref));
            let (keys, values) = (find(c"kCFTypeDictionaryKeyCallBacks") as Ref, find(c"kCFTypeDictionaryValueCallBacks") as Ref);
            let names = Own(CTFontManagerCopyAvailableFontFamilyNames());
            items(&names).into_iter().filter_map(|name| {
                let family = text(name);
                // Those with a dot belong to the system alone.
                if family.is_empty() || family.starts_with('.') {
                    return None;
                }
                let about = Own(CFDictionaryCreate(null(), &of_family, &name, 1, keys, values));
                let font = Own(CTFontDescriptorCreateWithAttributes(about.0));
                let shown = text(Own(CTFontDescriptorCopyLocalizedAttribute(font.0, of_family, std::ptr::null_mut())).0);
                let languages = Own(CTFontDescriptorCopyAttribute(font.0, of_languages));
                let chinese = items(&languages).into_iter().any(|l| text(l).starts_with("zh"));
                Some(Font { name: if shown.is_empty() { family.clone() } else { shown }, family, chinese, names: Vec::new() })
            }).collect()
        }
    }
    pub fn file(path: &Path, on: bool) {
        let raw = path.as_os_str().as_bytes();
        unsafe {
            let url = Own(CFURLCreateFromFileSystemRepresentation(null(), raw.as_ptr(), raw.len() as isize, false));
            if !url.0.is_null() {
                // 1: for this process.
                if on { CTFontManagerRegisterFontsForURL(url.0, 1, std::ptr::null_mut()) } else { CTFontManagerUnregisterFontsForURL(url.0, 1, std::ptr::null_mut()) };
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;

    pub fn all() -> Vec<Font> {
        let Ok(out) = std::process::Command::new("fc-list").args(["--format", "%{family}\t%{lang}\n"]).output() else { return Vec::new() };
        String::from_utf8_lossy(&out.stdout).lines().filter_map(|line| {
            let (names, languages) = line.split_once('\t')?;
            let mut names = names.split(',').map(str::trim);
            let family = names.next().filter(|n| !n.is_empty())?.to_owned();
            let name = names.find(|n| !n.is_ascii()).unwrap_or(&family).to_owned();
            Some(Font { family, name, chinese: languages.split('|').any(|l| l.starts_with("zh")), names: Vec::new() })
        }).collect()
    }
    pub fn file(_: &Path, _: bool) {}
}

#[test]
fn this_computer_has_fonts() {
    let all = installed();
    // A server may have none.
    if cfg!(any(windows, target_os = "macos")) {
        assert!(all.len() > 5, "{all:?}");
        assert!(all.iter().any(|f| f.chinese));
        assert!(all.iter().all(|f| !f.name.is_empty() && !f.family.starts_with(['@', '.'])));
    }
}
