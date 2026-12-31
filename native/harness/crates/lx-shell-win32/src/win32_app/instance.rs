//! One window per library: a second start hands its links to the first one. Also the registration of
//! `lxmusic://` links and of song files with Windows.
use super::*;
use windows_sys::Win32::System::{DataExchange::COPYDATASTRUCT, Registry::*};

pub(super) const ID: &str = "integration.links";
pub(super) const CLASS: &str = "LXMusicAppleV3Shell";
const MARK: &str = "LXMusicLibrary";
const KIND: usize = 0x4c58;

/// A number for the folder with the library, so copies with other data stay apart.
fn library() -> HANDLE {
    let place = lx_runtime::store::path().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
    let sum = place.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    (sum as usize | 1) as HANDLE
}
pub(super) unsafe fn mark(h: HWND) {
    SetPropW(h, wide(MARK).as_ptr(), library());
}
unsafe fn window() -> Option<HWND> {
    let (class, prop, own) = (wide(CLASS), wide(MARK), library());
    let mut h = null_mut();
    loop {
        h = FindWindowExW(null_mut(), h, class.as_ptr(), null());
        if h.is_null() || GetPropW(h, prop.as_ptr()) == own {
            return (!h.is_null()).then_some(h);
        }
    }
}
/// Whether a running window took over what this start was for.
pub fn hand_over(links: &[String]) -> bool {
    use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
    unsafe {
        // Held by the thread with the window until the program ends.
        let first = CreateMutexW(null(), 0, wide(&format!("LXMusic-{:x}", library() as usize)).as_ptr());
        let start = std::time::Instant::now();
        let h = loop {
            // The other start may have no window yet, or be on its way out.
            if first.is_null() || matches!(WaitForSingleObject(first, 30), WAIT_OBJECT_0 | WAIT_ABANDONED) || start.elapsed().as_secs() > 8 {
                return false;
            }
            if let Some(h) = window() {
                break h;
            }
            // The other start is still asking how to begin.
            let asking = FindWindowW(wide(start::CLASS).as_ptr(), null());
            if !asking.is_null() && GetPropW(asking, wide(MARK).as_ptr()) == library() {
                SetForegroundWindow(asking);
                return true;
            }
        };
        let mut process = 0;
        GetWindowThreadProcessId(h, &mut process);
        AllowSetForegroundWindow(process);
        let text = wide(&links.join("\n"));
        let data = COPYDATASTRUCT { dwData: KIND, cbData: (text.len() * 2) as u32, lpData: text.as_ptr() as *mut _ };
        let mut answer = 0;
        SendMessageTimeoutW(h, WM_COPYDATA, 0, &data as *const _ as isize, SMTO_ABORTIFHUNG, 5000, &mut answer);
        answer != 0
    }
}
/// Another start sent something. Reads it while the sender waits; the work comes afterwards.
pub(super) unsafe fn received(h: HWND, data: isize) -> bool {
    let data = &*(data as *const COPYDATASTRUCT);
    if data.dwData != KIND || data.lpData.is_null() || data.cbData > 200_000 {
        return false;
    }
    let text = std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2);
    let text = String::from_utf16_lossy(text);
    WAITING.with_borrow_mut(|w| w.push(text.trim_end_matches('\0').to_owned()));
    PostMessageW(h, EVENT, 0, 0);
    true
}
/// The page in a browser asks for the window. Whether there is one.
pub fn bring() -> bool {
    unsafe { window().is_some_and(|h| PostMessageW(h, EVENT, 1, 0) != 0) }
}
/// The program shall end.
pub fn end() {
    unsafe { _ = window().is_some_and(|h| PostMessageW(h, EVENT, 2, 0) != 0) }
}
/// With 1 only the window is wanted, with 2 its end.
pub(super) const EVENT: u32 = WM_APP + 7;
thread_local! {static WAITING: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };}
pub(super) unsafe fn arrived(h: HWND) {
    for text in WAITING.take() {
        let links: Vec<String> = text.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect();
        if links.is_empty() || !links.iter().all(|l| lx_contract::quiet_link(l)) {
            tray::come(h);
        }
        start(h, links);
    }
}
pub(super) const TIMER: usize = 11;
thread_local! {static SONGS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };}
/// What a start of the program was for. Songs play at once, folders are only added.
pub(super) unsafe fn start(h: HWND, links: Vec<String>) {
    // Only files come with a whole path. A search may end in `.mp3` too.
    let song = |l: &String| std::path::Path::new(l).is_absolute() && std::path::Path::new(l).extension().is_some_and(|e| lx_contract::SONG_FILES.iter().any(|s| e.eq_ignore_ascii_case(s)));
    let (songs, rest): (Vec<_>, Vec<_>) = links.into_iter().partition(song);
    if !rest.is_empty() {
        open(h, rest);
    }
    if !songs.is_empty() {
        // Explorer starts the program once for each chosen song, one after the other.
        SONGS.with_borrow_mut(|all| all.extend(songs));
        SetTimer(h, TIMER, 300, None);
    }
}
pub(super) unsafe fn gathered(h: HWND) {
    KillTimer(h, TIMER);
    let paths = SONGS.take();
    if !paths.is_empty() {
        tray::run(h, KernelCommand::ImportLocalPaths { paths, play: true });
        show(h, "library");
    }
}
/// Links, commands, songs, custom sources and folders, from the command line or dropped on the window.
pub(super) unsafe fn open(h: HWND, links: Vec<String>) {
    let (mut songs, mut page) = (Vec::new(), None);
    for link in links {
        let lower = link.to_lowercase();
        if let Some(command) = link.strip_prefix('{').and_then(|_| serde_json::from_str(&link).ok()) {
            tray::run(h, command);
        } else if lower.starts_with("lxmusic://") || lower.starts_with("-search=") || lower.starts_with("-play=") {
            page = lx_contract::link_page(&link).or(page);
            tray::run(h, KernelCommand::OpenLink { link });
        } else if lower.ends_with(".js") {
            tray::run(h, KernelCommand::ImportLxSourceScript { path: link });
            page = Some("sources");
        } else if lower.ends_with(".lrc") || lower.ends_with(".txt") {
            // For the playing song.
            tray::run(h, finder::command(lx_contract::LyricFinderAction::Import { path: link }));
        } else {
            songs.push(link);
        }
    }
    if !songs.is_empty() {
        tray::run(h, KernelCommand::ImportLocalPaths { paths: songs, play: false });
        page = Some("library");
    }
    if let Some(page) = page {
        show(h, page);
    }
}
unsafe fn show(h: HWND, page: &str) {
    STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.page = page.into();
            st.prev_page = page.into();
            st.scroll_y = 0;
            st.popover = ActivePopover::None;
        }
    });
    InvalidateRect(h, null(), 0);
}

fn command() -> String {
    format!("\"{}\" \"%1\"", std::env::current_exe().unwrap_or_default().display())
}
unsafe fn write(key: &str, name: Option<&str>, value: &str) -> bool {
    let mut open = null_mut();
    if RegCreateKeyExW(HKEY_CURRENT_USER, wide(key).as_ptr(), 0, null(), 0, KEY_WRITE, null(), &mut open, null_mut()) != 0 {
        return false;
    }
    let (name, value) = (name.map(wide), wide(value));
    let done = RegSetValueExW(open, name.as_ref().map_or(null(), |n| n.as_ptr()), 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) == 0;
    RegCloseKey(open);
    done
}
unsafe fn read(key: &str) -> String {
    read_value(key, None)
}
unsafe fn read_value(key: &str, name: Option<&str>) -> String {
    let name = name.map(wide);
    let mut text = vec![0u16; 2048];
    let mut size = (text.len() * 2) as u32;
    if RegGetValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), name.as_ref().map_or(null(), |n| n.as_ptr()), RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast(), &mut size) != 0 {
        return String::new();
    }
    String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)])
}
/// Registers this program for a kind of link, or takes the registration back when it is ours.
unsafe fn register(scheme: &str, on: bool) -> bool {
    let root = format!("Software\\Classes\\{scheme}");
    let place = format!("{root}\\shell\\open\\command");
    let ours = read(&place) == command();
    match (on, ours) {
        (true, true) | (false, false) => true,
        (true, false) => write(&root, None, "URL:LX Music") && write(&root, Some("URL Protocol"), "") && write(&place, None, &command()),
        (false, true) => RegDeleteTreeW(HKEY_CURRENT_USER, wide(&root).as_ptr()) == 0,
    }
}
const NAME: &str = "LXMusicNative";
const LISTED: &str = "Software\\RegisteredApplications";
/// Where the user makes this program the usual one for songs. Windows lets nobody else do it. Windows 11 goes to
/// the entry of this program, Windows 10 to the list.
pub(super) const DEFAULTS: &str = "ms-settings:defaultapps?registeredAppUser=LXMusicNative";
/// The same for files: this program is offered in 打开方式 and in the settings of Windows.
unsafe fn register_files(name: &str, endings: &[&str], on: bool) -> bool {
    let (class, home) = (format!("{name}.Song"), format!("Software\\{name}"));
    let (root, place) = (format!("Software\\Classes\\{class}"), format!("Software\\Classes\\{class}\\shell\\open\\command"));
    let ours = read(&place) == command();
    let abilities = format!("{home}\\Capabilities");
    // Written last, so with it everything is there.
    if !on && !ours || on && ours && read_value(LISTED, Some(name)) == abilities {
        return true;
    }
    let with = |ending: &str| format!("Software\\Classes\\.{ending}\\OpenWithProgids");
    let done = if on {
        let icon = format!("\"{}\",0", std::env::current_exe().unwrap_or_default().display());
        write(&root, None, "LX Music 歌曲")
            && write(&format!("{root}\\DefaultIcon"), None, &icon)
            && write(&format!("{root}\\shell\\open"), Some("MultiSelectModel"), "Player")
            && write(&place, None, &command())
            && write(&abilities, Some("ApplicationName"), "LX Music")
            && write(&abilities, Some("ApplicationDescription"), "LX Music 原生版")
            && write(&abilities, Some("ApplicationIcon"), &icon)
            && endings.iter().all(|e| write(&format!("{abilities}\\FileAssociations"), Some(&format!(".{e}")), &class) && write(&with(e), Some(&class), ""))
            && write(LISTED, Some(name), &abilities)
    } else {
        for e in endings {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(&with(e)).as_ptr(), wide(&class).as_ptr());
        }
        RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(LISTED).as_ptr(), wide(name).as_ptr());
        RegDeleteTreeW(HKEY_CURRENT_USER, wide(&home).as_ptr());
        RegDeleteTreeW(HKEY_CURRENT_USER, wide(&root).as_ptr()) == 0
    };
    windows_sys::Win32::UI::Shell::SHChangeNotify(0x0800_0000, 0, null(), null());
    done
}
thread_local! {static KNOWN: std::cell::Cell<[Option<bool>; 2]> = const { std::cell::Cell::new([None; 2]) };}
/// Keeps the registrations in step with the settings. Whoever never asked for them is left alone.
pub(super) unsafe fn follow(h: HWND, links: bool, files: bool) {
    let before = KNOWN.replace([Some(links), Some(files)]);
    let new = |i: usize, wanted: bool| before[i] != Some(wanted) && (wanted || before[i].is_some());
    let link_trouble = new(0, links) && !register("lxmusic", links);
    let file_trouble = new(1, files) && !register_files(NAME, &lx_contract::SONG_FILES, files);
    let trouble = match (link_trouble, file_trouble) {
        (true, _) => "无法登记 lxmusic:// 链接",
        (_, true) => "无法登记歌曲文件的打开方式",
        _ => return,
    };
    if let Some(k) = tray::kernel() {
        k.lock().unwrap().set_notice(trouble);
    }
    InvalidateRect(h, null(), 0);
}

#[test]
fn links_are_registered_and_taken_back() {
    unsafe {
        let place = "Software\\Classes\\lxmusic-check\\shell\\open\\command";
        assert!(register("lxmusic-check", true));
        assert_eq!(read(place), command());
        // Another program took it over, so it stays.
        assert!(write(place, None, "other") && register("lxmusic-check", false));
        assert_eq!(read(place), "other");
        assert!(register("lxmusic-check", true) && register("lxmusic-check", false));
        assert_eq!(read(place), "");
    }
}
#[test]
fn files_are_registered_and_taken_back() {
    unsafe {
        let (name, endings) = ("LXMusicCheck", ["lxcheck"]);
        let class = "Software\\Classes\\LXMusicCheck.Song";
        assert!(register_files(name, &endings, true));
        assert_eq!(read(&format!("{class}\\shell\\open\\command")), command());
        // Another program took it over, so it stays.
        assert!(write(&format!("{class}\\shell\\open\\command"), None, "other") && register_files(name, &endings, false));
        assert_eq!(read(&format!("{class}\\shell\\open\\command")), "other");
        assert!(register_files(name, &endings, true));
        // Half of it is missing: the next start writes it again.
        RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(LISTED).as_ptr(), wide(name).as_ptr());
        assert!(register_files(name, &endings, true) && read_value(LISTED, Some(name)).ends_with("Capabilities"));
        assert!(register_files(name, &endings, false));
        assert_eq!(read_value(LISTED, Some(name)), "");
        assert_eq!(read(class), "");
        let mut open = null_mut();
        assert_ne!(RegOpenKeyExW(HKEY_CURRENT_USER, wide("Software\\LXMusicCheck").as_ptr(), 0, KEY_READ, &mut open), 0);
        RegDeleteTreeW(HKEY_CURRENT_USER, wide("Software\\Classes\\.lxcheck").as_ptr());
    }
}
