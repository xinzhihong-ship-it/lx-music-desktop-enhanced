//! Device sync: serve other devices, join another computer, and undo a merge.
use super::form::{self, Field, Kind};
use super::kit::*;
use super::*;
use lx_contract::{CloudAction, CloudDto, SyncAction, SyncChoiceDto, SyncDto, SYNC_MODES};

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
    p.switch(r.right - p.px(58), r.top + p.px(17), on, act(SyncAction::Serve { enabled: !on, port: None }));
    let y = r.top + p.px(46);
    if !on {
        let note = "手机版和其他电脑可以在「设置 → 同步」中连接到这里";
        p.text(CAPTION, rc(x, y, w, p.px(20)), note, &th.text_muted, LEFT);
        let label = format!("端口 {}", d.port);
        p.button(rc(x, y + p.px(32), p.px(96), p.px(28)), &label, Tone::Plain, Some(HitAction::Later(PostAction::SyncPort)));
        return;
    }
    if !d.running {
        let text = if d.message.is_empty() { "正在启动…" } else { &d.message };
        p.text(CAPTION, rc(x, y, w, p.px(20)), text, &th.accent, LEFT);
        p.button(rc(x, y + p.px(32), p.px(96), p.px(28)), "更换端口", Tone::Plain, Some(HitAction::Later(PostAction::SyncPort)));
        return;
    }
    p.text(CAPTION, rc(x, y, w, p.px(20)), "连接码，每台设备只需输入一次", &th.text_muted, LEFT);
    let code: Vec<String> = d.code.chars().map(String::from).collect();
    p.text(TITLE, rc(x, y + p.px(22), p.px(190), p.px(38)), &code.join(" "), &th.text_primary, LEFT);
    p.button(rc(r.right - p.px(80), y + p.px(28), p.px(60), p.px(28)), "更换", Tone::Plain, Some(act(SyncAction::RefreshCode)));
    let mut y = y + p.px(70);
    for ip in d.addresses.iter().take(3) {
        let url = format!("http://{ip}:{}", d.port);
        p.text(SMALL, rc(x, y, w - p.px(66), p.px(24)), &url, &th.text_secondary, LEFT);
        p.button(rc(r.right - p.px(70), y, p.px(50), p.px(24)), "复制", Tone::Quiet, Some(HitAction::Later(PostAction::CopyText(url))));
        y += p.px(26);
    }
    p.text(CAPTION, rc(x, r.bottom - p.px(34), w, p.px(20)), "数据以明文传输，请只在可信的网络中开启", &th.text_muted, LEFT);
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
        p.text(CAPTION, rc(x, y, w, p.px(20)), "使用另一台电脑显示的地址和连接码", &th.text_muted, LEFT);
        p.button(rc(x, y + p.px(32), p.px(96), p.px(28)), "连接…", Tone::Primary, form(false));
        return;
    }
    let live = d.running && d.message.is_empty();
    let state = if live { format!("已连接「{}」", d.server) } else { d.message.clone() };
    p.text(SMALL, rc(x, y, w, p.px(22)), &state, if live { &th.text_primary } else { &th.accent }, LEFT);
    p.text(CAPTION, rc(x, y + p.px(24), w, p.px(20)), &d.host, &th.text_muted, LEFT);
    let y = y + p.px(56);
    let mut bx = x;
    if d.needs_code {
        p.button(rc(bx, y, p.px(110), p.px(28)), "输入连接码…", Tone::Primary, form(true));
        bx += p.px(118);
    } else if !d.running {
        let again = act(SyncAction::Connect { host: d.host.clone(), code: String::new() });
        p.button(rc(bx, y, p.px(84), p.px(28)), "重新连接", Tone::Plain, Some(again));
        bx += p.px(92);
    }
    p.button(rc(bx, y, p.px(60), p.px(28)), "断开", Tone::Plain, Some(act(SyncAction::Disconnect)));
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
        p.text(CAPTION, rc(x, y, w, p.px(20)), "把歌单保存在自己的网盘或 NAS，不需要两台设备同时在线", &th.text_muted, LEFT);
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
    p.header("设备同步", "歌单和不喜欢的歌曲在设备之间保持一致");
    if !d.enabled {
        p.disabled("设备同步插件已停用", "integration.device-sync");
        if !cloud.enabled {
            return;
        }
        p.area.top += p.px(80);
    }
    let (left, w, gap) = (p.area.left, p.width(), p.px(16));
    let top = if !d.enabled { 0 } else if d.role == "server" && d.running { 46 + 70 + 26 * d.addresses.len().min(3) as i32 + 42 } else { 150 };
    let devices = if d.role == "server" { d.devices.len() as i32 } else { 0 };
    let section = |n: i32| if n > 0 { 34 + n * ROW + 24 } else { 0 };
    let content = p.px(d.choice.as_ref().map_or(0, |c| choice_height(c) + 16) + top + 24 + if cloud.enabled { 124 + 24 } else { 0 } + section(devices) + section(d.history.len() as i32));
    let mut y = p.scroll(content);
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
    if cloud.enabled {
        let r = rc(left, y, w, p.px(124));
        cloud_card(&mut p, r, cloud);
        y = r.bottom + p.px(24);
    }

    let line = p.hairline();
    if devices > 0 {
        p.text(HEADING, rc(left, y, w, p.px(26)), "已授权的设备", &th.text_primary, LEFT);
        p.text(CAPTION, rc(left + p.px(130), y + p.px(2), w - p.px(130), p.px(24)), &d.message, &th.accent, RIGHT);
        y += p.px(34);
        p.card(rc(left, y, w, devices * p.px(ROW)));
        for (i, dev) in d.devices.iter().enumerate() {
            let r = rc(left, y, w, p.px(ROW));
            if i > 0 {
                p.fill(rc(left + p.px(20), r.top, w - p.px(40), 1), 0, Some(line), None);
            }
            p.text(SMALL, rc(left + p.px(20), r.top + p.px(8), w - p.px(120), p.px(20)), &dev.name, &th.text_primary, LEFT);
            let kind = if dev.mobile { "手机" } else { "电脑" };
            let state = if dev.connected { "已连接".into() } else { format!("上次连接 {}", ago(dev.last)) };
            let color = if dev.connected { &th.accent } else { &th.text_muted };
            p.text(CAPTION, rc(left + p.px(20), r.top + p.px(28), w - p.px(120), p.px(18)), &format!("{kind}  ·  {state}"), color, LEFT);
            let ask = Confirm {
                title: "移除设备",
                text: format!("移除「{}」？它再次连接时需要新的连接码，已同步的歌单不受影响。", dev.name),
                button: "移除",
                command: command(SyncAction::RemoveDevice { id: dev.id.clone() }),
            };
            p.button(rc(r.right - p.px(72), r.top + p.px(13), p.px(56), p.px(28)), "移除", Tone::Quiet, Some(HitAction::Later(PostAction::Confirm(ask.into()))));
            y = r.bottom;
        }
        y += p.px(24);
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
            let note = format!("{}  ·  {} 个歌单  ·  {} 首歌曲", ago(k.id), k.lists, k.songs);
            p.text(CAPTION, rc(left + p.px(20), r.top + p.px(28), w - p.px(120), p.px(18)), &note, &th.text_muted, LEFT);
            let ask = Confirm {
                title: "恢复备份",
                text: format!("把本机歌单恢复到 {} 的状态？已连接的设备也会随之更改。当前内容会先备份。", ago(k.id)),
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
        tray::run(h, command(SyncAction::Serve { enabled: true, port: v[0].trim().parse().ok() }));
    }
}
/// `code_only` keeps the address and asks for a new code.
pub(super) unsafe fn connect(h: HWND, code_only: bool) {
    let Some(d) = current() else { return };
    let digits = |v: &str| v.trim().len() == 6 && v.trim().bytes().all(|b| b.is_ascii_digit());
    let check = |v: &[String]| {
        if !code_only && v[0].trim().is_empty() {
            Err("请输入地址".into())
        } else if v.last().is_some_and(|c| digits(c) || !code_only && c.trim().is_empty()) {
            Result::Ok(())
        } else {
            Err("连接码是 6 位数字".into())
        }
    };
    let mut fields = vec![Field::new("连接码", "", Kind::Text)];
    if !code_only {
        fields.insert(0, Field::new("地址，例如 http://192.168.1.10:23332", d.host.clone(), Kind::Text));
    }
    let note = "在另一台电脑的同步设置中查看。以前连接过的设备可以不填连接码。";
    if let Some(mut v) = form::show(h, "连接同步服务", if code_only { &d.host } else { note }, "连接", fields, &check) {
        let code = v.pop().unwrap_or_default();
        let host = v.pop().unwrap_or(d.host);
        tray::run(h, command(SyncAction::Connect { host, code }));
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
