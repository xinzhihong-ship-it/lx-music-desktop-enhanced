//! Comments beside the cover on the lyrics page.
use super::*;
use kit::{Pane, BODY, CAPTION, HEADING, LEFT, RIGHT};
use lx_contract::{memo::Shared, CommentAction, CommentDto, CommentPartDto, CommentsDto};
use stage::{wrap, Row};

const ROW: i32 = 25;
const PICTURE: i32 = 92;

struct Item {
    top: i32,
    height: i32,
    rows: Vec<Row>,
    replies: Vec<Vec<Row>>,
}
/// Line breaks of the shown comments.
#[derive(Default)]
pub(super) struct Talk {
    /// Shows the newest instead of the best.
    pub newest: bool,
    list: Shared<CommentDto>,
    shape: (i32, i32, u32),
    items: Vec<Item>,
    height: i32,
}

pub(super) fn command(action: CommentAction) -> KernelCommand {
    KernelCommand::Comments { action }
}

fn count(n: u64) -> String {
    match n {
        0..=9999 => n.to_string(),
        _ => format!("{:.1}万", n as f64 / 10000.).replace(".0万", "万"),
    }
}
pub(super) fn date(ms: u64) -> String {
    // The platforms count days in China.
    let days = (ms / 1000 + 8 * 3600) as i64 / 86400 + 719_468;
    let era = days / 146_097;
    let d = days - era * 146_097;
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let d = d - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let day = d - (153 * m + 2) / 5 + 1;
    let (m, y) = if m < 10 { (m + 3, y + era * 400) } else { (m - 9, y + era * 400 + 1) };
    format!("{y}-{m:02}-{day:02}")
}
fn about(c: &CommentDto) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let time = match c.time {
        0 => String::new(),
        t if now.saturating_sub(t) < 30 * 86_400_000 => sync::ago(t),
        t => date(t),
    };
    [time.as_str(), c.place.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

unsafe fn arrange(p: &Pane, talk: &mut Talk, part: &CommentPartDto, width: i32) {
    let shape = (width, p.st.dpi, p.st.font_size);
    if Arc::ptr_eq(&talk.list, &part.list) && talk.shape == shape {
        return;
    }
    let px = |v| p.px(v);
    let measure = |t: &str| typography::width(p.dc, p.st.fonts[BODY], t);
    // Paragraphs of a comment follow each other; empty ones only cost space.
    let rows = |text: &str, max: i32| -> Vec<Row> {
        let mut out = Vec::new();
        let mut at = 0;
        for line in text.split('\n') {
            if !line.trim().is_empty() {
                out.extend(wrap(line, max, measure).into_iter().map(|r| Row { from: r.from + at, to: r.to + at, ..r }));
            }
            at += line.len() + 1;
        }
        out
    };
    let mut top = 0;
    let inner = width - px(48);
    talk.items = part
        .list
        .iter()
        .map(|c| {
            let own = rows(&c.text, inner);
            let replies: Vec<Vec<Row>> = c.replies.iter().map(|r| rows(&r.text, inner - px(24))).collect();
            let mut height = px(26) + own.len() as i32 * px(ROW) + if c.pictures.is_empty() { 0 } else { px(PICTURE + 10) };
            if !replies.is_empty() {
                height += px(8 + 16) + replies.iter().map(|r| px(24) + r.len() as i32 * px(ROW)).sum::<i32>() + (replies.len() as i32 - 1) * px(8);
            }
            let item = Item { top, height, rows: own, replies };
            top += height + px(22);
            item
        })
        .collect();
    talk.height = top;
    talk.list = part.list.clone();
    talk.shape = shape;
}

/// White of some strength on the coloured page.
struct Shades {
    strong: String,
    soft: String,
    faint: String,
    full: String,
}

unsafe fn text_rows(p: &mut Pane, x: i32, y: &mut i32, text: &str, rows: &[Row], color: &str) {
    for row in rows {
        let r = rc(x, *y, row.width + p.px(8), p.px(ROW));
        if p.visible(&r) {
            p.plain(BODY, r, &text[row.from..row.to], color, LEFT);
        }
        *y += p.px(ROW);
    }
}

pub(super) unsafe fn render(p: &mut Pane, talk: &mut Talk, d: &CommentsDto, view: RECT, shade: impl Fn(f32) -> String) {
    let shades = Shades { strong: shade(0.95), soft: shade(0.62), faint: shade(0.42), full: shade(1.) };
    let outer = std::mem::replace(&mut p.area, view);
    let width = p.width();
    let done_w = p.chip_width("完成");
    let done = rc(view.right - done_w, view.top, done_w, p.px(34));
    p.text(CAPTION, done, "完成", &shades.strong, RIGHT);
    p.hit(done, HitAction::Run(command(CommentAction::Close)));
    let middle = rc(view.left, (view.top + view.bottom) / 2 - p.px(20), width, p.px(40));
    if !d.available {
        let text = if d.platform.is_empty() { "本地歌曲没有评论".to_string() } else { format!("{}没有提供歌曲评论", d.platform) };
        p.text(HEADING, middle, &text, &shades.soft, LEFT);
        p.area = outer;
        return;
    }
    let refresh_w = p.chip_width("刷新");
    let again = rc(done.left - refresh_w, view.top, refresh_w, p.px(34));
    let mut x = view.left;
    let tab = ((again.left - x) / 2 - p.px(6)).max(0);
    for (newest, label, part) in [(false, "热门", &d.hot), (true, "最新", &d.new)] {
        let label = if part.total > 0 { format!("{label} {}", count(part.total)) } else { label.to_string() };
        let on = talk.newest == newest;
        let w = (language::width(p.dc, p.st.fonts[HEADING], &label) + p.px(8)).min(tab);
        let r = rc(x, view.top, w, p.px(34));
        p.text(HEADING, r, &label, if on { &shades.strong } else { &shades.faint }, LEFT);
        p.hit(r, HitAction::CommentTab(newest));
        x = r.right + p.px(12);
    }
    p.text(CAPTION, again, "刷新", &shades.soft, RIGHT);
    p.hit(again, HitAction::Run(command(CommentAction::Refresh)));

    let part = if talk.newest { &d.new } else { &d.hot };
    p.area.top += p.px(42);
    if part.list.is_empty() {
        let text = if part.loading {
            "正在加载评论…"
        } else if !part.error.is_empty() {
            p.hit(middle, HitAction::Run(command(CommentAction::Refresh)));
            "没有取得评论，点这里重试"
        } else {
            "还没有评论"
        };
        p.text(HEADING, middle, text, &shades.soft, LEFT);
        p.area = outer;
        return;
    }
    arrange(p, talk, part, width - p.px(10));
    let content = talk.height + p.px(48);
    let top = p.scroll(content);
    let (avatar, inner) = (p.px(34), p.px(48));
    for (i, (c, item)) in part.list.iter().zip(&talk.items).enumerate() {
        let mut y = top + item.top;
        if !p.visible(&rc(view.left, y, width, item.height)) {
            continue;
        }
        p.art(rc(view.left, y + p.px(2), avatar, avatar), &c.avatar, i, 17);
        let x = view.left + inner;
        let line = rc(x, y, width - inner - p.px(90), p.px(22));
        let name = if c.user.is_empty() { "匿名用户" } else { &c.user };
        p.text(CAPTION, line, name, &shades.soft, LEFT);
        let from = language::width(p.dc, p.st.fonts[CAPTION], name) + p.px(10);
        p.text(CAPTION, RECT { left: line.left + from, ..line }, &about(c), &shades.faint, LEFT);
        if let Some(n) = c.likes.filter(|n| *n > 0) {
            p.text(CAPTION, rc(view.right - p.px(100), y, p.px(90), p.px(22)), &format!("{} 赞", count(n)), &shades.faint, RIGHT);
        }
        y += p.px(26);
        text_rows(p, x, &mut y, &c.text, &item.rows, &shades.strong);
        if !c.pictures.is_empty() {
            for (n, url) in c.pictures.iter().take(4).enumerate() {
                let r = rc(x + n as i32 * p.px(PICTURE + 8), y + p.px(6), p.px(PICTURE), p.px(PICTURE));
                p.art(r, url, i, 8);
                p.hit(r, HitAction::Later(PostAction::OpenUrl(url.clone())));
            }
            y += p.px(PICTURE + 10);
        }
        if !item.replies.is_empty() {
            y += p.px(8);
            let bottom = top + item.top + item.height;
            p.fill(RECT { left: x, top: y, right: view.right - p.px(10), bottom }, 12, Some(argb(&shades.full, 18)), None);
            y += p.px(8);
            for (reply, rows) in c.replies.iter().zip(&item.replies) {
                let line = rc(x + p.px(12), y, width - inner - p.px(34), p.px(22));
                let mut head = format!("{} 回复", reply.user);
                let about = about(reply);
                if !about.is_empty() {
                    head += &format!("　{about}");
                }
                if p.visible(&line) {
                    p.text(CAPTION, line, &head, &shades.soft, LEFT);
                }
                y += p.px(24);
                text_rows(p, x + p.px(12), &mut y, &reply.text, rows, &shades.strong);
                y += p.px(8);
            }
        }
    }
    let end = rc(view.left, top + talk.height, width, p.px(36));
    if p.visible(&end) {
        let text = match (part.loading, part.error.is_empty(), part.more) {
            (true, _, _) => "正在加载…",
            (_, false, _) => "加载失败，点这里重试",
            (_, _, true) => "加载更多",
            _ => "没有更多评论了",
        };
        p.text(CAPTION, end, text, &shades.faint, kit::CENTER);
        p.hit(end, HitAction::Run(command(CommentAction::More { hot: !talk.newest })));
    }
    // The next ones are asked for before the end comes into view.
    if part.more && !part.loading && part.error.is_empty() && end.top < p.area.bottom + p.px(400) && !p.st.is_screenshot {
        let _ = p.st.kernel.lock().unwrap().execute(command(CommentAction::More { hot: !talk.newest }));
    }
    p.end_scroll();
    p.area = outer;
}

#[test]
fn writes_dates_and_counts() {
    assert_eq!(date(1_709_164_800_000), "2024-02-29");
    assert_eq!(date(0), "1970-01-01");
    assert_eq!((count(9999).as_str(), count(20000).as_str(), count(269585).as_str()), ("9999", "2万", "27万"));
}
