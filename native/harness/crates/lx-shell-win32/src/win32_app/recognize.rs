//! Song recognition page.
use super::form::{self, Field, Kind};
use super::kit::*;
use super::*;
use lx_contract::{RecognizeAction, RecognizedDto};

fn command(action: RecognizeAction) -> KernelCommand {
    KernelCommand::Recognize { action }
}
fn act(action: RecognizeAction) -> HitAction {
    HitAction::Run(command(action))
}


const ROW: i32 = 60;

unsafe fn song(p: &mut Pane, r: RECT, m: &RecognizedDto, seed: usize, candidate: bool, stored: bool) {
    if !p.visible(&r) {
        return;
    }
    let th = p.th;
    let art = rc(r.left + p.px(14), r.top + p.px(10), p.px(40), p.px(40));
    if !p.g.is_null() {
        draw_apple_art(p.g, p.dc, p.st.fonts[CAPTION], art, seed, "", p.px(8) as f32);
        draw_apple_icon(p.g, (art.left + p.px(20)) as f32, (art.top + p.px(20)) as f32, p.px(16) as f32, AppleIcon::Songs, argb_rgb(255, 255, 255, 220));
    }
    let h = p.px(28);
    let by = r.top + p.px(16);
    let mut x = r.right - p.px(12);
    let mut place = |p: &mut Pane, w: i32, label: &str, tone, action| {
        x -= p.px(w);
        p.button(rc(x, by, p.px(w), h), label, tone, Some(action));
        x -= p.px(6);
    };
    if stored {
        place(p, 50, "删除", Tone::Quiet, act(RecognizeAction::Forget { id: m.id.clone() }));
    }
    if m.url.starts_with("https://") {
        place(p, 72, "Shazam", Tone::Plain, HitAction::Later(PostAction::OpenUrl(m.url.clone())));
    }
    place(p, 50, "复制", Tone::Plain, HitAction::Later(PostAction::CopyText(format!("{} - {}", m.title, m.artist))));
    if candidate {
        place(p, 72, "就是这首", Tone::Plain, act(RecognizeAction::Confirm { id: m.id.clone() }));
    }
    place(p, 50, "搜索", Tone::Soft, HitAction::RunOn(command(RecognizeAction::Search { id: m.id.clone() }), "search"));
    let left = art.right + p.px(14);
    let w = (x - left - p.px(8)).max(0);
    p.plain(BODY, rc(left, r.top + p.px(9), w, p.px(22)), &m.title, &th.text_primary, LEFT);
    let mut detail = m.artist.clone();
    if !m.album.is_empty() {
        detail += &format!("  ·  {}", m.album);
    }
    detail += &format!("  ·  {}", m.provider_label);
    if stored {
        detail += &format!("  ·  {}", super::sync::ago(m.time));
    }
    if m.uncertain && !candidate {
        detail += "  ·  待确认";
    }
    p.text(CAPTION, rc(left, r.top + p.px(32), w, p.px(18)), &detail, &th.text_muted, LEFT);
}

unsafe fn list(p: &mut Pane, y: &mut i32, title: &str, items: &[RecognizedDto], candidate: bool, stored: bool) {
    let (left, w) = (p.area.left, p.width());
    let th = p.th;
    p.text(HEADING, rc(left, *y, w - p.px(120), p.px(26)), title, &th.text_primary, LEFT);
    if stored {
        let r = rc(left + w - p.px(90), *y, p.px(90), p.px(26));
        p.button(r, "清空历史", Tone::Quiet, Some(act(RecognizeAction::ClearHistory)));
    }
    *y += p.px(34);
    let card = rc(left, *y, w, items.len() as i32 * p.px(ROW));
    p.card(card);
    for (i, m) in items.iter().enumerate() {
        let r = rc(left, *y + i as i32 * p.px(ROW), w, p.px(ROW));
        if i > 0 && p.visible(&r) {
            let line = p.hairline();
            p.fill(rc(left + p.px(68), r.top, w - p.px(82), 1), 0, Some(line), None);
        }
        song(p, r, m, m.title.chars().count() + m.artist.len(), candidate, stored);
    }
    *y = card.bottom + p.px(24);
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let rec = &snap.recognition;
    let th = p.th;
    let head = p.header("听歌识曲", "识别电脑正在播放的歌，或用麦克风听一段");
    let (left, w, h) = (p.area.left, p.width(), p.px(28));
    if !rec.enabled {
        p.disabled("听歌识曲插件已停用", "integration.recognizer");
        return;
    }
    let tone = if rec.acr_enabled { Tone::Soft } else { Tone::Plain };
    let r = rc(head.right - p.px(118), head.top + p.px(3), p.px(118), h);
    p.button(r, "ACRCloud 设置", tone, Some(HitAction::Later(PostAction::AcrcloudForm)));

    let result: Vec<_> = rec.result.iter().cloned().collect();
    let sections = [result.len(), rec.alternatives.len(), rec.history.len()];
    let content = p.px(224 + 24) + sections.iter().filter(|n| **n > 0).map(|n| p.px(34 + 24) + *n as i32 * p.px(ROW)).sum::<i32>() + p.px(80);
    let mut y = p.scroll(content);

    let card = rc(left, y, w, p.px(224));
    p.card(card);
    let mid = left + w / 2;
    let busy = rec.busy();
    if !p.g.is_null() {
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |d| (d.as_millis() % 6_283_185) as f32 / 1000.);
        for i in 0..11 {
            let rest = [10, 18, 28, 20, 36, 46, 34, 22, 30, 16, 10][i as usize];
            let size = if busy { 14. + 34. * (0.5 + 0.5 * (clock * 7. + i as f32 * 0.9).sin()) } else { rest as f32 };
            let bar = p.px(size as i32);
            let x = mid + p.px((i - 5) * 12) - p.px(2);
            let color = argb(&th.accent, if busy { 255 } else { 120 });
            p.fill(rc(x, y + p.px(50) - bar / 2, p.px(5), bar), 2, Some(color), None);
        }
    }
    if busy {
        p.st.live = Some((card, u64::MAX));
    }
    let (title, detail) = match rec.stage.as_str() {
        "listening" => ("正在聆听…".to_string(), format!("已录取 {:.0} 秒，共 {} 秒", rec.progress * f32::from(rec.seconds), rec.seconds)),
        "identifying" => ("正在比对曲库…".into(), "向识曲服务查询中".into()),
        "matched" => ("识别完成".into(), String::new()),
        "uncertain" => ("可能是这首歌".into(), "只有平台指纹匹配，请核对候选结果".into()),
        "not-found" => ("没有找到匹配的歌曲".into(), "换一段副歌或人声清晰的部分再试".into()),
        "failed" => ("识别失败".into(), rec.message.clone()),
        _ if p.st.recognize_mic => ("靠近音源后开始".into(), format!("通过系统默认麦克风录取 {} 秒，录音不会保存", rec.seconds)),
        _ => ("播放歌曲后开始".into(), format!("录取 {} 秒电脑播放的声音，录音不会保存", rec.seconds)),
    };
    p.text(HEADING, rc(left, y + p.px(86), w, p.px(28)), &title, &th.text_primary, CENTER);
    let detail = if detail.is_empty() {
        let names = |on: bool| rec.reports.iter().filter(|r| r.matched == on).map(|r| r.name.as_str()).collect::<Vec<_>>().join("、");
        let failed = names(false);
        format!("{} 已匹配{}", names(true), if failed.is_empty() { String::new() } else { format!("，{failed} 无结果") })
    } else {
        detail
    };
    p.text(CAPTION, rc(left + p.px(20), y + p.px(114), w - p.px(40), p.px(20)), &detail, &th.text_muted, CENTER);
    if rec.stage == "listening" {
        let track = rc(mid - p.px(110), y + p.px(144), p.px(220), p.px(4));
        let line = p.hairline();
        p.fill(track, 2, Some(line), None);
        let done = (p.px(220) as f32 * rec.progress) as i32;
        p.fill(rc(track.left, track.top, done.max(p.px(4)), p.px(4)), 2, Some(argb(&th.accent, 255)), None);
    } else if !busy {
        let r = rc(mid - p.px(110), y + p.px(140), p.px(108), p.px(28));
        let mic = p.st.recognize_mic;
        let tone = |on| if on { Tone::Soft } else { Tone::Quiet };
        p.button(r, "电脑声音", tone(!mic), Some(HitAction::RecognizeMic(false)));
        let r = rc(mid + p.px(2), r.top, p.px(108), p.px(28));
        p.button(r, "麦克风", tone(mic), Some(HitAction::RecognizeMic(true)));
    }
    let r = rc(mid - p.px(70), y + p.px(178), p.px(140), p.px(34));
    if busy {
        p.button(r, "停止", Tone::Plain, Some(act(RecognizeAction::Stop)));
    } else {
        let mic = p.st.recognize_mic;
        p.button(r, "开始识别", Tone::Primary, Some(act(RecognizeAction::Start { mic })));
    }
    y = card.bottom + p.px(24);

    if !result.is_empty() {
        list(&mut p, &mut y, "识别结果", &result, false, false);
    }
    if !rec.alternatives.is_empty() {
        list(&mut p, &mut y, "其他候选", &rec.alternatives, true, false);
    }
    if rec.history.is_empty() {
        p.text(SMALL, rc(left, y, w, p.px(40)), "识别过的歌曲会保存在这里", &th.text_muted, CENTER);
    } else {
        list(&mut p, &mut y, "识别历史", &rec.history, false, true);
    }
    p.end_scroll();
}

pub(super) unsafe fn settings(h: HWND) {
    let Some(k) = tray::kernel() else { return };
    let rec = k.lock().unwrap().snapshot("Windows").recognition;
    let stored = rec.acr_secret_set;
    let fields = vec![
        Field::new("启用 ACRCloud（可识别翻唱与现场版）", if rec.acr_enabled { "1" } else { "" }, Kind::Switch),
        Field::new("主机", rec.acr_host, Kind::Text),
        Field::new("Access Key", rec.acr_key, Kind::Text),
        Field::new(if stored { "Access Secret（留空则保持不变）" } else { "Access Secret" }, "", Kind::Secret),
    ];
    let check = |v: &[String]| {
        if !v[0].is_empty() && (v[1].is_empty() || v[2].is_empty() || (v[3].is_empty() && !stored)) {
            return Err("启用前请填写完整的主机、Access Key 和 Access Secret。".into());
        }
        Result::Ok(())
    };
    let note = "在 acrcloud.com 创建 Audio & Video Recognition 项目后获得。Secret 使用 Windows 账户加密保存。";
    if let Some(v) = form::show(h, "ACRCloud 设置", note, "保存", fields, &check) {
        let [on, host, key, secret] = &v[..] else { return };
        let action = RecognizeAction::Acrcloud {
            enabled: !on.is_empty(),
            host: host.clone(),
            key: key.clone(),
            secret: (!secret.is_empty()).then(|| secret.clone()),
        };
        tray::run(h, command(action));
    }
}
