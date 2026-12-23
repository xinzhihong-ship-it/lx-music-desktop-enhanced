//! Simplified to traditional characters, one by one.

/// The text has the same length in bytes, so places in it stay valid. Otherwise it is returned as it was.
#[cfg(windows)]
pub fn traditional(text: &str) -> String {
    use windows_sys::Win32::Globalization::{LCMapStringEx, LCMAP_TRADITIONAL_CHINESE};
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() || text.is_ascii() {
        return text.into();
    }
    let locale: Vec<u16> = "zh-CN\0".encode_utf16().collect();
    let mut out = vec![0u16; wide.len()];
    let count = unsafe {
        LCMapStringEx(locale.as_ptr(), LCMAP_TRADITIONAL_CHINESE, wide.as_ptr(), wide.len() as i32, out.as_mut_ptr(), out.len() as i32, std::ptr::null(), std::ptr::null(), 0)
    };
    match String::from_utf16(&out[..count.max(0) as usize]) {
        Ok(new) if new.len() == text.len() => new,
        _ => text.into(),
    }
}
#[cfg(not(windows))]
pub use table::traditional;

/// What Windows knows by itself, for the other systems. Made with it, see `vendor/chinese`.
#[cfg(any(not(windows), test))]
pub(crate) mod table {
    use std::{collections::HashMap, sync::OnceLock};

    pub fn traditional(text: &str) -> String {
        static MAP: OnceLock<HashMap<char, char>> = OnceLock::new();
        if text.is_ascii() {
            return text.into();
        }
        let map = MAP.get_or_init(|| {
            let mut all = include_str!("../vendor/chinese/traditional.txt").trim_end().chars();
            std::iter::from_fn(|| Some((all.next()?, all.next()?))).collect()
        });
        text.chars().map(|c| map.get(&c).copied().unwrap_or(c)).collect()
    }
    /// Numbers by their value, then Latin letters, then Chinese in the order of pinyin.
    pub fn collation(text: &str) -> Vec<u8> {
        static PLACES: OnceLock<HashMap<char, u16>> = OnceLock::new();
        let places = PLACES.get_or_init(|| include_str!("../vendor/chinese/order.txt").trim_end().chars().zip(0..).collect());
        let mut out = Vec::new();
        let mut rest = text.chars().take(256).flat_map(narrow).peekable();
        while let Some(c) = rest.next() {
            if c.is_ascii_digit() {
                let mut number = String::from(c);
                while let Some(d) = rest.next_if(char::is_ascii_digit) {
                    number.push(d);
                }
                let number = number.trim_start_matches('0');
                out.extend([2, number.len() as u8]);
                out.extend(number.bytes());
            } else if let Some(place) = places.get(&c) {
                out.push(5);
                out.extend(place.to_be_bytes());
            } else {
                // Signs, letters, everything else.
                out.push(if c.is_ascii_alphabetic() { 3 } else if c.is_alphanumeric() { 4 } else { 1 });
                out.extend((c as u32).to_be_bytes());
            }
        }
        out
    }
    /// Small letters, without the full width of Chinese typesetting.
    fn narrow(c: char) -> impl Iterator<Item = char> {
        let c = match c {
            '\u{3000}' => ' ',
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            _ => c,
        };
        c.to_lowercase()
    }
}

#[test]
fn characters_change_places_do_not() {
    for traditional in [traditional, table::traditional] {
        assert_eq!(traditional("爱在西元前，Love 听 🎵"), "愛在西元前，Love 聽 🎵");
        assert_eq!(traditional(""), "");
    }
}
