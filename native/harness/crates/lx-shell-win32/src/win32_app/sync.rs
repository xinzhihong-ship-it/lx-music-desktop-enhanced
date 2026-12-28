//! Device sync: serve other devices, join another computer, and undo a merge.
use super::form::{self, Field, Kind};
use super::kit::*;
use super::*;
use lx_contract::{CloudAction, CloudDto, SyncAction, SyncAskedDto, SyncChoiceDto, SyncDto, SYNC_KINDS, SYNC_MODES};

fn command(action: SyncAction) -> KernelCommand {
    KernelCommand::Sync { action }
}
fn act(action: SyncAction) -> HitAction {
    HitAction::Run(command(action))
}

pub(super) fn ago(time: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    match now.saturating_sub(time) / 60_000 {
        0 => "刚刚".into(),
        m @ 1..=59 => format!("{m} 分钟前"),
        m if m < 24 * 60 => format!("{} 小时前", m / 60),
        m => format!("{} 天前", m / 1440),
    }
}

const ROW: i32 = 54;

unsafe fn choice_card(p: &mut Pane, r: RECT, c: &SyncChoiceDto) {
    let th = p.th;
    p.fill(r, 12, Some(argb(&th.accent_soft, 255)), None);
    let (x, w) = (r.left + p.px(20), r.right - r.left - p.px(40));
    let lists = c.kind == "list";
    let what = if lists { "歌单" } else { "不喜欢的歌曲" };
    p.text(HEADING, rc(x, r.top + p.px(16), w, p.px(26)), &format!("与「{}」首次同步{what}，两边都有内容", c.device), &th.text_primary, LEFT);
    let note = "合并会保留两边的歌曲并去重；覆盖会替换其中一边。操作前本机会自动备份，可在下方恢复。";
    p.text(CAPTION, rc(x, r.top + p.px(42), w, p.px(20)), note, &th.text_secondary, LEFT);
    let gap = p.px(10);
    let bw = (w - gap) / 2;
    let modes = if lists { &SYNC_MODES[..] } else { &SYNC_MODES[..4] };
    for (i, (mode, label)) in modes.iter().enumerate() {
        let i = i as i32;
        let b = rc(x + i % 2 * (bw + gap), r.top + p.px(74) + i / 2 * p.px(40), bw, p.px(32));
        let label = if lists { (*label).into() } else { label.replace("同名歌单", "规则").replace("歌单", "规则") };
        let tone = if i == 0 { Tone::Primary } else { Tone::Plain };
        p.button(b, &label, tone, Some(act(SyncAction::Choose { mode: (*mode).into() })));
    }
    let y = r.top + p.px(74) + (modes.len() as i32 + 1) / 2 * p.px(40);
    p.button(rc(x + w / 2 - p.px(60), y, p.px(120), p.px(28)), "取消同步", Tone::Quiet, Some(act(SyncAction::Choose { mode: "cancel".into() })));
}
fn choice_height(c: &SyncChoiceDto) -> i32 {
    74 + 40 * if c.kind == "list" { 3 } else { 2 } + 40
}

unsafe fn server_card(p: &mut Pane, r: RECT, d: &SyncDto) {
    if own::hidden("让其他设备连接本机") {
        return;
    }
    let th = p.th;
    p.card(r);
    let (x, w) = (r.left + p.px(20), r.right - r.left - p.px(40));
    let on = d.role == "server";
    p.text(HEADING, rc(x, r.top + p.px(16), w - p.px(60), p.px(24)), "让其他设备连接本机", &th.text_primary, LEFT);
    if on {
        p.switch(r.right - p.px(58), r.top + p.px(17), on, act(SyncAction::Serve { enabled: false, port: None, remote: None }));
    }
    let y = r.top + p.px(46);
    if !on {
        p.text(CAPTION, rc(x, y, w, p.px(20)), "显示二维码，另一台设备扫一下就连上，不在同一个网络也可以", &th.text_muted, LEFT);
        let bw = p.chip_width("显示二维码") + p.px(12);
        p.button(rc(x, y + p.px(32), bw, p.px(28)), "显示二维码", Tone::Primary, Some(act(SyncAction::Serve { enabled: true, port: None, remote: Some(true) })));
        let label = format!("端口 {}", d.port);
        p.button(rc(x + bw + p.px(8), y + p.px(32), p.px(96), p.px(28)), &label, Tone::Plain, Some(HitAction::Later(PostAction::SyncPort)));
        return;
    }
    if !d.running {
        let text = if d.message.is_empty() { "正在启动…" } else { &d.message };
        p.text(CAPTION, rc(x, y, w, p.px(20)), text, &th.accent, LEFT);
        p.button(rc(x, y + p.px(32), p.px(96), p.px(28)), "更换端口", Tone::Plain, Some(HitAction::Later(PostAction::SyncPort)));
        return;
    }
    let (y, side) = (y + p.px(8), p.px(CODE));
    code(p, rc(x, y, side, side), &d.qr);
    // Beside it, what to do with it and the way without a camera.
    let (tx, tw) = (x + side + p.px(18), w - side - p.px(18));
    p.text(SMALL, rc(tx, y, tw, p.px(22)), "用另一台设备扫一扫", &th.text_primary, LEFT);
    p.text(CAPTION, rc(tx, y + p.px(22), tw, p.px(20)), "手机也可以用系统相机扫", &th.text_muted, LEFT);
    p.button(rc(tx, y + p.px(50), p.px(84), p.px(28)), "复制链接", Tone::Plain, Some(HitAction::Later(PostAction::CopyText(d.invite.clone()))));
    p.button(rc(tx + p.px(92), y + p.px(50), p.px(64), p.px(28)), "换一个", Tone::Plain, Some(act(SyncAction::RefreshCode)));
    p.text(CAPTION, rc(tx, y + p.px(92), tw, p.px(20)), "或者输入地址和连接码", &th.text_muted, LEFT);
    let digits: Vec<String> = d.code.chars().map(String::from).collect();
    p.text(HEADING, rc(tx, y + p.px(112), tw, p.px(28)), &digits.join(" "), &th.text_primary, LEFT);
    for (i, ip) in d.addresses.iter().take(2).enumerate() {
        let url = format!("http://{ip}:{}", d.port);
        let line = rc(tx, y + p.px(140 + 20 * i as i32), tw, p.px(20));
        p.text(CAPTION, line, &url, &th.text_secondary, LEFT);
        p.hit(line, HitAction::Later(PostAction::CopyText(url)));
    }
    let y = y + side + p.px(16);
    p.text(SMALL, rc(x, y, w - p.px(150), p.px(22)), "不同网络也能连接", &th.text_primary, LEFT);
    p.switch(r.right - p.px(58), y + p.px(8), d.remote, act(SyncAction::Remote { enabled: !d.remote, relay: None }));
    if d.remote {
        let bw = p.chip_width("中转…");
        p.button(rc(r.right - p.px(72) - bw, y + p.px(6), bw, p.px(26)), "中转…", Tone::Plain, Some(HitAction::Later(PostAction::SyncRelay)));
    }
    let state = match d.far.as_str() {
        _ if !d.remote => "现在只有同一个网络里的设备能连接，歌单以明文传输",
        "" | "starting" => "正在准备，几秒后就能在其他网络里扫码",
        "on" => "尽量直连，连不通时经过中转，内容全程加密",
        "offline" => "连不上中转服务器，现在只有同一个网络能连接",
        other => other,
    };
    p.text(CAPTION, rc(x, y + p.px(22), w - p.px(130), p.px(20)), state, &th.text_muted, LEFT);
}
const CODE: i32 = 184;
/// The code to scan, black on white in every theme, with whole pixels for every module.
unsafe fn code(p: &mut Pane, r: RECT, rows: &str) {
    p.fill(r, 12, Some(argb_rgb(255, 255, 255, 255)), None);
    let rows: Vec<&[u8]> = rows.split(' ').map(str::as_bytes).collect();
    let (side, count) = (r.right - r.left, rows.len() as i32);
    let one = side / (count + 4);
    if count < 21 || one < 1 {
        return;
    }
    let (left, top) = (r.left + (side - one * count) / 2, r.top + (side - one * count) / 2);
    let black = CreateSolidBrush(0);
    for (y, row) in rows.iter().enumerate() {
        let mut from = 0;
        for part in row.chunk_by(|a, b| a == b) {
            if part[0] == b'1' {
                let run = rc(left + from * one, top + y as i32 * one, part.len() as i32 * one, one);
                FillRect(p.dc, &run, black);
            }
            from += part.len() as i32;
        }
    }
    DeleteObject(black);
}
unsafe fn asked_card(p: &mut Pane, r: RECT, a: &SyncAskedDto) {
    let th = p.th;
    p.fill(r, 12, Some(argb(&th.accent_soft, 255)), None);
    let (x, w) = (r.left + p.px(20), r.right - r.left - p.px(40));
    p.text(HEADING, rc(x, r.top + p.px(16), w, p.px(26)), &format!("和「{}」同步吗？", a.device), &th.text_primary, LEFT);
    let note = if a.replaces { "现在的同步连接会断开，改为连接它。不认识这台设备就不要连接。" } else { "选一个方向就开始连接，被替换的内容会先备份。不认识这台设备就不要连接。" };
    p.text(CAPTION, rc(x, r.top + p.px(42), w, p.px(20)), note, &th.text_secondary, LEFT);
    let mut bx = x;
    let ways = [("它同步到本机", Tone::Primary, Some("take")), ("本机同步到它", Tone::Plain, Some("give")), ("两边合并", Tone::Plain, Some("both")), ("不连接", Tone::Quiet, None)];
    for (label, tone, way) in ways {
        let bw = p.chip_width(label) + p.px(12);
        p.button(rc(bx, r.top + p.px(74), bw, p.px(30)), label, tone, Some(act(SyncAction::Join { accept: way.is_some(), way: way.map(String::from) })));
        bx += bw + p.px(8);
    }
}

unsafe fn client_card(p: &mut Pane, r: RECT, d: &SyncDto) {
    if own::hidden("连接到另一台设备") {
        return;
    }
    let th = p.th;
    p.card(r);
    let (x, w) = (r.left + p.px(20), r.right - r.left - p.px(40));
    p.text(HEADING, rc(x, r.top + p.px(16), w, p.px(24)), "连接到另一台设备", &th.text_primary, LEFT);
    let y = r.top + p.px(46);
    let form = |code| Some(HitAction::Later(PostAction::SyncConnect(code)));
    if d.role != "client" {
        p.text(CAPTION, rc(x, y, w, p.px(20)), "粘贴另一台设备的同步链接，或者输入它的地址和连接码", &th.text_muted, LEFT);
        p.button(rc(x, y + p.px(32), p.px(96), p.px(28)), "连接…", Tone::Primary, form(false));
        let bw = p.chip_width("从图片识别二维码…");
        p.button(rc(x + p.px(104), y + p.px(32), bw, p.px(28)), "从图片识别二维码…", Tone::Plain, Some(HitAction::Later(PostAction::SyncPicture)));
        return;
    }
    let live = d.running && d.message.is_empty();
    let state = if live { format!("已连接「{}」", d.server) } else { d.message.clone() };
    p.text(SMALL, rc(x, y, w, p.px(22)), &state, if live { &th.text_primary } else { &th.accent }, LEFT);
    let way = match d.way.as_str() {
        "near" => "同一个网络",
        "direct" => "不同网络，直接连接",
        "relay" => "不同网络，经过中转",
        _ if d.host.starts_with("lxmusic:") => "扫码连接",
        _ => &d.host,
    };
    p.text(CAPTION, rc(x, y + p.px(24), w, p.px(20)), way, &th.text_muted, LEFT);
    let y = y + p.px(56);
    let mut bx = x;
    if d.needs_code {
        p.button(rc(bx, y, p.px(110), p.px(28)), "输入连接码…", Tone::Primary, form(true));
        bx += p.px(118);
    } else if !d.running {
        let again = act(SyncAction::Connect { host: d.host.clone(), code: String::new(), way: None });
        p.button(rc(bx, y, p.px(84), p.px(28)), "重新连接", Tone::Plain, Some(again));
        bx += p.px(92);
    }
    p.button(rc(bx, y, p.px(60), p.px(28)), "断开", Tone::Plain, Some(act(SyncAction::Disconnect)));
}

const ASKED: i32 = 122;
const WHAT: i32 = 52 + 5 * 38 + 32;
unsafe fn what_card(p: &mut Pane, r: RECT, d: &SyncDto) {
    if own::hidden("同步内容") {
        return;
    }
    let th = p.th;
    p.card(r);
    let (x, w) = (r.left + p.px(20), r.right - r.left - p.px(40));
    p.text(HEADING, rc(x, r.top + p.px(16), w, p.px(24)), "同步内容", &th.text_primary, LEFT);
    let mut y = r.top + p.px(48);
    for (kind, name) in SYNC_KINDS {
        let on = d.kinds.iter().any(|k| k == kind);
        p.text(SMALL, rc(x, y, w - p.px(150), p.px(34)), name, &th.text_primary, LEFT);
        p.switch(r.right - p.px(58), y + p.px(6), on, act(SyncAction::Share { kind: kind.into(), enabled: !on }));
        if on && matches!(kind, "source" | "plugin") {
            let bw = p.chip_width("选择…");
            p.button(rc(r.right - p.px(72) - bw, y + p.px(4), bw, p.px(26)), "选择…", Tone::Plain, Some(HitAction::Later(PostAction::SyncPick(kind))));
        }
        y += p.px(38);
    }
    p.text(CAPTION, rc(x, y + p.px(2), w, p.px(20)), "设置只在选了从哪台同步到哪台时复制。音源和插件只在新版播放器之间同步，在一台上删除，不影响另一台", &th.text_muted, LEFT);
}
/// Which sources or plugins other devices get.
pub(super) unsafe fn pick(h: HWND, kind: &str) {
    let Some(snap) = picked::state() else { return };
    let items = snap.plugins.iter().filter(|r| !r.built_in && (r.manifest.group == lx_contract::PluginGroup::Source) == (kind == "source")).map(|r| {
        let one = format!("{kind}:{}", if kind == "source" { &r.manifest.name } else { &r.manifest.id });
        let on = !snap.sync.left_out.contains(&one);
        tray::Item::Mark(r.manifest.name.clone(), on, act(SyncAction::Pick { one, enabled: !on }))
    }).collect::<Vec<_>>();
    if items.is_empty() {
        form::show(h, "还没有可以选择的内容", "导入音源或安装插件以后，可以在这里挑选要同步的。", "好", vec![], &|_| Result::Ok(()));
    } else {
        tray::choose(h, items);
    }
}

unsafe fn cloud_card(p: &mut Pane, r: RECT, c: &CloudDto) {
    if own::hidden("WebDAV 云端") {
        return;
    }
    let th = p.th;
    p.card(r);
    let (x, w) = (r.left + p.px(20), r.right - r.left - p.px(40));
    p.text(HEADING, rc(x, r.top + p.px(16), w - p.px(200), p.px(24)), "WebDAV 云端", &th.text_primary, LEFT);
    let y = r.top + p.px(46);
    let form = HitAction::Later(PostAction::CloudForm);
    let by = r.top + p.px(76);
    if c.url.is_empty() {
        p.text(CAPTION, rc(x, y, w, p.px(20)), "歌单存在自己的网盘或 NAS，不用两台同时在线", &th.text_muted, LEFT);
        p.button(rc(x, by, p.px(96), p.px(28)), "设置…", Tone::Primary, Some(form));
        return;
    }
    let run = |action| Some(HitAction::Run(KernelCommand::Cloud { action }));
    p.text(CAPTION, rc(r.right - p.px(170), r.top + p.px(17), p.px(104), p.px(22)), "自动同步", &th.text_secondary, RIGHT);
    p.switch(r.right - p.px(58), r.top + p.px(17), c.auto, HitAction::Run(KernelCommand::Cloud { action: CloudAction::Auto { enabled: !c.auto } }));
    let last = if c.last_sync == 0 { "尚未同步歌单".into() } else { format!("上次同步 {}", ago(c.last_sync)) };
    let state = if c.busy { "正在同步…" } else if c.message.is_empty() { &last } else { &c.message };
    p.text(CAPTION, rc(x, y, w, p.px(20)), &format!("{state}  ·  {}", c.url), &th.text_muted, LEFT);
    p.button(rc(x, by, p.px(84), p.px(28)), "立即同步", Tone::Soft, run(CloudAction::Sync).filter(|_| !c.busy));
    p.button(rc(x + p.px(92), by, p.px(64), p.px(28)), "设置…", Tone::Plain, Some(form));
    p.button(rc(x + p.px(164), by, p.px(64), p.px(28)), "更多…", Tone::Plain, Some(HitAction::Later(PostAction::CloudMenu)).filter(|_| !c.busy));
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let (d, cloud) = (&snap.sync, &snap.cloud);
    let th = p.th;
    p.header("设备同步", "在设备之间保持一致，内容可以自己选");
    if !d.enabled {
        p.disabled("设备同步插件已停用", "integration.device-sync");
        if !cloud.enabled {
            return;
        }
        p.area.top += p.px(80);
    }
    let (left, w, gap) = (p.area.left, p.width(), p.px(16));
    let top = if !d.enabled { 0 } else if d.role == "server" && d.running { 54 + CODE + 16 + 60 } else { 150 };
    // This one is the first.
    let devices = if !d.enabled { 0 } else if d.role == "off" { 1 } else { 1 + d.devices.len() as i32 };
    let section = |n: i32| if n > 0 { 34 + n * ROW + 24 } else { 0 };
    let content = p.px(d.choice.as_ref().map_or(0, |c| choice_height(c) + 16) + if d.asked.is_some() { ASKED + 16 } else { 0 } + top + 24 + if d.enabled { WHAT + 16 } else { 0 } + if cloud.enabled { 124 + 24 } else { 0 } + section(devices) + section(d.history.len() as i32));
    let mut y = p.scroll(content);
    if let Some(a) = &d.asked {
        let r = rc(left, y, w, p.px(ASKED));
        asked_card(&mut p, r, a);
        y = r.bottom + gap;
    }
    if let Some(c) = &d.choice {
        let r = rc(left, y, w, p.px(choice_height(c)));
        choice_card(&mut p, r, c);
        y = r.bottom + gap;
    }
    let half = (w - gap) / 2;
    if d.enabled {
        let tall = p.px(top);
        server_card(&mut p, rc(left, y, half, tall), d);
        client_card(&mut p, rc(left + half + gap, y, half, tall), d);
        y += tall + gap;
    }
    let line = p.hairline();
    if devices > 0 {
        p.text(HEADING, rc(left, y, w, p.px(26)), "设备", &th.text_primary, LEFT);
        p.text(CAPTION, rc(left + p.px(130), y + p.px(2), w - p.px(130), p.px(24)), &d.message, &th.accent, RIGHT);
        y += p.px(34);
        p.card(rc(left, y, w, devices * p.px(ROW)));
        let r = rc(left, y, w, p.px(ROW));
        p.text(SMALL, rc(left + p.px(20), r.top + p.px(8), w - p.px(120), p.px(20)), &d.name, &th.text_primary, LEFT);
        let note = if devices == 1 { "这台设备。连接以后，对方会出现在这里，随时可以选从哪台同步到哪台" } else { "这台设备" };
        p.text(CAPTION, rc(left + p.px(20), r.top + p.px(28), w - p.px(120), p.px(18)), note, &th.text_muted, LEFT);
        p.button(rc(r.right - p.px(72), r.top + p.px(13), p.px(56), p.px(28)), "改名", Tone::Quiet, Some(HitAction::Later(PostAction::SyncName)));
        y = r.bottom;
        for dev in d.devices.iter().take(devices as usize - 1) {
            let r = rc(left, y, w, p.px(ROW));
            p.fill(rc(left + p.px(20), r.top, w - p.px(40), 1), 0, Some(line), None);
            let mut bx = r.right - p.px(16);
            let mut put = |p: &mut Pane, label: &str, tone, ask: Confirm| {
                let bw = p.chip_width(label).max(p.px(56));
                bx -= bw;
                p.button(rc(bx, r.top + p.px(13), bw, p.px(28)), label, tone, Some(HitAction::Later(PostAction::Confirm(ask.into()))));
                bx -= p.px(8);
            };
            if d.role == "server" {
                put(&mut p, "移除", Tone::Quiet, Confirm {
                    title: "移除设备",
                    text: format!("移除「{}」？它再次连接时需要新的连接码，已同步的歌单不受影响。", dev.name),
                    button: "移除",
                    command: command(SyncAction::RemoveDevice { id: dev.id.clone() }),
                });
            }
            if dev.copies {
                let copy = |way: &str| command(SyncAction::Copy { id: dev.id.clone(), way: way.into() });
                put(&mut p, "本机同步到它", Tone::Plain, Confirm {
                    title: "同步到那台设备",
                    text: format!("把这台设备的内容同步到「{}」？它的设置、音源会换成这台设备的，原来的设置会先备份。歌单一直是两边相同的。", dev.name),
                    button: "同步",
                    command: copy("give"),
                });
                put(&mut p, "同步到本机", Tone::Plain, Confirm {
                    title: "同步到本机",
                    text: format!("把「{}」的内容同步到这台设备？设置、音源会换成它的，原来的设置会先备份。歌单一直是两边相同的。", dev.name),
                    button: "同步",
                    command: copy("take"),
                });
            }
            let tw = bx - left - p.px(20);
            p.text(SMALL, rc(left + p.px(20), r.top + p.px(8), tw, p.px(20)), &dev.name, &th.text_primary, LEFT);
            let kind = match dev.kind.as_str() {
                "phone" => "手机",
                "tablet" => "平板",
                "car" => "车机",
                "mobile" => "手机或车机",
                _ => "电脑",
            };
            let state = if !dev.connected { format!("上次连接 {}", ago(dev.last)) } else if dev.copies { "已连接".into() } else { "已连接  ·  只能同步歌单".into() };
            let color = if dev.connected { &th.accent } else { &th.text_muted };
            p.text(CAPTION, rc(left + p.px(20), r.top + p.px(28), tw, p.px(18)), &format!("{kind}  ·  {state}"), color, LEFT);
            y = r.bottom;
        }
        y += p.px(24);
    }
    if d.enabled {
        let r = rc(left, y, w, p.px(WHAT));
        what_card(&mut p, r, d);
        y = r.bottom + gap;
    }
    if cloud.enabled {
        let r = rc(left, y, w, p.px(124));
        cloud_card(&mut p, r, cloud);
        y = r.bottom + p.px(24);
    }

    if !d.history.is_empty() {
        p.text(HEADING, rc(left, y, w, p.px(26)), "同步前的备份", &th.text_primary, LEFT);
        y += p.px(34);
        p.card(rc(left, y, w, d.history.len() as i32 * p.px(ROW)));
        for (i, k) in d.history.iter().enumerate() {
            let r = rc(left, y, w, p.px(ROW));
            if i > 0 {
                p.fill(rc(left + p.px(20), r.top, w - p.px(40), 1), 0, Some(line), None);
            }
            p.text(SMALL, rc(left + p.px(20), r.top + p.px(8), w - p.px(120), p.px(20)), &k.reason, &th.text_primary, LEFT);
            let note = if k.settings { format!("{}  ·  设置", ago(k.id)) } else { format!("{}  ·  {} 个歌单  ·  {} 首歌曲", ago(k.id), k.lists, k.songs) };
            p.text(CAPTION, rc(left + p.px(20), r.top + p.px(28), w - p.px(120), p.px(18)), &note, &th.text_muted, LEFT);
            let ask = Confirm {
                title: "恢复备份",
                text: if k.settings { format!("把本机设置恢复到 {} 的状态？只改这台设备。当前设置会先备份。", ago(k.id)) } else { format!("把本机歌单恢复到 {} 的状态？已连接的设备也会随之更改。当前内容会先备份。", ago(k.id)) },
                button: "恢复",
                command: command(SyncAction::Restore { id: k.id }),
            };
            p.button(rc(r.right - p.px(72), r.top + p.px(13), p.px(56), p.px(28)), "恢复", Tone::Plain, Some(HitAction::Later(PostAction::Confirm(ask.into()))));
            y = r.bottom;
        }
    }
    p.end_scroll();
}

unsafe fn current() -> Option<SyncDto> {
    Some(tray::kernel()?.lock().unwrap_or_else(|e| e.into_inner()).snapshot("Win32").sync)
}
pub(super) unsafe fn port(h: HWND) {
    let Some(d) = current() else { return };
    let check = |v: &[String]| match v[0].trim().parse::<u16>() {
        Result::Ok(n) if n > 0 => Result::Ok(()),
        _ => Err("请输入 1 到 65535 之间的数字".into()),
    };
    let fields = vec![Field::new("端口", d.port.to_string(), Kind::Text)];
    if let Some(v) = form::show(h, "同步端口", "其他设备连接时使用的端口，默认 23332", "开启同步", fields, &check) {
        tray::run(h, command(SyncAction::Serve { enabled: true, port: v[0].trim().parse().ok(), remote: None }));
    }
}
/// `code_only` keeps the address and asks for a new code.
pub(super) unsafe fn connect(h: HWND, code_only: bool) {
    let Some(d) = current() else { return };
    // Another player shows six digits. A server of its own has a password of any length.
    let check = |v: &[String]| {
        if !code_only && v[0].trim().is_empty() {
            Err("请输入地址".into())
        } else if !code_only && v[0].trim().starts_with("lxmusic://sync/") || v.last().is_some_and(|c| !code_only || !c.trim().is_empty()) {
            Result::Ok(())
        } else {
            Err("请输入连接码或密码".into())
        }
    };
    let mut fields = vec![Field::new("连接码或密码", "", Kind::Text)];
    if !code_only {
        fields.insert(0, Field::new("同步链接，或者地址，例如 http://192.168.1.10:23332", d.host.clone(), Kind::Text));
    }
    let note = "连接码在另一台设备的「设备同步」里查看；单独部署的同步服务，填你在它那里设置的密码。用链接，或者以前连接过的设备，可以不填。";
    if let Some(mut v) = form::show(h, "连接同步服务", if code_only { &d.host } else { note }, "连接", fields, &check) {
        let code = v.pop().unwrap_or_default();
        let host = v.pop().unwrap_or(d.host.clone());
        // One that was here before comes back as it was.
        let known = code.trim().is_empty() && (host == d.host || !host.trim().starts_with("lxmusic:"));
        join(h, host, code, known);
    }
}
/// Connects after the user has said which way everything goes.
unsafe fn join(h: HWND, host: String, code: String, known: bool) {
    let mut way = None;
    if !known {
        let labels = ["对方 → 本机：本机改成和它一样", "本机 → 对方：它改成和本机一样", "两边合并，设置各用各的"];
        way = match tray::menu(h, &labels.map(String::from)) {
            1 => Some("take".into()),
            2 => Some("give".into()),
            3 => Some("both".into()),
            _ => return,
        };
    }
    tray::run(h, command(SyncAction::Connect { host, code, way }));
}
pub(super) unsafe fn rename(h: HWND) {
    let Some(d) = current() else { return };
    if let Some(name) = form::ask(h, "这台设备的名称", &d.name) {
        tray::run(h, command(SyncAction::Name { name }));
    }
}

/// The code of another device in a photo or a screenshot.
pub(super) unsafe fn picture(h: HWND) {
    let Some(path) = pick_file_named(h, "选择二维码的图片", "图片\0*.png;*.jpg;*.jpeg;*.webp;*.gif\0", false, "png", "") else { return };
    let Some(k) = tray::kernel() else { return };
    let read = k.lock().unwrap_or_else(|e| e.into_inner()).code_reader();
    let text = read.zip(std::fs::read(path).ok()).and_then(|(read, data)| read(&data).ok()).flatten().unwrap_or_default();
    if text.starts_with("lxmusic://sync/") {
        join(h, text, String::new(), false);
    } else {
        k.lock().unwrap_or_else(|e| e.into_inner()).set_notice(if text.is_empty() { "图片里没有找到二维码" } else { "这不是播放器的同步二维码" });
        InvalidateRect(h, null(), 0);
    }
}
pub(super) unsafe fn relay(h: HWND) {
    let Some(d) = current() else { return };
    let check = |v: &[String]| if v[0].trim().is_empty() || v[0].trim().starts_with("https://") || v[0].trim().starts_with("http://") { Result::Ok(()) } else { Err("地址以 https:// 开头，留空恢复公共服务器".into()) };
    let note = "平时用 iroh 的公共服务器，在国外，免费但不保证一直可用。可以换成自己架设的 iroh-relay，留空恢复公共服务器。它只转发加密后的数据。";
    if let Some(mut v) = form::show(h, "中转服务器", note, "保存", vec![Field::new("地址，例如 https://relay.example.com", d.relay, Kind::Text)], &check) {
        tray::run(h, command(SyncAction::Remote { enabled: true, relay: Some(v.remove(0)) }));
    }
}

pub(super) unsafe fn cloud(h: HWND) {
    let Some(c) = tray::kernel().map(|k| k.lock().unwrap_or_else(|e| e.into_inner()).snapshot("Win32").cloud) else { return };
    let check = |v: &[String]| {
        if v[0].trim().is_empty() || v[0].starts_with("https://") || v[0].starts_with("http://") {
            Result::Ok(())
        } else {
            Err("地址以 https:// 或 http:// 开头，留空则清除设置".into())
        }
    };
    let password = if c.pass_set { "应用密码（留空沿用已保存的）" } else { "应用密码" };
    let fields = vec![
        Field::new("服务器地址", c.url.clone(), Kind::Text),
        Field::new("用户名", c.user, Kind::Text),
        Field::new(password, "", Kind::Secret),
        Field::new("文件夹", c.path, Kind::Text),
        Field::new("歌单变化后自动同步", if c.auto || c.url.is_empty() { "1" } else { "" }, Kind::Switch),
    ];
    let note = "与原版使用相同的文件。密码加密后只保存在这台电脑上，建议使用 HTTPS。";
    let Some(v) = form::show(h, "WebDAV 同步", note, "保存", fields, &check) else { return };
    let [url, user, pass, path, auto] = &v[..] else { return };
    let action = CloudAction::Configure {
        url: url.trim().into(),
        user: user.clone(),
        pass: (!pass.is_empty()).then(|| pass.clone()),
        path: path.clone(),
        auto: !auto.is_empty(),
    };
    tray::run(h, KernelCommand::Cloud { action });
}
pub(super) unsafe fn cloud_menu(h: HWND) {
    let labels = ["用本机歌单覆盖云端…", "用云端歌单覆盖本机…", "", "上传自定义音源…", "下载自定义音源…"];
    let (title, text, button, action) = match tray::menu(h, &labels.map(String::from)) {
        1 => ("覆盖云端", "云端的全部歌单会换成本机的歌单，其他设备同步后也会随之改变。", "覆盖云端", CloudAction::Upload),
        2 => ("覆盖本机", "本机的全部歌单会换成云端的歌单。当前歌单会先备份，可在本页恢复。", "覆盖本机", CloudAction::Download),
        4 => ("上传音源", "云端的自定义音源会换成本机已启用的音源。", "上传", CloudAction::UploadSources),
        5 => ("下载音源", "安装云端保存的自定义音源。请只安装来源可信的脚本。", "下载并安装", CloudAction::DownloadSources),
        _ => return,
    };
    Confirm { title, text: text.into(), button, command: KernelCommand::Cloud { action } }.ask(h);
}

/// Edit the rules that hide songs.
pub(super) unsafe fn dislikes(h: HWND) {
    let Some(rules) = tray::kernel().map(|k| k.lock().unwrap_or_else(|e| e.into_inner()).snapshot("Win32").dislike_rules) else { return };
    let note = "每行一条：「歌名@歌手」屏蔽一首歌，「歌名」屏蔽所有同名歌曲，「@歌手」屏蔽该歌手。清空即可全部恢复。";
    let fields = vec![Field::new("不喜欢的歌曲", rules.replace('\n', "\r\n"), Kind::Lines)];
    if let Some(mut v) = form::show(h, "屏蔽规则", note, "保存", fields, &|_| Result::Ok(())) {
        let rules = v.remove(0);
        let cmd = if rules.trim().is_empty() { KernelCommand::ClearDislikes } else { KernelCommand::SetDislikeRules { rules } };
        tray::run(h, cmd);
    }
}
