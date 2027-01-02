//! Small widget set for the newer pages. Sizes are in DIPs and scaled here.
use super::*;

pub(super) const LEFT: u32 = DT_LEFT | DT_VCENTER | DT_SINGLELINE;
pub(super) const RIGHT: u32 = DT_RIGHT | DT_VCENTER | DT_SINGLELINE;
pub(super) const CENTER: u32 = DT_CENTER | DT_VCENTER | DT_SINGLELINE;

pub(super) const BODY: usize = 0;
pub(super) const SMALL: usize = 1;
pub(super) const TITLE: usize = 3;
pub(super) const CAPTION: usize = 4;
pub(super) const HEADING: usize = 5;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tone {
    Primary,
    Soft,
    Plain,
    /// Text only.
    Quiet,
}

pub(super) struct Pane<'a> {
    pub dc: HDC,
    pub g: *mut GpGraphics,
    pub st: &'a mut UiState,
    pub th: &'a lx_contract::ThemeTokens,
    /// Rectangle the page may draw in, already scaled.
    pub area: RECT,
    saved: i32,
}

impl<'a> Pane<'a> {
    pub fn new(
        dc: HDC,
        g: *mut GpGraphics,
        st: &'a mut UiState,
        snap: &'a KernelSnapshot,
        area: RECT,
    ) -> Self {
        Self {
            dc,
            g,
            st,
            th: &snap.theme,
            area,
            saved: 0,
        }
    }
    /// For a section of an older page, which has clipped and scrolled `area` already.
    pub fn px(&self, v: i32) -> i32 {
        s(v, self.st.dpi)
    }
    pub fn width(&self) -> i32 {
        self.area.right - self.area.left
    }
    pub fn hairline(&self) -> u32 {
        if self.th.dark {
            argb_rgb(255, 255, 255, 24)
        } else {
            argb_rgb(0, 0, 0, 20)
        }
    }
    /// Behind a button or a chosen row: the colour of the text, very thin. More of it under the mouse.
    pub fn tint(&self, over: bool) -> u32 {
        argb(&self.th.text_primary, if over { 36 } else { 20 })
    }
    pub fn over(&self, r: &RECT) -> bool {
        self.st.hover_pt.is_some_and(|(x, y)| pt_in(r, x, y))
    }
    /// What a button without words does, for when the mouse rests on it.
    pub fn hint(&mut self, r: RECT, words: &str) {
        self.st.hints.push((r, words.to_owned()));
    }
    pub unsafe fn text(&mut self, font: usize, r: RECT, text: &str, color: &str, flags: u32) {
        draw_text(self.dc, self.st.fonts[font], r, text, colorref(color), flags);
    }
    /// Names of songs and people, lyrics: the same in every language.
    pub unsafe fn plain(&mut self, font: usize, r: RECT, text: &str, color: &str, flags: u32) {
        draw_plain(self.dc, self.st.fonts[font], r, text, colorref(color), flags);
    }
    /// How loud the microphone is. Moves while it is open.
    pub unsafe fn meter(&mut self, r: RECT) {
        let level = lx_runtime::recognize::level().unwrap_or(0.);
        let round = (r.bottom - r.top) / 2;
        self.fill(r, round, Some(argb_rgb(128, 128, 136, 90)), None);
        let w = ((r.right - r.left) as f32 * level) as i32;
        if w > round * 2 {
            let color = if level > 0.94 { argb_rgb(255, 69, 58, 255) } else if level > 0.82 { argb_rgb(255, 204, 0, 255) } else { argb_rgb(52, 199, 89, 255) };
            self.fill(RECT { right: r.left + w, ..r }, round, Some(color), None);
        }
        self.st.meters.0.push(r);
    }
    pub unsafe fn fill(&mut self, r: RECT, radius: i32, fill: Option<u32>, line: Option<u32>) {
        if !self.g.is_null() {
            gp_round_rect(self.g, r, self.px(radius) as f32, fill, line);
        }
    }
    pub unsafe fn card(&mut self, r: RECT) {
        self.fill(r, 16, Some(argb(&mix(&self.th.bg_surface, &self.th.text_primary, 0.025), themes::card_alpha(self.th))), None);
    }
    /// A picture, or a coloured placeholder while it loads or when there is none.
    pub unsafe fn art(&mut self, r: RECT, cover: &str, seed: usize, radius: i32) {
        if self.g.is_null() || !self.visible(&r) {
            return;
        }
        let radius = self.px(radius) as f32;
        match covers::get(cover, (r.right - r.left).max(r.bottom - r.top)) {
            Some(art) if draw_picture(self.g, &art, r, radius, true) => {}
            _ => {
                draw_apple_art(self.g, self.dc, self.st.fonts[CAPTION], r, seed, "", radius);
            }
        }
    }
    /// A square cover with a name and a note below, as laid out by `Grid`.
    pub unsafe fn tile(&mut self, r: RECT, cover: &str, seed: usize, name: &str, note: &str, action: HitAction) {
        if !self.visible(&r) || own::hidden(name) {
            return;
        }
        let th = self.th;
        let side = r.right - r.left;
        let art = rc(r.left, r.top, side, side);
        self.art(art, cover, seed, 14);
        if self.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
            self.fill(art, 16, Some(argb_rgb(0, 0, 0, 40)), None);
        }
        self.plain(SMALL, rc(r.left, art.bottom + self.px(7), side, self.px(20)), name, &th.text_primary, LEFT);
        self.text(CAPTION, rc(r.left, art.bottom + self.px(27), side, self.px(18)), note, &th.text_muted, LEFT);
        self.hit(r, action);
    }
    /// A round button on a picture that plays all of it, while the mouse is over `r`.
    pub unsafe fn play_over(&mut self, r: RECT, corner: (i32, i32), cmd: KernelCommand) {
        if self.st.arrange.on || !self.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y) && pt_in(&self.area, x, y)) {
            return;
        }
        let size = self.px(38);
        let b = rc(corner.0 - size - self.px(9), corner.1 - size - self.px(9), size, size);
        self.fill(b, 19, Some(argb_rgb(255, 255, 255, 235)), None);
        if !self.g.is_null() {
            draw_transport_icon(self.g, (b.left + b.right) as f32 / 2., (b.top + b.bottom) as f32 / 2., self.px(12) as f32, 0, argb_rgb(24, 24, 28, 255));
        }
        self.hit(b, HitAction::Run(cmd));
    }
    /// The buttons that play the list on screen or the own list `list_id`, up to `right`. Returns where they begin.
    pub unsafe fn play_all(&mut self, right: i32, y: i32, list_id: &str) -> i32 {
        let mut x = right;
        for (label, tone, shuffle) in [("随机播放", Tone::Plain, true), ("▶ 播放全部", Tone::Primary, false)] {
            let w = self.chip_width(label);
            x -= w;
            self.button(rc(x, y, w, self.px(28)), label, tone, Some(HitAction::Run(KernelCommand::PlayAll { shuffle, list_id: list_id.into() })));
            x -= self.px(8);
        }
        x
    }
    /// What a page shows when its plugin is off.
    pub unsafe fn disabled(&mut self, text: &str, plugin: &str) {
        let th = self.th;
        let r = rc(self.area.left, self.area.top, self.width(), self.px(64));
        self.card(r);
        let label = rc(r.left + self.px(16), r.top, self.width() - self.px(160), self.px(64));
        self.text(SMALL, label, text, &th.text_secondary, LEFT);
        let b = rc(r.right - self.px(108), r.top + self.px(18), self.px(92), self.px(28));
        self.button(b, "启用插件", Tone::Primary, Some(HitAction::TogglePlugin(plugin.into())));
    }
    pub fn hit(&mut self, r: RECT, action: HitAction) {
        // Rows scrolled out of the page must not catch clicks meant for the header.
        let r = if self.saved != 0 {
            RECT {
                top: r.top.max(self.area.top),
                bottom: r.bottom.min(self.area.bottom),
                ..r
            }
        } else {
            r
        };
        if r.bottom > r.top {
            self.st.hits.push(HitBox { rect: r, action });
        }
    }
    /// A small picture that can be pressed.
    pub unsafe fn icon(&mut self, r: RECT, kind: AppleIcon, on: bool, action: HitAction) {
        // Pictures have the names they have on the web page.
        let name = match kind {
            AppleIcon::More => "更多",
            AppleIcon::Queue => "下一首播放",
            AppleIcon::Heart | AppleIcon::HeartFull => "喜欢",
            AppleIcon::Downloads => "下载",
            AppleIcon::Remove => "移除",
            AppleIcon::Aim => "定位到正在播放的歌曲",
            _ => "",
        };
        if !own::drawn(&r, name) {
            return;
        }
        let th = self.th;
        let hover = self.over(&r);
        if hover {
            self.fill(r, 99, Some(self.tint(false)), None);
        }
        let words = match action {
            HitAction::QueuePanel(_) => "收起",
            _ => name,
        };
        if !words.is_empty() {
            self.hint(r, words);
        }
        let color = argb(if on { &th.accent } else if hover { &th.text_primary } else { &th.text_secondary }, 255);
        if !self.g.is_null() {
            draw_apple_icon(self.g, (r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2., self.px(12) as f32, kind, color);
        }
        self.hit(r, action);
    }
    pub unsafe fn button(&mut self, r: RECT, label: &str, tone: Tone, action: Option<HitAction>) {
        if own::hidden(label) {
            return;
        }
        let th = self.th;
        let hover = action.is_some() && self.over(&r);
        let (fill, color) = match tone {
            Tone::Primary => (Some(argb(&th.accent, 255)), &th.accent_text),
            Tone::Soft => (Some(argb(&th.accent_soft, 255)), &th.accent),
            Tone::Plain => (Some(self.tint(hover)), &th.text_primary),
            Tone::Quiet => (hover.then_some(self.tint(false)), &th.text_secondary),
        };
        self.fill(r, 99, fill, None);
        if hover && matches!(tone, Tone::Primary | Tone::Soft) {
            let shade = if th.dark { 255 } else { 0 };
            self.fill(r, 99, Some(argb_rgb(shade, shade, shade, 20)), None);
        }
        let color = if action.is_some() { color } else { &th.text_muted };
        self.label(r, label, color);
        if let Some(action) = action {
            self.hit(r, action);
        }
    }
    pub unsafe fn chip_width(&self, label: &str) -> i32 {
        let (front, text, after) = signs(label);
        let signs = if front.is_some() { 17 } else { 0 } + if after.is_some() { 14 } else { 0 };
        language::width(self.dc, self.st.fonts[CAPTION], text) + self.px(24 + signs)
    }
    /// The words of a button in its middle. A mark in them is drawn as a picture.
    pub unsafe fn label(&mut self, r: RECT, label: &str, color: &str) {
        let (front, text, after) = signs(label);
        if front.is_none() && after.is_none() {
            return self.text(CAPTION, r, text, color, CENTER);
        }
        if !own::drawn(&r, label) {
            return;
        }
        let words = language::say(text).into_owned();
        let (a, b) = (if front.is_some() { self.px(17) } else { 0 }, if after.is_some() { self.px(14) } else { 0 });
        let w = typography::width(self.dc, self.st.fonts[CAPTION], &words).min(r.right - r.left - a - b - self.px(12)).max(0);
        let x = (r.left + r.right - w - a - b) / 2;
        let middle = (r.top + r.bottom) as f32 / 2.;
        if !self.g.is_null() {
            if let Some(icon) = front {
                draw_apple_icon(self.g, (x + self.px(6)) as f32, middle, self.px(11) as f32, icon, argb(color, 255));
            }
            if let Some(icon) = after {
                draw_apple_icon(self.g, (x + a + w + self.px(9)) as f32, middle, self.px(10) as f32, icon, argb(color, 190));
            }
        }
        self.plain(CAPTION, RECT { left: x + a, right: x + a + w + self.px(2), ..r }, &words, color, LEFT);
    }
    /// What is chosen, with an arrow that says there is more.
    pub unsafe fn select(&mut self, r: RECT, value: &str, open: bool, color: &str) {
        let th = self.th;
        let fill = if open { argb(&th.accent_soft, 255) } else { self.tint(self.over(&r)) };
        self.fill(r, 99, Some(fill), None);
        self.plain(SMALL, RECT { left: r.left + self.px(14), right: r.right - self.px(28), ..r }, value, if open { &th.accent } else { color }, LEFT);
        if !self.g.is_null() {
            draw_apple_icon(self.g, (r.right - self.px(17)) as f32, (r.top + r.bottom) as f32 / 2., self.px(11) as f32, AppleIcon::Down, argb(if open { &th.accent } else { &th.text_secondary }, 220));
        }
    }
    /// A round button as wide as its text. Returns that width.
    pub unsafe fn chip(&mut self, x: i32, y: i32, label: &str, on: bool, action: HitAction) -> i32 {
        if own::hidden(label) {
            return 0;
        }
        let w = self.chip_width(label).min(self.area.right - x);
        let r = rc(x, y, w, self.px(28));
        let th = self.th;
        let fill = if on { argb(&th.accent_soft, 255) } else { self.tint(self.over(&r)) };
        self.fill(r, 99, Some(fill), None);
        self.label(r, label, if on { &th.accent } else { &th.text_primary });
        self.hit(r, action);
        w
    }
    pub unsafe fn segments_width(&self, items: &[(String, bool, HitAction)]) -> i32 {
        items.iter().filter(|i| !own::hidden(&i.0)).map(|i| self.chip_width(&i.0)).sum::<i32>() + self.px(4)
    }
    /// The sides of a page in place of its name, larger than `segments`. Returns how wide they are.
    pub unsafe fn tabs(&mut self, x: i32, y: i32, items: &[(String, bool, HitAction)]) -> i32 {
        let th = self.th;
        let limit = (self.area.right - x - self.px(6)).max(0) / items.len().max(1) as i32;
        let wide = |p: &Self, name: &str| (language::width(p.dc, p.st.fonts[HEADING], name) + p.px(36)).min(limit);
        let all: i32 = items.iter().map(|i| wide(self, &i.0)).sum::<i32>() + self.px(6);
        self.fill(rc(x, y, all, self.px(40)), 99, Some(self.tint(false)), None);
        let mut at = x + self.px(3);
        for (label, on, action) in items {
            let r = rc(at, y + self.px(3), wide(self, label), self.px(34));
            if *on {
                if !th.dark {
                    self.fill(RECT { top: r.top + 1, bottom: r.bottom + 1, ..r }, 99, Some(argb_rgb(0, 0, 0, 22)), None);
                }
                self.fill(r, 99, Some(argb_rgb(255, 255, 255, if th.dark { 46 } else { 255 })), None);
            }
            self.text(HEADING, r, label, if *on { &th.text_primary } else { &th.text_secondary }, CENTER);
            self.hit(r, action.clone());
            at = r.right;
        }
        all
    }
    /// Choices that belong together, one of them raised.
    pub unsafe fn segments(&mut self, x: i32, y: i32, items: &[(String, bool, HitAction)]) {
        let th = self.th;
        if items.iter().all(|i| own::hidden(&i.0)) {
            return;
        }
        let all = rc(x, y, self.segments_width(items), self.px(34));
        self.fill(all, 99, Some(self.tint(false)), None);
        let mut x = x + self.px(2);
        let mut items = items.to_vec();
        own::arrange(&mut items, |i| i.0.clone());
        for (label, on, action) in &items {
            let r = rc(x, y + self.px(3), self.chip_width(label), self.px(28));
            if *on {
                if !th.dark {
                    self.fill(RECT { top: r.top + 1, bottom: r.bottom + 1, ..r }, 99, Some(argb_rgb(0, 0, 0, 22)), None);
                }
                self.fill(r, 99, Some(argb_rgb(255, 255, 255, if th.dark { 46 } else { 255 })), None);
            }
            self.text(CAPTION, r, label, if *on { &th.text_primary } else { &th.text_secondary }, CENTER);
            self.hit(r, action.clone());
            x = r.right;
        }
    }
    /// Apple style switch, 38 x 22 DIPs.
    pub unsafe fn switch(&mut self, x: i32, y: i32, on: bool, action: HitAction) {
        let r = rc(x, y, self.px(38), self.px(22));
        let off = if self.th.dark {
            argb_rgb(120, 120, 128, 90)
        } else {
            argb_rgb(120, 120, 128, 60)
        };
        self.fill(r, 12, Some(if on { argb(&self.th.accent, 255) } else { off }), None);
        if !self.g.is_null() {
            let inset = self.px(11);
            let cx = if on { r.right - inset } else { r.left + inset };
            gp_circle(
                self.g,
                cx as f32,
                y as f32 + self.px(22) as f32 / 2.,
                self.px(18) as f32 / 2.,
                argb_rgb(255, 255, 255, 255),
            );
        }
        let top = (r.top + r.bottom - self.px(28)) / 2;
        self.hit(RECT { top, bottom: top + self.px(28), ..r }, action);
    }
    /// Where there is room beside the title of a page.
    pub unsafe fn after(&self, row: &RECT, title: &str) -> i32 {
        row.left + language::width(self.dc, self.st.fonts[TITLE], title) + self.px(20)
    }
    /// Page title. The remaining area is what the page scrolls in.
    pub unsafe fn header(&mut self, title: &str, note: &str) -> RECT {
        let a = self.area;
        let th = self.th;
        let row = rc(a.left, a.top, self.width(), self.px(34));
        self.text(TITLE, row, title, &th.text_primary, LEFT);
        let used = self.after(&row, title) - a.left;
        let sub = rc(a.left + used, a.top + self.px(6), self.width() - used, self.px(26));
        self.text(CAPTION, sub, note, &th.text_muted, LEFT);
        self.area.top += self.px(50);
        row
    }
    /// Clip to the page area and apply the wheel offset. Returns the first y to draw at.
    pub unsafe fn scroll(&mut self, content: i32) -> i32 {
        let a = self.area;
        let visible = (a.bottom - a.top).max(1);
        self.st.scroll_y = self.st.scroll_y.clamp(0, (content - visible).max(0));
        if content > visible {
            self.scroll_bar(content - visible, visible);
        }
        self.saved = SaveDC(self.dc);
        let pad = self.px(6);
        IntersectClipRect(self.dc, a.left - pad, a.top, a.right + pad, a.bottom);
        if !self.g.is_null() {
            GdipSetClipRectI(self.g, a.left - pad, a.top, a.right - a.left + pad * 2, visible, CombineModeReplace);
        }
        a.top - self.st.scroll_y
    }
    /// Beside the area. It grows under the mouse, and can be taken a little beside itself too.
    unsafe fn scroll_bar(&mut self, range: i32, visible: i32) {
        let (a, over) = (self.area, self.st.scrolls);
        let track = rc(a.right, a.top, self.px(if over == slide::Scrolled::Page { 16 } else { 8 }), visible - self.px(4));
        let high = track.bottom - track.top;
        let size = (high as i64 * visible as i64 / (range + visible) as i64).max(self.px(28) as i64) as i32;
        let y = track.top + ((high - size) as i64 * self.st.scroll_y as i64 / range as i64) as i32;
        let held = self.st.drag.is_some_and(|d| matches!(d.kind, slide::Slide::Bar(o, ..) if o == over));
        let wide = held || self.st.drag.is_none() && self.st.hover_pt.is_some_and(|(x, y)| pt_in(&track, x, y));
        let shade = if self.th.dark { 255 } else { 0 };
        let bar = rc(a.right + self.px(if wide { 1 } else { 2 }), y, self.px(if wide { 7 } else { 4 }), size);
        self.fill(bar, if wide { 4 } else { 2 }, Some(argb_rgb(shade, shade, shade, if held { 140 } else if wide { 110 } else { 60 })), None);
        self.hit(track, HitAction::Slide(track, slide::Slide::Bar(over, range, size)));
    }
    /// Draws and answers only in `r` until `end_scroll`. Gives its top.
    pub unsafe fn clip_to(&mut self, r: RECT) -> i32 {
        self.saved = SaveDC(self.dc);
        IntersectClipRect(self.dc, r.left, r.top, r.right, r.bottom);
        if !self.g.is_null() {
            GdipSetClipRectI(self.g, r.left, r.top, r.right - r.left, r.bottom - r.top, CombineModeReplace);
        }
        r.top
    }
    pub unsafe fn end_scroll(&mut self) {
        if self.saved != 0 {
            if !self.g.is_null() {
                GdipResetClip(self.g);
            }
            RestoreDC(self.dc, self.saved);
            self.saved = 0;
        }
    }
    pub fn visible(&self, r: &RECT) -> bool {
        r.bottom > self.area.top && r.top < self.area.bottom
    }
}

/// The marks around the name of a button, as pictures: play, shuffle, and the arrow of a list.
fn signs(label: &str) -> (Option<AppleIcon>, &str, Option<AppleIcon>) {
    let (front, rest) = match label.strip_prefix("▶ ") {
        Some(rest) => (Some(AppleIcon::Start), rest),
        None if label == "随机播放" => (Some(AppleIcon::Shuffle), label),
        None => (None, label),
    };
    match rest.strip_suffix('▾') {
        Some(rest) => (front, rest.trim_end(), Some(AppleIcon::Down)),
        None => match rest.strip_suffix('▴') {
            Some(rest) => (front, rest.trim_end(), Some(AppleIcon::Up)),
            None => (front, rest, None),
        },
    }
}

/// Positions of square tiles that fill the page width.
pub(super) struct Grid {
    columns: i32,
    side: i32,
    /// Height of the words below a picture.
    text: i32,
    rows: i32,
    pub height: i32,
}
impl Grid {
    const GAP: i32 = 18;
    const TEXT: i32 = 62;
    pub fn new(p: &Pane, count: usize) -> Self {
        Self::with(p, count, 152)
    }
    /// Tiles at least `least` wide.
    pub fn with(p: &Pane, count: usize, least: i32) -> Self {
        let gap = p.px(Self::GAP);
        let columns = ((p.width() + gap) / (p.px(least) + gap)).max(2);
        let side = (p.width() - gap * (columns - 1)) / columns;
        let rows = (count as i32 + columns - 1) / columns;
        let text = p.px(Self::TEXT);
        Self { columns, side, text, rows, height: rows * (side + text) }
    }
    /// Room for this many lines below a picture, two is usual.
    pub fn lines(mut self, count: i32) -> Self {
        self.text += self.text * 18 / Self::TEXT * (count - 2);
        self.height = self.rows * (self.side + self.text);
        self
    }
    pub fn columns(&self) -> i32 {
        self.columns
    }
    pub fn cell(&self, p: &Pane, top: i32, index: usize) -> RECT {
        let i = index as i32;
        let x = p.area.left + i % self.columns * (self.side + p.px(Self::GAP));
        rc(x, top + i / self.columns * (self.side + self.text), self.side, self.side + self.text - p.px(16))
    }
}

/// A question asked before something is removed.
#[derive(Clone)]
pub(super) struct Confirm {
    pub title: &'static str,
    pub text: String,
    pub button: &'static str,
    pub command: KernelCommand,
}
impl Confirm {
    pub unsafe fn ask(self, h: HWND) {
        if form::show(h, self.title, &self.text, self.button, Vec::new(), &|_| Result::Ok(())).is_some() {
            tray::run(h, self.command);
        }
    }
}

/// Modern folder dialog without pulling in COM bindings.
pub(super) unsafe fn pick_folder(owner: HWND, title: &str) -> Option<String> {
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW,
    };
    CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    let title = wide(title);
    let mut info: BROWSEINFOW = std::mem::zeroed();
    info.hwndOwner = owner;
    info.lpszTitle = title.as_ptr();
    info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    let item = SHBrowseForFolderW(&info);
    if item.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let ok = SHGetPathFromIDListW(item, buf.as_mut_ptr()) != 0;
    CoTaskMemFree(item as *const _);
    let end = buf.iter().position(|c| *c == 0)?;
    (ok && end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

/// Writing to a file the user agreed to replace. The old one comes back when it fails.
pub(super) fn replacing(path: &str, write: impl FnOnce() -> bool) {
    let aside = format!("{path}.lx-old");
    let had = Path::new(path).is_file() && std::fs::rename(path, &aside).is_ok();
    let done = write();
    if had {
        let _ = if done { std::fs::remove_file(&aside) } else { std::fs::rename(&aside, path) };
    }
}
