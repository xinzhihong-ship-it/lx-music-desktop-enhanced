//! Settings of the plugins that connect Folia.
use super::kit::*;
use super::*;
use lx_contract::{FoliaAction, FoliaDto};

const CARD: i32 = 84;
const GAP: i32 = 8;

fn count(d: &FoliaDto) -> i32 {
    i32::from(d.link.enabled) + i32::from(d.stage.enabled)
}
/// Height of the section in DIPs.
pub(super) fn height(d: &FoliaDto) -> i32 {
    match count(d) {
        0 => 0,
        n => 16 + 26 + n * (CARD + GAP),
    }
}
pub(super) unsafe fn section(p: &mut Pane, y: i32, d: &FoliaDto) {
    if count(d) == 0 {
        return;
    }
    let th = p.th;
    let (left, width) = (p.area.left, p.width());
    p.text(HEADING, rc(left, y + p.px(16), width, p.px(22)), "Folia", &th.text_primary, LEFT);
    let mut y = y + p.px(42);
    let parts = [
        (&d.link, "允许 Folia 搜歌、读取我的列表并控制播放", d.link_text(), FoliaAction::Link { enabled: !d.link.on }),
        (&d.stage, "把正在播放的歌曲推送到 Folia 的歌词舞台", d.stage_text(), FoliaAction::Stage { enabled: !d.stage.on }),
    ];
    for (part, title, state, action) in parts {
        if !part.enabled {
            continue;
        }
        let r = rc(left, y, width, p.px(CARD));
        y += p.px(CARD + GAP);
        if !p.visible(&r) {
            continue;
        }
        p.card(r);
        let text = width - p.px(32 + 38 + 24);
        p.text(BODY, rc(left + p.px(16), r.top + p.px(12), text, p.px(22)), title, &th.text_primary, LEFT);
        let color = match part.state.as_str() {
            _ if !part.error.is_empty() => &th.text_primary,
            "connected" => &th.accent,
            _ => &th.text_muted,
        };
        p.text(CAPTION, rc(left + p.px(16), r.top + p.px(37), text, p.px(38)), &state, color, DT_LEFT | DT_WORDBREAK);
        p.switch(r.right - p.px(16 + 38), r.top + p.px(31), part.on, HitAction::Run(KernelCommand::Folia { action }));
    }
}
