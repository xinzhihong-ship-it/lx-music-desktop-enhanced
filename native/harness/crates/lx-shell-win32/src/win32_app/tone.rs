//! What the layout says about covers: the colour behind the top of the first page and of lists, the colour of
//! icons, and the pictures of lists.
use super::*;
use kit::Pane;
use lx_contract::{mix, PlaylistSummary};
use windows_sys::Win32::Graphics::Gdi::StretchDIBits;

/// Where the colour came from, and what it is in dark and light themes.
pub(super) type Known = (String, Option<[String; 2]>);

/// The picture of the list on screen: its own, or that of its first song that has one.
pub(super) fn cover(snap: &KernelSnapshot) -> &str {
    let own = snap.playlists.iter().find(|l| l.id == snap.active_playlist_id).map_or("", |l| &l.cover);
    if own.is_empty() { snap.tracks.iter().map(|t| t.cover.as_str()).find(|c| !c.is_empty()).unwrap_or_default() } else { own }
}
/// The colour for the page on screen and how strong it is. The last one stays while the next cover loads.
pub(super) fn of(st: &mut UiState, snap: &KernelSnapshot) -> Option<(String, f32)> {
    let home = st.page == "home";
    if snap.layout.cover_tint == 0 || !home && st.page != "library" {
        return None;
    }
    let (key, art) = if home && snap.playback.current_track.is_some() {
        (snap.artwork.as_ref().map_or(String::new(), |a| format!("{:p}", Arc::as_ptr(a))), snap.artwork.clone())
    } else {
        let cover = if home { snap.recent.first().map_or("", |t| &t.cover) } else { cover(snap) };
        (cover.to_owned(), if st.tone.0 == cover { None } else { covers::any(cover).or_else(|| covers::get(cover, 48)) })
    };
    if st.tone.0 != key && (art.is_some() || key.is_empty()) {
        st.tone = (key, art.map(|a| lx_contract::tones(&a)));
    }
    let pair = st.tone.1.as_ref()?;
    Some((pair[usize::from(!snap.theme.dark)].clone(), snap.layout.cover_tint as f32 / 100.))
}
/// All of `r` in the colour, for what lies above the page.
pub(super) unsafe fn plate(st: &UiState, dc: HDC, g: *mut GpGraphics, r: RECT, canvas: &str, (color, part): &(String, f32)) {
    if st.backdrop.plain() {
        fill_solid(dc, r, colorref(&mix(canvas, color, *part)));
    } else if !g.is_null() {
        gp_round_rect(g, r, 0., Some(argb(color, (part * 255.) as u8)), None);
    }
}
/// The colour from the top of `r` to nothing at its foot, only within `view`. One column is worked out and drawn
/// as wide as the page, which costs next to nothing.
pub(super) unsafe fn fade(st: &UiState, dc: HDC, g: *mut GpGraphics, r: RECT, view: RECT, canvas: &str, (color, part): &(String, f32)) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 || r.bottom <= view.top {
        return;
    }
    if !st.backdrop.plain() {
        if !g.is_null() {
            GdipSetClipRectI(g, view.left, view.top, view.right - view.left, view.bottom - view.top, CombineModeReplace);
            gp_grad_round_rect(g, r, 0., argb(color, (part * 255.) as u8), argb(color, 0), LinearGradientModeVertical, None);
            GdipResetClip(g);
        }
        return;
    }
    let (from, to) = (lx_contract::parse_hex_rgb(canvas), lx_contract::parse_hex_rgb(color));
    let column: Vec<u32> = (0..h).map(|y| {
        let part = part * (1. - y as f32 / h as f32);
        let one = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * part).round() as u32;
        one(from.0, to.0) << 16 | one(from.1, to.1) << 8 | one(from.2, to.2)
    }).collect();
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (1, -h);
    (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, view.left, view.top, view.right, view.bottom);
    StretchDIBits(dc, r.left, r.top, w, h, 0, 0, 1, h, column.as_ptr().cast(), &info, DIB_RGB_COLORS, SRCCOPY);
    RestoreDC(dc, saved);
}

/// The colour of icons.
pub(super) fn ink(snap: &KernelSnapshot) -> &str {
    match snap.layout.icons.as_str() {
        "" => &snap.theme.accent,
        "quiet" => &snap.theme.text_muted,
        own => own,
    }
}
/// The sign and the colours of the lists every player has.
pub(super) fn sign(id: &str) -> Option<(AppleIcon, u32)> {
    Some(match id {
        "native:favorites" => (AppleIcon::HeartFull, 0xfff8426a),
        "native:history" => (AppleIcon::Clock, 0xff3a75f0),
        "native:queue" => (AppleIcon::Queue, 0xfff8903a),
        "local:all" => (AppleIcon::Local, 0xff2bb293),
        "native:default" => (AppleIcon::Phones, 0xff8255f0),
        _ => return None,
    })
}
pub(super) unsafe fn face(p: &mut Pane, r: RECT, l: &PlaylistSummary, seed: usize, radius: i32) {
    let Some((icon, color)) = sign(&l.id) else { return p.art(r, &l.cover, seed, radius) };
    p.fill(r, radius, Some(color), None);
    if !p.g.is_null() {
        draw_apple_icon(p.g, (r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2., (r.right - r.left) as f32 * 0.42, icon, 0xffffffff);
    }
}

#[test]
fn a_list_without_a_cover_shows_that_of_a_song() {
    let mut snap = KernelSnapshot { active_playlist_id: "a".into(), ..Default::default() };
    let song = |cover: &str| serde_json::from_value::<lx_contract::Track>(serde_json::json!({ "id": "", "title": "", "artist": "", "album": "", "duration_sec": 0, "source_plugin": "", "quality": "", "liked": false, "cover": cover })).unwrap();
    snap.tracks = vec![song(""), song("https://x/1"), song("https://x/2")].into();
    assert_eq!(cover(&snap), "https://x/1");
    snap.tracks = Default::default();
    assert_eq!(cover(&snap), "");
}
