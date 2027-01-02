//! What the Swift part calls, see `ios/LXMusic/Core.h`. Texts that are given out go back to `lx_free`.
use crate::Places;
use lx_runtime::inline_video::{self, Reply};
use std::ffi::{c_char, CStr, CString};
use std::panic::catch_unwind;
use std::path::PathBuf;
use std::time::Duration;

unsafe fn text(s: *const c_char) -> String {
    if s.is_null() { String::new() } else { CStr::from_ptr(s).to_string_lossy().into_owned() }
}
fn give(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).unwrap_or_default().into_raw()
}
/// An error of the program must not end the app without a word. Swift reads `!` as an error.
fn answer(work: impl FnOnce() -> Result<String, String> + std::panic::UnwindSafe) -> *mut c_char {
    let done = catch_unwind(work).unwrap_or_else(|_| Err("程序内部错误，详情见日志".into()));
    give(done.unwrap_or_else(|e| format!("!{e}")))
}

#[no_mangle]
unsafe extern "C" fn lx_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}
#[no_mangle]
unsafe extern "C" fn lx_start(data: *const c_char, cache: *const c_char, home: *const c_char, music: *const c_char) -> *mut c_char {
    let [data, cache, home, music] = [data, cache, home, music].map(|s| PathBuf::from(text(s)));
    answer(|| crate::start(&Places { data: &data, cache: &cache, home: &home, music: &music }))
}
#[no_mangle]
unsafe extern "C" fn lx_act(command: *const c_char) -> *mut c_char {
    let command = text(command);
    answer(|| crate::act(&command))
}
#[no_mangle]
unsafe extern "C" fn lx_sound(on: bool) -> *mut c_char {
    answer(|| crate::sound(on))
}
/// NULL when nothing changed for `limit` milliseconds.
#[no_mangle]
extern "C" fn lx_state(limit: u32, fresh: bool) -> *mut c_char {
    let got = catch_unwind(|| crate::state(Duration::from_millis(limit.into()), fresh)).ok().flatten();
    got.map_or(std::ptr::null_mut(), |v| give(v.to_string()))
}
/// Red, green, blue and full cover of every point. It goes back to `lx_free_cover` with its size.
#[no_mangle]
unsafe extern "C" fn lx_cover(width: *mut u32, height: *mut u32) -> *mut u8 {
    let Some((w, h, points)) = catch_unwind(crate::cover).ok().flatten() else { return std::ptr::null_mut() };
    (*width, *height) = (w, h);
    Box::into_raw(points.into_boxed_slice()).cast()
}
#[no_mangle]
unsafe extern "C" fn lx_free_cover(points: *mut u8, size: usize) {
    if !points.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(points, size)));
    }
}
#[no_mangle]
unsafe extern "C" fn lx_browse(id: *const c_char) -> *mut c_char {
    let id = text(id);
    give(serde_json::Value::Array(catch_unwind(|| crate::browse(&id)).unwrap_or_default()).to_string())
}
#[no_mangle]
unsafe extern "C" fn lx_play(id: *const c_char) -> *mut c_char {
    let id = text(id);
    answer(|| crate::play(&id))
}
/// `name\npath\nname\npath…`
#[no_mangle]
unsafe extern "C" fn lx_folders(all: *const c_char) {
    let all = text(all);
    let lines: Vec<&str> = all.lines().collect();
    crate::folders(lines.chunks_exact(2).map(|p| (p[0].to_owned(), p[1].into())).collect());
}
/// One text for each line, in the language of the interface.
#[no_mangle]
unsafe extern "C" fn lx_say(locale: *const c_char, texts: *const c_char) -> *mut c_char {
    let (locale, texts) = (text(locale), text(texts));
    give(catch_unwind(|| crate::say(&locale, &texts.lines().collect::<Vec<_>>()).join("\n")).unwrap_or(texts.clone()))
}
#[no_mangle]
extern "C" fn lx_stop() {
    let _ = catch_unwind(crate::stop);
}

// Session material never goes through lx_act, the app log or the web API.
type VideoReply = extern "C" fn(*const c_char, *const c_char, *const u8, usize, bool);

// Wait off the main thread, with no kernel lock held. Only the player thread may
// acknowledge a pause. A stale request must not pause a later song.
#[no_mangle]
unsafe extern "C" fn lx_inline_pause_music(session: *const c_char, browser: bool) -> bool {
    let id = text(session);
    catch_unwind(|| {
        let Ok(phone) = crate::phone() else { return false; };
        let limit = Duration::from_secs(1);
        let until = std::time::Instant::now() + limit;
        let ack = crate::hold(&phone.kernel).pause_local(browser, move || {
            std::time::Instant::now() < until && inline_video::current(&id)
        });
        ack.is_some_and(|rx| {
            rx.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).is_ok()
                && std::time::Instant::now() < until
        })
    }).unwrap_or(false)
}

#[no_mangle]
unsafe extern "C" fn lx_inline_available(page: *const c_char) -> bool {
    catch_unwind(|| inline_video::available(&text(page))).unwrap_or(false)
}

#[no_mangle]
unsafe extern "C" fn lx_inline_open(page: *const c_char, session: *const c_char, reference: *const c_char, protected: bool, reply: VideoReply) -> bool {
    catch_unwind(|| {
        inline_video::open(&text(page), &text(session), &text(reference), protected, move |id, result| {
            let Ok(id) = CString::new(id) else { return };
            if let Reply::Source(url, key) = result {
                if let Ok(url) = CString::new(url) {
                    return reply(id.as_ptr(), url.as_ptr(), key.as_ptr(), key.len(), false);
                }
            }
            reply(id.as_ptr(), std::ptr::null(), std::ptr::null(), 0, matches!(result, Reply::Revoked));
        })
    }).unwrap_or(false)
}

#[no_mangle]
unsafe extern "C" fn lx_inline_allows(session: *const c_char, host: *const c_char) -> bool {
    catch_unwind(|| inline_video::allows(&text(session), &text(host))).unwrap_or(false)
}

#[no_mangle]
unsafe extern "C" fn lx_inline_close(session: *const c_char) {
    let _ = catch_unwind(|| inline_video::close(&text(session)));
}
