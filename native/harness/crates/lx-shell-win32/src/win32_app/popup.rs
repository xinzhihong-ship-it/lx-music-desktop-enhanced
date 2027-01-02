//! Menus drawn by the player instead of by Windows: round, with pictures, nested ones at the side.
use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_DOWN, VK_END, VK_HOME, VK_LBUTTON, VK_LEFT, VK_RBUTTON, VK_RIGHT, VK_SPACE, VK_UP};

const CLASS: &str = "LXMusicMenu";
/// Room around the menu for its shadow.
const EDGE: i32 = 16;
const PAD: i32 = 5;
const ROW: i32 = 31;
const RULE: i32 = 11;
const HEAD: i32 = 54;
const RED: &str = "#FF453A";

pub(super) enum What {
    Line,
    /// A text that cannot be chosen.
    Note,
    /// The song the menu is about: artist, cover, and which colours stand in for one.
    Head(String, String, usize),
    /// What the menu gives back.
    Do(usize),
    Sub(Vec<Row>),
}
pub(super) struct Row {
    pub text: String,
    pub mark: Option<bool>,
    /// The picture, as in `menu-icons.tsv`.
    pub icon: Option<&'static str>,
    pub what: What,
    /// Takes something away.
    pub risky: bool,
}
impl Row {
    pub fn new(text: &str, what: What) -> Self {
        let icon = if matches!(what, What::Do(_) | What::Sub(_)) { icon(text) } else { None };
        let risky = matches!(what, What::Do(_)) && ["删除", "清空", "从歌单移除", "从本地音乐移除", "从播放列表移除"].iter().any(|n| text.starts_with(n));
        Self { text: text.into(), mark: None, icon, what, risky }
    }
    fn height(&self) -> i32 {
        match self.what { What::Line => RULE, What::Head(..) => HEAD, _ => ROW }
    }
    fn live(&self) -> bool {
        matches!(self.what, What::Do(_) | What::Sub(_))
    }
}
fn icons() -> impl Iterator<Item = (&'static str, &'static str)> {
    lx_contract::MENU_ICONS.lines().filter_map(|l| l.split_once('\t'))
}
pub(super) fn icon(text: &str) -> Option<&'static str> {
    icons().find(|(names, _)| names.split(',').any(|n| text.starts_with(n))).map(|i| i.1)
}
/// The picture beside the name of a list.
pub(super) fn songs() -> Option<&'static str> {
    icons().next().map(|i| i.1)
}

/// The parts of SVG the pictures use: paths, circles and round rectangles, 24 wide.
pub(super) unsafe fn draw_svg(g: *mut GpGraphics, svg: &str, x: f32, y: f32, size: f32, color: u32) {
    let (mut pen, mut brush) = (null_mut(), null_mut());
    let k = size / 24.;
    if GdipCreatePen1(color, 1.8 * k, UnitPixel, &mut pen) != 0 {
        return;
    }
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    GdipSetPenLineJoin(pen, LineJoinRound);
    GdipCreateSolidFill(color, &mut brush);
    for part in svg.split('<').skip(1) {
        let of = |name: &str| part.split_once(&format!(" {name}=\"")).and_then(|(_, rest)| rest.split_once('"')).map(|r| r.0);
        let n = |name: &str| of(name).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.);
        let mut path = null_mut();
        if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
            continue;
        }
        if part.starts_with("path") {
            trace(path, of("d").unwrap_or_default(), &|px, py| (x + px * k, y + py * k));
        } else if part.starts_with("circle") {
            let r = n("r");
            GdipAddPathEllipse(path, x + (n("cx") - r) * k, y + (n("cy") - r) * k, 2. * r * k, 2. * r * k);
        } else if part.starts_with("rect") {
            let (l, t, w, h, r) = (x + n("x") * k, y + n("y") * k, n("width") * k, n("height") * k, n("rx") * k * 2.);
            for (cx, cy, from) in [(l, t, 180.), (l + w - r, t, 270.), (l + w - r, t + h - r, 0.), (l, t + h - r, 90.)] {
                GdipAddPathArc(path, cx, cy, r, r, from, 90.);
            }
            GdipClosePathFigure(path);
        }
        if of("fill") == Some("currentColor") && !brush.is_null() {
            GdipFillPath(g, brush.cast(), path);
        }
        GdipDrawPath(g, pen, path);
        GdipDeletePath(path);
    }
    GdipDeletePen(pen);
    if !brush.is_null() {
        GdipDeleteBrush(brush.cast());
    }
}
/// Commands and numbers of a path.
fn words(d: &str) -> Vec<(char, Vec<f32>)> {
    let mut out: Vec<(char, Vec<f32>)> = Vec::new();
    let mut number = String::new();
    let end = |number: &mut String, out: &mut Vec<(char, Vec<f32>)>| {
        if let (std::result::Result::Ok(n), Some(last)) = (number.parse(), out.last_mut()) {
            last.1.push(n);
        }
        number.clear();
    };
    for c in d.chars() {
        match c {
            'a'..='z' | 'A'..='Z' => {
                end(&mut number, &mut out);
                out.push((c, vec![]));
            }
            '-' => {
                end(&mut number, &mut out);
                number.push(c);
            }
            '.' if number.contains('.') => {
                end(&mut number, &mut out);
                number.push(c);
            }
            '0'..='9' | '.' => number.push(c),
            _ => end(&mut number, &mut out),
        }
    }
    end(&mut number, &mut out);
    out
}
unsafe fn trace(path: *mut GpPath, d: &str, to: &dyn Fn(f32, f32) -> (f32, f32)) {
    let (mut x, mut y, mut start, mut bend) = (0f32, 0f32, (0f32, 0f32), None::<(f32, f32)>);
    let line = |a: (f32, f32), b: (f32, f32)| {
        let (a, b) = (to(a.0, a.1), to(b.0, b.1));
        GdipAddPathLine(path, a.0, a.1, b.0, b.1);
    };
    let curve = |a: (f32, f32), b: (f32, f32), c: (f32, f32), e: (f32, f32)| {
        let [a, b, c, e] = [a, b, c, e].map(|p| to(p.0, p.1));
        GdipAddPathBezier(path, a.0, a.1, b.0, b.1, c.0, c.1, e.0, e.1);
    };
    for (c, n) in words(d) {
        let rel = c.is_ascii_lowercase();
        let count = match c.to_ascii_uppercase() { 'M' | 'L' => 2, 'H' | 'V' => 1, 'C' => 6, 'S' => 4, 'A' => 7, _ => 0 };
        if count == 0 {
            GdipClosePathFigure(path);
            (x, y) = start;
            continue;
        }
        for (i, v) in n.chunks_exact(count).enumerate() {
            let (ox, oy) = if rel { (x, y) } else { (0., 0.) };
            let from = (x, y);
            let mut next = None;
            match c.to_ascii_uppercase() {
                'M' if i == 0 => {
                    GdipStartPathFigure(path);
                    (x, y) = (ox + v[0], oy + v[1]);
                    start = (x, y);
                }
                'M' | 'L' => {
                    (x, y) = (ox + v[0], oy + v[1]);
                    line(from, (x, y));
                }
                'H' => {
                    x = ox + v[0];
                    line(from, (x, y));
                }
                'V' => {
                    y = oy + v[0];
                    line(from, (x, y));
                }
                'C' => {
                    let (b, c) = ((ox + v[0], oy + v[1]), (ox + v[2], oy + v[3]));
                    (x, y) = (ox + v[4], oy + v[5]);
                    curve(from, b, c, (x, y));
                    next = Some(c);
                }
                'S' => {
                    let b = bend.map_or(from, |b| (2. * from.0 - b.0, 2. * from.1 - b.1));
                    let c = (ox + v[0], oy + v[1]);
                    (x, y) = (ox + v[2], oy + v[3]);
                    curve(from, b, c, (x, y));
                    next = Some(c);
                }
                _ => {
                    (x, y) = (ox + v[5], oy + v[6]);
                    arc(from, (x, y), v[0], v[3] != 0., v[4] != 0., &curve);
                }
            }
            bend = next;
        }
    }
}
/// Round arcs only. As curves of at most a quarter each.
fn arc(a: (f32, f32), b: (f32, f32), r: f32, large: bool, sweep: bool, curve: &dyn Fn((f32, f32), (f32, f32), (f32, f32), (f32, f32))) {
    let (hx, hy) = ((a.0 - b.0) / 2., (a.1 - b.1) / 2.);
    let half = hx.hypot(hy);
    if half == 0. {
        return;
    }
    let r = r.max(half);
    let far = (r * r - half * half).max(0.).sqrt() / half * if large == sweep { -1. } else { 1. };
    let (cx, cy) = ((a.0 + b.0) / 2. + far * hy, (a.1 + b.1) / 2. - far * hx);
    let from = (a.1 - cy).atan2(a.0 - cx);
    let mut turn = (b.1 - cy).atan2(b.0 - cx) - from;
    let full = std::f32::consts::TAU;
    if sweep && turn < 0. {
        turn += full;
    } else if !sweep && turn > 0. {
        turn -= full;
    }
    let parts = (turn.abs() / (full / 4.) - 1e-3).ceil().max(1.) as usize;
    let step = turn / parts as f32;
    let k = 4. / 3. * (step / 4.).tan() * r;
    for i in 0..parts {
        let (s1, c1) = (from + step * i as f32).sin_cos();
        let (s2, c2) = (from + step * (i + 1) as f32).sin_cos();
        let (p, q) = ((cx + r * c1, cy + r * s1), (cx + r * c2, cy + r * s2));
        curve(p, (p.0 - k * s1, p.1 + k * c1), (q.0 + k * s2, q.1 - k * c2), q);
    }
}

/// The mark in front of what is chosen.
pub(super) unsafe fn check(g: *mut GpGraphics, x: f32, middle: f32, size: f32, color: u32) {
    draw_svg(g, "<path d=\"m5 12.500 4.500 4.500L19 7.500\"/>", x, middle - size / 2., size, color);
}
/// A little lighter or darker than what lies below.
pub(super) fn shade(dark: bool, alpha: u8) -> u32 {
    if dark { argb_rgb(255, 255, 255, alpha) } else { argb_rgb(0, 0, 0, alpha) }
}

struct Pane {
    hwnd: HWND,
    rows: Vec<Row>,
    /// On the screen, without the shadow.
    place: RECT,
    /// How far the entries are pushed up.
    scroll: i32,
    content: i32,
    over: Option<usize>,
    /// The entry whose menu is open at the side.
    open: Option<usize>,
    alpha: u8,
}
struct Menu {
    panes: Vec<Pane>,
    theme: lx_contract::ThemeTokens,
    fonts: [HFONT; 8],
    dpi: i32,
    /// Fades in.
    soft: bool,
    /// Since when the mouse is on another entry.
    since: Option<std::time::Instant>,
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE { MA_NOACTIVATE as LRESULT } else { DefWindowProcW(h, msg, wparam, lparam) }
}

impl Menu {
    fn px(&self, v: i32) -> i32 {
        s(v, self.dpi)
    }
    /// `from`: the entry this one belongs to.
    unsafe fn open(&mut self, rows: Vec<Row>, beside: Option<RECT>, at: POINT, side: Option<RECT>, owner: HWND) {
        // No rule at an end, and never two.
        let mut kept: Vec<Row> = Vec::new();
        for row in rows {
            if !matches!(row.what, What::Line) || kept.last().is_some_and(|l| !matches!(l.what, What::Line)) {
                kept.push(row);
            }
        }
        while kept.last().is_some_and(|l| matches!(l.what, What::Line)) {
            kept.pop();
        }
        // A picture here and there looks lost.
        if kept.iter().filter(|r| r.icon.is_some()).count() * 2 <= kept.iter().filter(|r| r.live()).count() {
            kept.iter_mut().for_each(|r| r.icon = None);
        }
        let dc = GetDC(null_mut());
        let widest = kept.iter().map(|r| language::width(dc, self.fonts[kit::SMALL], &r.text)).max().unwrap_or(0);
        ReleaseDC(null_mut(), dc);
        let room = self.left(&kept) + self.px(16 + if kept.iter().any(|r| matches!(r.what, What::Sub(_))) { 20 } else { 0 });
        let w = (widest + room).clamp(self.px(if kept.iter().any(|r| r.icon.is_some()) { 188 } else { 120 }), self.px(340));
        let content = kept.iter().map(|r| self.px(r.height())).sum::<i32>() + self.px(2 * PAD);
        let mut screen: MONITORINFO = std::mem::zeroed();
        screen.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut screen);
        let (area, gap) = (screen.rcWork, self.px(8));
        let mut most = area.bottom - area.top - 2 * gap;
        let (x, y) = if let Some(r) = side {
            let p = self.panes.last().unwrap().place;
            let lap = self.px(3);
            (if p.right - lap + w + gap <= area.right { p.right - lap } else { p.left - w + lap }, r.top - self.px(PAD))
        } else if let Some(r) = beside {
            let x = if r.left + w + gap <= area.right { r.left } else { r.right - w };
            let (below, above) = (area.bottom - r.bottom - gap * 2, r.top - area.top - gap * 2);
            if content <= below || below >= above {
                most = below;
                (x, r.bottom + self.px(5))
            } else {
                most = above;
                (x, r.top - self.px(5) - content.min(above))
            }
        } else {
            (if at.x + 2 + w + gap <= area.right { at.x + 2 } else { at.x - w }, at.y + 2)
        };
        let h = content.min(most.max(self.px(80)));
        let place = rc(x.min(area.right - w - gap).max(area.left + gap), y.min(area.bottom - h - gap).max(area.top + gap), w, h);
        let class = wide(CLASS);
        let style = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let hwnd = CreateWindowExW(style, class.as_ptr(), wide("LX Music").as_ptr(), WS_POPUP, 0, 0, 10, 10, owner, null_mut(), GetModuleHandleW(null()), null());
        // The chosen one of a long list is on screen at once.
        let chosen = kept.iter().position(|r| r.mark == Some(true));
        let above = kept.iter().take(chosen.unwrap_or(0)).map(|r| self.px(r.height())).sum::<i32>();
        let scroll = (above - h / 2).clamp(0, content - h);
        self.panes.push(Pane { hwnd, rows: kept, place, scroll, content, over: None, open: None, alpha: 255 });
        let last = self.panes.len() - 1;
        if side.is_none() && self.soft {
            for alpha in [70, 140, 200] {
                self.panes[last].alpha = alpha;
                self.draw(last);
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
            self.panes[last].alpha = 255;
        }
        self.draw(last);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    /// Where the texts begin.
    fn left(&self, rows: &[Row]) -> i32 {
        self.px(PAD + 10 + if rows.iter().any(|r| r.mark.is_some()) { 20 } else { 0 } + if rows.iter().any(|r| r.icon.is_some()) { 26 } else { 0 })
    }
    /// The place of an entry, from the corner of the menu.
    fn rect(&self, pane: &Pane, row: usize) -> RECT {
        let y = self.px(PAD) - pane.scroll + pane.rows[..row].iter().map(|r| self.px(r.height())).sum::<i32>();
        rc(self.px(PAD), y, pane.place.right - pane.place.left - self.px(2 * PAD), self.px(pane.rows[row].height()))
    }
    fn under(&self, pane: &Pane, x: i32, y: i32) -> Option<usize> {
        let (w, h) = (pane.place.right - pane.place.left, pane.place.bottom - pane.place.top);
        (x >= 0 && x < w && y >= 0 && y < h).then(|| (0..pane.rows.len()).find(|i| pane.rows[*i].live() && pt_in(&self.rect(pane, *i), x, y))).flatten()
    }
    unsafe fn draw(&self, index: usize) {
        let pane = &self.panes[index];
        let th = &self.theme;
        let (edge, w, h) = (self.px(EDGE), pane.place.right - pane.place.left, pane.place.bottom - pane.place.top);
        let size = (w + 2 * edge, h + 2 * edge);
        let Some(surface) = desk::Surface::new(size.0, size.1) else { return };
        let body = rc(edge, edge, w, h);
        let radius = self.px(14) as f32;
        let left = edge + self.left(&pane.rows);
        let marks = pane.rows.iter().any(|r| r.mark.is_some());
        let shade = |a: u8| shade(th.dark, a);
        let at = |i: usize| {
            let r = self.rect(pane, i);
            RECT { left: r.left + edge, right: r.right + edge, top: r.top + edge, bottom: r.bottom + edge }
        };
        let seen = |r: &RECT| r.bottom > body.top && r.top < body.bottom;
        let (mut image, mut g) = (null_mut(), null_mut());
        if GdipCreateBitmapFromScan0(size.0, size.1, size.0 * 4, 0xe200b, surface.bits.cast(), &mut image) == 0 {
            if GdipGetImageGraphicsContext(image.cast(), &mut g) == 0 {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
                for i in (1..=6).rev() {
                    let (grow, down) = (self.px(2 * i) - self.px(1), self.px(3));
                    let r = RECT { left: body.left - grow, top: body.top - grow + down, right: body.right + grow, bottom: body.bottom + grow + down.min(edge - grow) };
                    gp_round_rect(g, r, radius + grow as f32, Some(argb_rgb(0, 0, 0, if th.dark { 7 } else { 4 })), None);
                }
                gp_round_rect(g, body, radius, Some(argb(&th.bg_surface, 255)), None);
                GdipSetClipRectI(g, body.left, body.top, w, h, CombineModeReplace);
                for (i, row) in pane.rows.iter().enumerate() {
                    let r = at(i);
                    if !seen(&r) {
                        continue;
                    }
                    let middle = (r.top + r.bottom) as f32 / 2.;
                    match &row.what {
                        What::Line => gp_round_rect(g, rc(r.left + self.px(10), middle as i32, r.right - r.left - self.px(20), 1), 0., Some(shade(28)), None),
                        What::Head(_, cover, seed) => {
                            let art = rc(r.left + self.px(8), r.top + self.px(4), self.px(38), self.px(38));
                            let round = self.px(6) as f32;
                            if !covers::get(cover, self.px(38)).is_some_and(|a| draw_picture(g, &a, art, round, true)) {
                                draw_apple_art(g, surface.dc, self.fonts[kit::CAPTION], art, *seed, "", round);
                            }
                            gp_round_rect(g, rc(r.left + self.px(10), r.bottom - self.px(5), r.right - r.left - self.px(20), 1), 0., Some(shade(28)), None);
                        }
                        _ => {
                            if pane.over == Some(i) || pane.open == Some(i) {
                                let fill = if row.risky { argb(RED, 34) } else { shade(if th.dark { 30 } else { 20 }) };
                                gp_round_rect(g, r, self.px(9) as f32, Some(fill), None);
                            }
                            let color = argb(if row.risky { RED } else { &th.text_secondary }, 255);
                            let mut x = (r.left + self.px(10)) as f32;
                            if marks {
                                if row.mark == Some(true) {
                                    check(g, x - self.px(2) as f32, middle, self.px(16) as f32, argb(&th.accent, 255));
                                }
                                x += self.px(20) as f32;
                            }
                            if let Some(svg) = row.icon {
                                draw_svg(g, svg, x - self.px(1) as f32, middle - self.px(9) as f32, self.px(18) as f32, color);
                            }
                            if matches!(row.what, What::Sub(_)) {
                                draw_svg(g, "<path d=\"m9.500 6 6 6-6 6\"/>", (r.right - self.px(20)) as f32, middle - self.px(7) as f32, self.px(14) as f32, argb(&th.text_muted, 255));
                            }
                        }
                    }
                }
                if pane.content > h {
                    let track = h - self.px(12);
                    let size = (track * h / pane.content).max(self.px(24));
                    let y = body.top + self.px(6) + (track - size) * pane.scroll / (pane.content - h);
                    gp_round_rect(g, rc(body.right - self.px(5), y, self.px(3), size), self.px(2) as f32, Some(shade(70)), None);
                }
                GdipResetClip(g);
                gp_round_rect(g, body, radius, None, Some(shade(34)));
                GdipDeleteGraphics(g);
            }
            GdipDisposeImage(image.cast());
        }
        // Texts of GDI have no transparency. All of them lie on the opaque body.
        IntersectClipRect(surface.dc, body.left, body.top + self.px(2), body.right, body.bottom - self.px(2));
        for (i, row) in pane.rows.iter().enumerate() {
            let r = at(i);
            if !seen(&r) {
                continue;
            }
            match &row.what {
                What::Line => {}
                What::Head(note, ..) => {
                    let x = r.left + self.px(56);
                    draw_plain(surface.dc, self.fonts[kit::SMALL], rc(x, r.top + self.px(3), r.right - self.px(8) - x, self.px(21)), &row.text, colorref(&th.text_primary), kit::LEFT);
                    draw_plain(surface.dc, self.fonts[kit::CAPTION], rc(x, r.top + self.px(24), r.right - self.px(8) - x, self.px(18)), note, colorref(&th.text_muted), kit::LEFT);
                }
                what => {
                    let end = r.right - self.px(if matches!(what, What::Sub(_)) { 22 } else { 8 });
                    draw_text(surface.dc, self.fonts[kit::SMALL], RECT { left, right: end, ..r }, &row.text, colorref(match what { What::Note => &th.text_muted, _ if row.risky => RED, _ => &th.text_primary }), kit::LEFT);
                }
            }
        }
        GdiFlush();
        let (from, to) = ((body.left + self.px(11)) as usize, (body.right - self.px(6)) as usize);
        let pixels = surface.pixels();
        for y in body.top + 1..body.bottom - 1 {
            let row = (y * size.0) as usize;
            pixels[row + from..row + to].iter_mut().for_each(|p| *p |= 0xFF00_0000);
        }
        let to = POINT { x: pane.place.left - edge, y: pane.place.top - edge };
        let extent = SIZE { cx: size.0, cy: size.1 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: pane.alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(pane.hwnd, null_mut(), &to, &extent, surface.dc, &POINT::default(), 0, &blend, ULW_ALPHA);
    }
    unsafe fn cut(&mut self, depth: usize) {
        while self.panes.len() > depth {
            DestroyWindow(self.panes.pop().unwrap().hwnd);
        }
        if let Some(last) = self.panes.last_mut() {
            if last.open.take().is_some() {
                self.draw(self.panes.len() - 1);
            }
        }
    }
    unsafe fn point(&mut self, index: usize, row: Option<usize>) {
        if self.panes[index].over != row {
            self.panes[index].over = row;
            self.since = Some(std::time::Instant::now());
            self.draw(index);
        }
    }
    /// Opens what is below the entry the mouse is on, and closes what is not.
    unsafe fn follow(&mut self, index: usize, owner: HWND) {
        let pane = &self.panes[index];
        if pane.open == pane.over && pane.over.is_some() {
            return;
        }
        self.cut(index + 1);
        let pane = &mut self.panes[index];
        let Some(row) = pane.over else { return };
        let What::Sub(items) = &mut pane.rows[row].what else { return };
        // It is given back when the menu at the side closes; copying costs little and is simpler.
        let items: Vec<Row> = items.iter().map(Row::again).collect();
        pane.open = Some(row);
        let place = pane.place;
        let r = self.rect(&self.panes[index], row);
        let r = RECT { left: r.left + place.left, right: r.right + place.left, top: r.top + place.top, bottom: r.bottom + place.top };
        self.draw(index);
        self.open(items, None, POINT { x: place.left, y: r.top }, Some(r), owner);
    }
    unsafe fn step(&mut self, forward: bool, from: Option<usize>) {
        let index = self.panes.len() - 1;
        let count = self.panes[index].rows.len();
        if !self.panes[index].rows.iter().any(Row::live) {
            return;
        }
        let mut row = from.unwrap_or(if forward { count - 1 } else { 0 });
        loop {
            row = if forward { (row + 1) % count } else { (row + count - 1) % count };
            if self.panes[index].rows[row].live() {
                break;
            }
        }
        let r = self.rect(&self.panes[index], row);
        let pane = &mut self.panes[index];
        let h = pane.place.bottom - pane.place.top;
        pane.scroll = (pane.scroll + (r.bottom + 6 - h).max(0) - (6 - r.top).max(0)).clamp(0, pane.content - h);
        pane.over = Some(row);
        self.since = None;
        self.draw(index);
    }
}
impl Row {
    fn again(&self) -> Row {
        let what = match &self.what {
            What::Line => What::Line,
            What::Note => What::Note,
            What::Head(a, b, c) => What::Head(a.clone(), b.clone(), *c),
            What::Do(n) => What::Do(*n),
            What::Sub(items) => What::Sub(items.iter().map(Row::again).collect()),
        };
        Row { text: self.text.clone(), mark: self.mark, icon: self.icon, what, risky: self.risky }
    }
}

/// Shows a menu at the mouse, or below the button that was pressed, until something is chosen. Returns
/// the number of that, 0 for nothing.
pub(super) unsafe fn show(h: HWND, rows: Vec<Row>) -> usize {
    open(h, rows, true)
}
/// For something outside of the window, such as the picture beside the clock: always at the mouse. What the mouse was
/// over in the window before has nothing to do with it.
pub(super) unsafe fn show_outside(h: HWND, rows: Vec<Row>) -> usize {
    open(h, rows, false)
}
unsafe fn open(h: HWND, rows: Vec<Row>, inside: bool) -> usize {
    let Some(kernel) = tray::kernel() else { return 0 };
    let theme = kernel.lock().unwrap_or_else(|e| e.into_inner()).snapshot("Windows").theme.clone();
    let mut at = POINT::default();
    GetCursorPos(&mut at);
    let look = STATE.with(|c| {
        let mut cell = c.try_borrow_mut().ok()?;
        let st = cell.as_mut()?;
        // Rows of songs and lists are too large to stand below; there it opens at the mouse.
        let mut p = at;
        ScreenToClient(h, &mut p);
        let main = inside && GetParent(st.search_hwnd) == h;
        if main {
            if st.popover != ActivePopover::OnlineImportModal && st.popover != ActivePopover::None {
                st.popover = ActivePopover::None;
                InvalidateRect(h, null(), 0);
            }
            if let Some((x, y)) = st.hover_pt {
                p = POINT { x, y };
            }
        }
        let small = |r: &RECT| r.right - r.left < s(200, st.dpi) && r.bottom - r.top < s(44, st.dpi);
        let button = main.then(|| st.hits.iter().rev().find(|b| pt_in(&b.rect, p.x, p.y))).flatten().filter(|b| small(&b.rect) && !matches!(b.action, HitAction::PlayTrack(_) | HitAction::OpenPlaylist(_)));
        ClientToScreen(h, &mut p);
        Some((st.fonts, st.dpi, button.map(|b| b.rect), !st.still, p))
    });
    let Some((fonts, dpi, button, soft, at)) = look else { return 0 };
    let beside = button.map(|r| {
        let mut a = POINT { x: r.left, y: r.top };
        ClientToScreen(h, &mut a);
        rc(a.x, a.y, r.right - r.left, r.bottom - r.top)
    });
    let class = wide(CLASS);
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: GetModuleHandleW(null()), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
    RegisterClassW(&wc);
    let mut menu = Menu { panes: vec![], theme, fonts, dpi, soft, since: None };
    SetForegroundWindow(h);
    let mut front = GetForegroundWindow();
    menu.open(rows, beside, at, None, h);
    if menu.panes[0].rows.is_empty() {
        menu.cut(0);
        return 0;
    }
    let clock = SetTimer(menu.panes[0].hwnd, 1, 50, None);
    let root = menu.panes[0].hwnd;
    let mut chosen = 0;
    // The press that opened it may still last.
    let mut released = false;
    let mut msg: MSG = std::mem::zeroed();
    'all: while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let edge = menu.px(EDGE);
        let here = menu.panes.iter().position(|p| p.hwnd == msg.hwnd);
        let (x, y) = (msg.lParam as i16 as i32 - edge, (msg.lParam >> 16) as i16 as i32 - edge);
        match msg.message {
            WM_TIMER if msg.hwnd == root => {
                // Between two windows there may be none for a moment, and ours may come a little late.
                let now = GetForegroundWindow();
                if now == h || front.is_null() {
                    front = now;
                } else if (now != front && !now.is_null()) || IsWindow(h) == 0 {
                    break;
                }
                let mut p = POINT::default();
                GetCursorPos(&mut p);
                let down = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| GetAsyncKeyState(*k as i32) < 0);
                if released && down && !menu.panes.iter().any(|m| pt_in(&m.place, p.x, p.y)) {
                    break;
                }
                released |= !down;
                // On the way to the entries at the side the mouse may cross others for a moment.
                let last = menu.panes.len() - 1;
                let wait = if menu.panes.iter().any(|p| p.open.is_some()) { 200 } else { 90 };
                if menu.since.is_some_and(|t| t.elapsed().as_millis() >= wait) {
                    menu.since = None;
                    // Of the menus that lie over each other the last one counts.
                    let index = (0..=last).rev().find(|i| pt_in(&menu.panes[*i].place, p.x, p.y)).or(menu.panes.iter().position(|p| p.over.is_some() && p.over != p.open));
                    if let Some(index) = index.filter(|i| menu.panes[*i].over.is_some()) {
                        menu.follow(index, h);
                    }
                }
            }
            WM_MOUSEMOVE => {
                if let Some(index) = here {
                    let row = menu.under(&menu.panes[index], x, y);
                    // Leaving to the side keeps the way that led there.
                    if row.is_some() || index == menu.panes.len() - 1 {
                        menu.point(index, row);
                    }
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let Some(index) = here else { continue };
                let Some(row) = menu.under(&menu.panes[index], x, y) else { continue };
                menu.point(index, Some(row));
                match menu.panes[index].rows[row].what {
                    What::Do(n) => {
                        chosen = n;
                        break;
                    }
                    _ => menu.follow(index, h),
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_LBUTTONDBLCLK => {
                // The shadow does not belong to the menu.
                if !here.is_some_and(|i| { let p = menu.panes[i].place; x >= 0 && y >= 0 && x < p.right - p.left && y < p.bottom - p.top }) {
                    break;
                }
            }
            WM_MOUSEWHEEL => {
                let (px, py) = (msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32);
                if let Some(index) = (0..menu.panes.len()).rev().find(|i| pt_in(&menu.panes[*i].place, px, py)) {
                    let turn = menu.px((msg.wParam >> 16) as i16 as i32 * 90 / 120);
                    let pane = &mut menu.panes[index];
                    let old = pane.scroll;
                    pane.scroll = (old - turn).clamp(0, pane.content - (pane.place.bottom - pane.place.top));
                    if old != pane.scroll {
                        let (px, py) = (px - pane.place.left, py - pane.place.top);
                        let row = menu.under(&menu.panes[index], px, py);
                        menu.cut(index + 1);
                        menu.panes[index].over = row;
                        menu.draw(index);
                    }
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let last = menu.panes.len() - 1;
                let over = menu.panes[last].over;
                match msg.wParam as u16 {
                    VK_ESCAPE => break,
                    VK_DOWN => menu.step(true, over),
                    VK_UP => menu.step(false, over),
                    VK_HOME => menu.step(true, None),
                    VK_END => menu.step(false, None),
                    VK_LEFT if last > 0 => menu.cut(last),
                    VK_RIGHT | VK_RETURN | VK_SPACE => {
                        let Some(row) = over else { continue };
                        match menu.panes[last].rows[row].what {
                            What::Do(n) if msg.wParam as u16 != VK_RIGHT => {
                                chosen = n;
                                break 'all;
                            }
                            What::Sub(_) => {
                                menu.follow(last, h);
                                if menu.panes.len() > last + 1 {
                                    menu.step(true, None);
                                }
                            }
                            _ => {}
                        }
                    }
                    // Alt and the keys beside it close it, as everywhere in Windows.
                    _ if msg.message == WM_SYSKEYDOWN => break,
                    _ => {}
                }
            }
            WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_NCMOUSEMOVE => {}
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    if msg.message == WM_QUIT {
        PostQuitMessage(msg.wParam as i32);
    }
    KillTimer(root, clock);
    menu.cut(0);
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_can_be_drawn() {
        for (names, svg) in icons() {
            assert!(svg.starts_with('<') && !names.is_empty(), "{names}");
            for part in svg.split('<').skip(1).filter(|p| p.starts_with("path")) {
                let d = part.split_once(" d=\"").unwrap().1.split_once('"').unwrap().0;
                for (c, n) in words(d) {
                    let count = match c.to_ascii_uppercase() { 'M' | 'L' => 2, 'H' | 'V' => 1, 'C' => 6, 'S' => 4, 'A' => 7, 'Z' => 0, _ => panic!("{names}: {c}") };
                    assert!(if count == 0 { n.is_empty() } else { !n.is_empty() && n.len() % count == 0 }, "{names}: {c} {n:?}");
                }
            }
        }
        assert_eq!(words("M5 19l.8-3.7L15.5 5.600"), [('M', vec![5., 19.]), ('l', vec![0.8, -3.7]), ('L', vec![15.5, 5.6])]);
        assert_eq!(icon("从歌单移除"), icons().find(|i| i.0.starts_with("从歌单移除")).map(|i| i.1));
        assert_ne!(icon("从歌单移除"), icon("从网易云更新"));
        assert_eq!(icon("我喜欢"), None);
    }
    #[test]
    fn arcs_end_where_they_should() {
        let seen = RefCell::new(vec![]);
        arc((4., 12.), (20., 12.), 8., false, true, &|a, _, _, e| seen.borrow_mut().push((a, e)));
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 2);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        assert!(near(seen[0].0, (4., 12.)) && near(seen[1].1, (20., 12.)) && near(seen[0].1, (12., 4.)), "{seen:?}");
    }
}
