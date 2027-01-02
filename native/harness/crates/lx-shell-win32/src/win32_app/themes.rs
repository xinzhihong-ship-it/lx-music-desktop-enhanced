//! The picture behind the window, light and dark of the system, and the themes in the settings.
use super::kit::*;
use super::*;
use lx_contract::{AppearanceAction, Artwork, ThemeCardDto, ThemeTokens};
use serde_json::json;

const TILE: i32 = 112;
const GAP: i32 = 12;
const HEIGHT: i32 = 104;

/// The window without its content: the picture, covered by the background colour as far as wanted.
#[derive(Default)]
pub(super) struct Backdrop {
    /// Only this colour, while a video lies behind it.
    plain: Option<String>,
    source: String,
    picture: Option<Artwork>,
    /// Its middle colour.
    middle: Option<String>,
    drawn: String,
    canvas: canvas::Canvas,
    dc: HDC,
    /// Behind the lyrics page: blurred by this much, and under the colour of that page.
    soft: Option<(u32, Artwork)>,
    lyrics_drawn: String,
    lyrics: canvas::Canvas,
}
pub(super) unsafe fn prepare(st: &mut UiState, snap: &KernelSnapshot, dc: HDC, w: i32, h: i32) {
    let th = &snap.theme;
    if th.picture.is_empty() {
        st.backdrop = Default::default();
        return;
    }
    if lx_contract::moving(&th.picture).is_some() {
        // Laid under the finished window by `motion`.
        let base = st.motion.base.map_or(th.bg_canvas.clone(), |v| lx_contract::mix(&format!("#{v:02X}{v:02X}{v:02X}"), &th.bg_canvas, th.dim as f32 / 100.));
        st.backdrop = Backdrop { plain: Some(base), ..Default::default() };
        return;
    }
    st.backdrop.plain = None;
    let source = format!("{}|{}", snap.appearance.active, th.picture);
    if st.backdrop.source != source {
        let raw = st.kernel.lock().unwrap().theme_picture(&snap.appearance.active);
        st.backdrop.picture = raw.and_then(|raw| lx_runtime::media::window_picture(&raw)).map(|image| {
            let (width, height) = image.dimensions();
            let mut bgra = image.into_raw();
            bgra.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            Artwork { width, height, bgra }
        });
        st.backdrop.middle = st.backdrop.picture.as_ref().map(lx_contract::middle);
        st.backdrop.soft = None;
        st.backdrop.source = source;
        st.backdrop.drawn.clear();
    }
    if !snap.layout.lyric_through(th) || snap.layout.lyric_blur == 0 {
        // As large as the window: not kept for nothing.
        (st.backdrop.soft, st.backdrop.lyrics) = Default::default();
        st.backdrop.lyrics_drawn.clear();
    }
    let drawn = format!("{w}x{h} {} {}", th.bg_canvas, th.dim);
    let b = &mut st.backdrop;
    let Some(picture) = b.picture.as_ref().filter(|_| b.drawn != drawn) else { return };
    b.dc = b.canvas.get(dc, w, h);
    b.drawn = drawn;
    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(b.dc, &mut g);
    if !g.is_null() {
        let all = rc(0, 0, w, h);
        draw_picture(g, picture, all, 0., true);
        gp_round_rect(g, all, 0., Some(argb(&th.bg_canvas, (th.dim as u32 * 255 / 100) as u8)), None);
        GdipDeleteGraphics(g);
    }
}
impl Backdrop {
    /// Nothing but one colour lies behind the pages.
    pub fn plain(&self) -> bool {
        self.plain.is_none() && (self.picture.is_none() || self.dc.is_null())
    }
}
/// The ground of a part of the window. `cover` is how much of the picture its colour hides.
pub(super) unsafe fn ground(st: &UiState, dc: HDC, g: *mut GpGraphics, r: RECT, color: &str, cover: u8) {
    if let Some(plain) = &st.backdrop.plain {
        fill_solid(dc, r, colorref(plain));
        if cover > 0 && !g.is_null() {
            gp_round_rect(g, r, 0., Some(argb(color, cover)), None);
        }
        return;
    }
    if st.backdrop.picture.is_none() || st.backdrop.dc.is_null() || g.is_null() {
        fill_solid(dc, r, colorref(color));
        return;
    }
    BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, st.backdrop.dc, r.left, r.top, SRCCOPY);
    if cover > 0 {
        gp_round_rect(g, r, 0., Some(argb(color, cover)), None);
    }
}
/// The ground of the lyrics page where its own colour lets the picture through. False when it does not.
pub(super) unsafe fn lyrics(st: &mut UiState, snap: &KernelSnapshot, dc: HDC, g: *mut GpGraphics, r: RECT) -> bool {
    let (l, th) = (&snap.layout, &snap.theme);
    if !l.lyric_through(th) {
        return false;
    }
    let cover = ((100 - l.lyric_clear) * 255 / 100) as u8;
    let b = &mut st.backdrop;
    let (w, h) = b.canvas.size();
    let Some(picture) = b.picture.as_ref().filter(|_| l.lyric_blur > 0 && b.plain.is_none() && w > 0) else {
        ground(st, dc, g, r, &l.lyric_back, cover);
        return true;
    };
    let drawn = format!("{w}x{h} {} {} {} {cover} {} {}", b.source, th.bg_canvas, th.dim, l.lyric_back, l.lyric_blur);
    if b.lyrics_drawn != drawn {
        if b.soft.as_ref().is_none_or(|s| s.0 != l.lyric_blur) {
            let Some((width, height, bgra)) = lx_runtime::media::soften_points(picture.width, picture.height, &picture.bgra, l.lyric_blur) else { return false };
            b.soft = Some((l.lyric_blur, Artwork { width, height, bgra }));
        }
        let to = b.lyrics.get(dc, w, h);
        let mut own: *mut GpGraphics = null_mut();
        GdipCreateFromHDC(to, &mut own);
        if own.is_null() {
            return false;
        }
        let all = rc(0, 0, w, h);
        draw_picture(own, &b.soft.as_ref().unwrap().1, all, 0., true);
        gp_round_rect(own, all, 0., Some(argb(&th.bg_canvas, (th.dim as u32 * 255 / 100) as u8)), None);
        gp_round_rect(own, all, 0., Some(argb(&l.lyric_back, cover)), None);
        GdipDeleteGraphics(own);
        b.lyrics_drawn = drawn;
    }
    let from = b.lyrics.get(dc, w, h);
    BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, from, r.left, r.top, SRCCOPY);
    true
}
/// The layout with the colour that is really seen on the lyrics page, for whatever has to be read on it.
pub(super) fn seen(st: &UiState, snap: &KernelSnapshot) -> lx_contract::LayoutTokens {
    let mut l = snap.layout.clone();
    l.lyric_back = l.lyric_seen(&snap.theme, st.backdrop.middle.as_deref());
    l
}
/// Cards let a little of a picture through.
pub(super) fn card_alpha(th: &ThemeTokens) -> u8 {
    if th.picture.is_empty() { 255 } else { 208 }
}

/// Whether Windows shows programs dark, or its taskbar.
pub(super) fn system_dark(taskbar: bool) -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let (mut light, mut size) = (1u32, 4u32);
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(if taskbar { "SystemUsesLightTheme" } else { "AppsUseLightTheme" }).as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut light as *mut u32 as *mut _, &mut size) };
    light == 0
}
pub(super) fn tell(kernel: &Mutex<Kernel>) {
    let _ = kernel.lock().unwrap().execute(act(AppearanceAction::System { dark: system_dark(false) }));
}

pub(super) fn act(action: AppearanceAction) -> KernelCommand {
    KernelCommand::Appearance { action }
}
pub(super) fn edit(theme: serde_json::Value) -> KernelCommand {
    act(AppearanceAction::Edit { theme })
}

fn columns(width: i32) -> i32 {
    ((width - 32 + GAP) / (TILE + GAP)).max(1)
}
/// Height of the row with `count` themes in a card this wide, both unscaled.
pub(super) fn height(count: usize, width: i32) -> i32 {
    (count as i32 + columns(width) - 1) / columns(width) * HEIGHT + 20
}
pub(super) unsafe fn tiles(p: &mut Pane, r: RECT, themes: &[ThemeCardDto], active: &str, halves: Option<(String, String)>) {
    let th = p.th;
    let count = columns((r.right - r.left) * 96 / p.st.dpi);
    // The tiles share the whole width.
    let step = (r.right - r.left - p.px(32) + p.px(GAP)) / count;
    let wide = step - p.px(GAP);
    for (i, theme) in themes.iter().enumerate() {
        let (col, row) = (i as i32 % count, i as i32 / count);
        let tile = rc(r.left + p.px(16) + col * step, r.top + p.px(16 + row * HEIGHT), wide, p.px(HEIGHT - 16));
        if !p.visible(&tile) {
            continue;
        }
        let on = match &halves {
            Some((light, dark)) => *light == theme.id || *dark == theme.id,
            None => theme.id == active,
        };
        let view = rc(tile.left, tile.top, wide, p.px(64));
        if on {
            let ring = rc(view.left - p.px(3), view.top - p.px(3), wide + p.px(6), p.px(70));
            p.fill(ring, 12, None, Some(argb(&th.accent, 255)));
            p.fill(RECT { left: ring.left + 1, top: ring.top + 1, right: ring.right - 1, bottom: ring.bottom - 1 }, 12, None, Some(argb(&th.accent, 255)));
        }
        // A window in small: sidebar, a few lines, a button.
        let line = p.hairline();
        p.fill(view, 8, Some(argb(&theme.canvas, 255)), Some(line));
        p.fill(rc(view.left + 1, view.top + 1, p.px(32), p.px(64) - 2), 7, Some(argb(&theme.sidebar, 255)), None);
        let ink = if theme.dark { "#FFFFFF" } else { "#000000" };
        for (n, (x, w)) in [(8, 17), (8, 13), (8, 15)].into_iter().enumerate() {
            let color = if n == 0 { argb(&theme.accent, 255) } else { argb(ink, 50) };
            p.fill(rc(view.left + p.px(x), view.top + p.px(12 + n as i32 * 12), p.px(w), p.px(4)), 2, Some(color), None);
        }
        for (n, w) in [44, 60, 52].into_iter().enumerate() {
            p.fill(rc(view.left + p.px(42), view.top + p.px(12 + n as i32 * 12), p.px(w), p.px(4)), 2, Some(argb(ink, if n == 0 { 110 } else { 46 })), None);
        }
        p.fill(rc(view.left + p.px(42), view.top + p.px(47), p.px(24), p.px(9)), 4, Some(argb(&theme.accent, 255)), None);
        if theme.picture {
            p.text(CAPTION, rc(view.right - p.px(34), view.bottom - p.px(22), p.px(28), p.px(18)), "图", if theme.dark { "#BBBBBB" } else { "#777777" }, RIGHT);
        }
        if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&tile, x, y)) && !on {
            p.fill(view, 8, None, Some(argb(&th.text_muted, 200)));
        }
        let mut name = theme.name.clone();
        if let Some((light, dark)) = &halves {
            if *light == theme.id {
                name = format!("浅 · {name}");
            } else if *dark == theme.id {
                name = format!("深 · {name}");
            }
        }
        p.text(CAPTION, rc(tile.left, view.bottom + p.px(4), wide, p.px(18)), &name, if on { &th.accent } else { &th.text_secondary }, CENTER);
        p.hit(tile, HitAction::Run(act(AppearanceAction::Use { id: theme.id.clone() })));
    }
}

pub(super) unsafe fn rename(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let now = snap.appearance.themes.iter().find(|t| t.id == snap.appearance.active).map(|t| t.name.clone()).unwrap_or_default();
    if let Some(name) = form::ask(h, "主题名称", &now) {
        tray::run(h, act(AppearanceAction::Rename { name }));
    }
}
pub(super) unsafe fn pick_picture(h: HWND) {
    if let Some(path) = pick_single_file(h, "选择背景", "图片和视频\0*.jpg;*.jpeg;*.png;*.webp;*.gif;*.mp4;*.m4v;*.mov;*.webm\0\0", false, "") {
        tray::run(h, act(AppearanceAction::Picture { path }));
    }
}
pub(super) unsafe fn remove(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let Some(theme) = snap.appearance.themes.iter().find(|t| t.id == snap.appearance.active && t.own) else { return };
    if form::show(h, &format!("删除「{}」？", theme.name), "主题文件会移到插件目录的 .removed 文件夹。", "删除", vec![], &|_| Result::Ok(())).is_some() {
        tray::run(h, act(AppearanceAction::Remove { id: theme.id.clone() }));
    }
}
fn shown<'a>(th: &'a ThemeTokens, key: &str) -> &'a str {
    match key {
        "bg_canvas" => &th.bg_canvas,
        "bg_sidebar" => &th.bg_sidebar,
        "text_primary" => &th.text_primary,
        _ => &th.accent,
    }
}
/// Asks for the code of one colour of the theme in use.
pub(super) unsafe fn code(h: HWND, key: &str) {
    let Some(snap) = picked::state() else { return };
    if let Some(text) = form::ask(h, "颜色代码", &shown(&snap.theme, key).to_uppercase()) {
        // What is no colour the player refuses, and says so.
        tray::run(h, edit(json!({ key: lx_contract::read_hex(&text).unwrap_or(text) })));
    }
}
/// The colour dialog for one field of the theme in use.
pub(super) unsafe fn color(h: HWND, key: &str) {
    let Some(snap) = picked::state() else { return };
    if let Some(hex) = desk::pick_color(h, shown(&snap.theme, key)) {
        tray::run(h, edit(json!({ key: hex })));
    }
}
