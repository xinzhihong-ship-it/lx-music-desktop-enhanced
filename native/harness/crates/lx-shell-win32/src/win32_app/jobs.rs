//! The card with what is being downloaded and what is new, in the corner of every page.
use super::kit::*;
use super::*;
use lx_contract::{JobDto, MarketAction, MpvAction, UpdateAction};

const WIDTH: i32 = 312;

pub(super) unsafe fn render(p: &mut Pane, snap: &KernelSnapshot, stage: RECT, lift: i32) {
    // The page of the downloads tells more about them.
    let page = p.st.page.clone();
    let all: Vec<&JobDto> = snap.jobs.iter().filter(|j| (j.id != "songs" || page != "downloads") && (j.id != "plugins" || page != "plugins" || p.st.plugin_group != "market")).collect();
    let Some(first) = all.first() else { return };
    let th = p.th;
    let small = p.st.jobs_small && first.state == "running";
    let (w, h) = if small { (p.px(84), p.px(32)) } else { (p.px(WIDTH), all.iter().map(|j| height(p, j)).sum()) };
    // Beside the list of what plays next, not on it.
    let x = if p.st.queue.open { stage.left + p.px(16) } else { stage.right - w - p.px(16) };
    let r = rc(x, stage.bottom - h - p.px(14) - lift, w, h);
    p.st.screen.holes.push(r);
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, p.px(if small { 16 } else { 12 }) as f32, th.dark);
    }
    let line = p.hairline();
    p.fill(r, if small { 16 } else { 12 }, Some(if th.dark { argb_rgb(50, 50, 54, 252) } else { argb_rgb(255, 255, 255, 252) }), Some(line));
    if small {
        p.hit(r, HitAction::FoldJobs);
        return p.text(CAPTION, r, &format!("↓ {}%", first.percent), &th.accent, CENTER);
    }
    p.hit(r, HitAction::Nothing);
    let mut y = r.top;
    for (i, job) in all.iter().enumerate() {
        let h = height(p, job);
        one(p, snap, rc(r.left, y, w, h), job, i == 0);
        y += h;
    }
}
fn height(p: &Pane, job: &JobDto) -> i32 {
    p.px(match job.state.as_str() {
        "running" => 82,
        "failed" | "ask" => 116,
        _ => 44,
    })
}
unsafe fn one(p: &mut Pane, snap: &KernelSnapshot, r: RECT, job: &JobDto, first: bool) {
    let th = p.th;
    let (x, w) = (r.left + p.px(14), r.right - r.left - p.px(28));
    let running = job.state == "running";
    let mut edge = r.right - p.px(10);
    if running && first {
        edge -= p.px(26);
        p.button(rc(edge, r.top + p.px(8), p.px(26), p.px(24)), "▾", Tone::Quiet, Some(HitAction::FoldJobs));
    }
    if running {
        let label = format!("{}%", job.percent);
        edge -= p.px(46);
        p.text(SMALL, rc(edge, r.top + p.px(10), p.px(42), p.px(20)), &label, &th.accent, RIGHT);
    }
    p.text(SMALL, rc(x, r.top + if job.state == "done" { p.px(12) } else { p.px(10) }, edge - x - p.px(4), p.px(20)), &job.title, if job.state == "failed" { &th.accent } else { &th.text_primary }, LEFT);
    let run = |action| HitAction::Run(KernelCommand::Mpv { action });
    match job.state.as_str() {
        "running" => {
            let bar = rc(x, r.top + p.px(37), w, p.px(5));
            let track = p.hairline();
            p.fill(bar, 3, Some(track), None);
            let done = (w * i32::from(job.percent.min(100)) / 100).max(p.px(5));
            p.fill(rc(x, bar.top, done, p.px(5)), 3, Some(argb(&th.accent, 255)), None);
            let (label, action) = if job.id == "player" { ("取消", HitAction::Run(KernelCommand::Update { action: UpdateAction::Cancel })) } else if job.id == "mpv" { ("取消", run(MpvAction::Stop)) } else { ("查看", HitAction::SwitchPage("downloads".into())) };
            let side = p.chip_width(label);
            p.text(CAPTION, rc(x, r.top + p.px(50), w - side - p.px(6), p.px(22)), &job.detail, &th.text_secondary, LEFT);
            p.button(rc(x + w - side, r.top + p.px(50), side, p.px(24)), label, Tone::Plain, Some(action));
        }
        "failed" | "ask" => {
            p.text(CAPTION, rc(x, r.top + p.px(33), w, p.px(40)), &job.detail, &th.text_secondary, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
            let mut right = x + w;
            // New versions: the user has them or not. An answer counts for the versions that are new now.
            let update = |action| HitAction::Run(KernelCommand::Update { action });
            let ends = match job.id.as_str() {
                "plugins" => vec![("更新", Tone::Primary, market::later(market::Do::UpdateAll)), ("查看", Tone::Plain, market::later(market::Do::New)), ("这次不更新", Tone::Plain, HitAction::Run(KernelCommand::Market { action: MarketAction::Later }))],
                "player" => vec![if snap.update.kind.is_empty() { ("打开发布页", Tone::Primary, HitAction::OpenWebUrl(snap.update.page.clone())) } else { ("更新", Tone::Primary, update(UpdateAction::Download)) }, ("这次不更新", Tone::Plain, update(UpdateAction::Later))],
                "player-ready" => vec![("重启并更新", Tone::Primary, update(UpdateAction::Install)), ("以后再说", Tone::Plain, update(UpdateAction::Later))],
                _ => vec![("重试", Tone::Primary, run(MpvAction::Again)), ("关闭", Tone::Plain, run(MpvAction::Stop))],
            };
            for (label, tone, action) in ends {
                let side = p.chip_width(label);
                right -= side;
                p.button(rc(right, r.bottom - p.px(36), side, p.px(26)), label, tone, Some(action));
                right -= p.px(8);
            }
        }
        _ => {}
    }
}
