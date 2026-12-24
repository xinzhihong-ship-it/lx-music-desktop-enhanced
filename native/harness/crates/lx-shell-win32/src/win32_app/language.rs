//! Texts of the window in the chosen language. `draw_text` and the menus look every text up here;
//! names of songs, lyrics and comments are drawn with `draw_plain`.
use super::*;
use lx_contract::{lang, LanguageDto};
use std::borrow::Cow;

#[derive(Default)]
struct Chosen {
    of: Option<Arc<LanguageDto>>,
    words: Option<lang::Language>,
}
thread_local! { static CHOSEN: RefCell<Chosen> = RefCell::default(); }

fn system() -> &'static str {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut name = [0u16; 85];
    let count = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    lang::nearest(&String::from_utf16_lossy(&name[..(count.max(1) - 1) as usize]))
}
/// Whether the texts are different from now on.
pub(super) fn follow(new: &Arc<LanguageDto>) -> bool {
    CHOSEN.with(|c| {
        let mut now = c.borrow_mut();
        if now.of.as_ref().is_some_and(|old| Arc::ptr_eq(old, new) || old == new) {
            return false;
        }
        let base = if new.base == "auto" { system() } else { &new.base };
        *now = Chosen { of: Some(new.clone()), words: lang::Language::open(base, &new.strings) };
        true
    })
}
pub(super) fn say(text: &str) -> Cow<'_, str> {
    if let Some(new) = own::renamed(text) {
        return Cow::Owned(new);
    }
    CHOSEN.with(|c| match c.borrow().words.as_ref().and_then(|w| w.say(text)) {
        Some(new) => Cow::Owned(new.to_string()),
        None => Cow::Borrowed(text),
    })
}
/// How wide a text of the interface is.
pub(super) unsafe fn width(dc: HDC, font: HFONT, text: &str) -> i32 {
    typography::width(dc, font, &say(text))
}
