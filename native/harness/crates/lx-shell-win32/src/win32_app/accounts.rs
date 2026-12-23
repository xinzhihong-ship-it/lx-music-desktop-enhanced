//! Platform accounts: sign in, own playlists and daily recommendations.
use super::form::{self, Field, Kind};
use super::kit::*;
use super::*;
use lx_contract::{AccountAction, AccountDto, AccountLoginDto};

const PLATFORMS: [(&str, &str); 4] = [("wy", "网易云音乐"), ("tx", "QQ 音乐"), ("kg", "酷狗音乐"), ("bili", "哔哩哔哩")];

fn command(action: AccountAction) -> KernelCommand {
    KernelCommand::Account { action }
}
fn act(action: AccountAction) -> HitAction {
    HitAction::Run(command(action))
}
fn scan(source: &str, wechat: bool) -> HitAction {
    act(AccountAction::Scan { source: source.into(), wechat })
}

unsafe fn login_card(p: &mut Pane, r: RECT, login: &AccountLoginDto) {
    let th = p.th;
    p.card(r);
    let side = p.px(176);
    let plate = rc(r.left + p.px(20), r.top + p.px(20), side, side);
    p.fill(plate, 12, Some(argb_rgb(255, 255, 255, 255)), None);
    let live = matches!(login.stage.as_str(), "waiting" | "scanned");
    match &login.picture {
        Some(code) if live && !p.g.is_null() => {
            let pad = p.px(10);
            let inner = rc(plate.left + pad, plate.top + pad, side - pad * 2, side - pad * 2);
            draw_picture(p.g, code, inner, 0., false);
        }
        _ => {
            let text = match login.stage.as_str() {
                "starting" if login.scan => "正在获取二维码",
                "starting" => "正在验证",
                "expired" => "二维码已失效",
                _ => "登录未完成",
            };
            p.text(CAPTION, plate, text, "#6E6E73", CENTER);
        }
    }
    if login.stage == "scanned" && !p.g.is_null() {
        p.fill(plate, 12, Some(argb_rgb(255, 255, 255, 225)), None);
        p.text(SMALL, plate, "已扫码", "#1D1D1F", CENTER);
    }
    let x = plate.right + p.px(28);
    let w = r.right - x - p.px(20);
    let app = if login.wechat { "微信" } else { login.label.as_str() };
    let title = if login.scan { format!("用{app}扫码登录") } else { format!("登录{}", login.label) };
    p.text(HEADING, rc(x, r.top + p.px(30), w, p.px(28)), &title, &th.text_primary, LEFT);
    let (text, color) = match login.stage.as_str() {
        "starting" => ("请稍候…".to_string(), &th.text_secondary),
        "waiting" => (format!("打开手机上的{app}，扫描左侧二维码"), &th.text_secondary),
        "scanned" => ("已扫码，请在手机上确认登录".into(), &th.accent),
        "expired" => ("二维码已失效，请重新获取".into(), &th.accent),
        _ => (login.message.clone(), &th.accent),
    };
    p.text(SMALL, rc(x, r.top + p.px(64), w, p.px(22)), &text, color, LEFT);
    let note = "登录状态用 Windows 账户加密，只保存在这台电脑上";
    p.text(CAPTION, rc(x, r.top + p.px(90), w, p.px(20)), note, &th.text_muted, LEFT);
    let y = r.top + p.px(150);
    let mut x = x;
    if login.scan {
        let again = matches!(login.stage.as_str(), "expired" | "failed");
        let tone = if again { Tone::Primary } else { Tone::Plain };
        p.button(rc(x, y, p.px(104), p.px(30)), "换个二维码", tone, Some(scan(&login.source, login.wechat)));
        x += p.px(112);
    }
    p.button(rc(x, y, p.px(72), p.px(30)), "取消", Tone::Plain, Some(act(AccountAction::Cancel)));
}

unsafe fn empty(p: &mut Pane, y: i32) {
    let th = p.th;
    let (left, w) = (p.area.left, p.width());
    let r = rc(left, y, w, p.px(210));
    p.card(r);
    p.text(HEADING, rc(left, y + p.px(34), w, p.px(28)), "登录你常用的音乐平台", &th.text_primary, CENTER);
    let note = "用手机扫码即可，登录后可以打开自己的歌单、每日推荐，并把歌曲加入平台歌单";
    p.text(CAPTION, rc(left, y + p.px(64), w, p.px(20)), note, &th.text_muted, CENTER);
    let (bw, gap) = (p.px(124), p.px(10));
    let mut x = left + (w - bw * 4 - gap * 3) / 2;
    for (source, name) in PLATFORMS {
        p.button(rc(x, y + p.px(104), bw, p.px(34)), name, Tone::Soft, Some(scan(source, false)));
        x += bw + gap;
    }
    let half = p.px(140);
    let more = rc(left + w / 2 - half, y + p.px(150), half * 2, p.px(28));
    p.button(more, "微信扫码或粘贴 Cookie…", Tone::Quiet, Some(HitAction::Later(PostAction::AddAccount)));
}

unsafe fn chips(p: &mut Pane, y: i32, accounts: &[AccountDto], selected: &str) {
    let th = p.th;
    let mut x = p.area.left;
    for a in accounts {
        let on = a.id == selected;
        let units: i32 = a.nickname.chars().take(12).map(|c| if c.is_ascii() { 8 } else { 14 }).sum();
        let r = rc(x, y, p.px(units + 54), p.px(34));
        if r.right > p.area.right {
            break;
        }
        let line = p.hairline();
        let fill = if on { &th.accent_soft } else { &th.bg_surface };
        p.fill(r, 17, Some(argb(fill, 255)), (!on).then_some(line));
        let face = rc(r.left + p.px(6), r.top + p.px(6), p.px(22), p.px(22));
        p.art(face, &a.avatar, a.id.len(), 11);
        let color = if on { &th.accent } else { &th.text_primary };
        p.text(SMALL, rc(face.right + p.px(8), r.top, r.right - face.right - p.px(12), p.px(34)), &a.nickname, color, LEFT);
        p.hit(r, act(AccountAction::Select { id: a.id.clone() }));
        x = r.right + p.px(8);
    }
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let data = &snap.accounts;
    let th = p.th;
    let head = p.header("平台音乐", "自己的歌单和每日推荐");
    let (left, w, h) = (p.area.left, p.width(), p.px(28));
    if !data.enabled {
        p.disabled("平台账号插件已停用", "integration.platform-accounts");
        return;
    }
    let login = data.login.as_ref().filter(|l| l.stage != "done");
    let account = data.accounts.iter().find(|a| a.id == data.selected).or(data.accounts.first());
    if account.is_some() {
        let r = rc(head.right - p.px(92), head.top + p.px(3), p.px(92), h);
        p.button(r, "添加账号", Tone::Soft, Some(HitAction::Later(PostAction::AddAccount)));
    }
    let lists = account.map_or(&[][..], |a| &a.playlists);
    let grid = Grid::new(&p, lists.len());
    let mut content = if login.is_some() { p.px(216 + 20) } else { 0 };
    content += if account.is_some() { p.px(34 + 20 + 40 + 20) + grid.height + p.px(20) } else { p.px(210) };
    let mut y = p.scroll(content);
    if let Some(login) = login {
        let card = rc(left, y, w, p.px(216));
        login_card(&mut p, card, login);
        y += p.px(216 + 20);
    }
    let Some(a) = account else {
        if login.is_none() {
            empty(&mut p, y);
        }
        p.end_scroll();
        return;
    };
    chips(&mut p, y, &data.accounts, &a.id);
    y += p.px(34 + 20);

    p.text(HEADING, rc(left, y, w - p.px(320), h), &format!("{} 的歌单", a.nickname), &th.text_primary, LEFT);
    let mut x = p.area.right;
    let mut place = |p: &mut Pane, width: i32, label: &str, tone, action| {
        x -= p.px(width);
        p.button(rc(x, y, p.px(width), h), label, tone, Some(action));
        x -= p.px(8);
    };
    let leave = Confirm {
        title: "退出登录",
        text: format!("退出{}账号「{}」？本机保存的登录状态会删除，平台上的歌单不受影响。", a.label, a.nickname),
        button: "退出登录",
        command: command(AccountAction::Logout { id: a.id.clone() }),
    };
    place(&mut p, 80, "退出登录", Tone::Quiet, HitAction::Later(PostAction::Confirm(leave.into())));
    place(&mut p, 60, "刷新", Tone::Plain, act(AccountAction::Refresh { id: a.id.clone() }));
    if a.daily {
        let open = command(AccountAction::Daily { id: a.id.clone() });
        place(&mut p, 84, "每日推荐", Tone::Primary, HitAction::RunOn(open, "library"));
    }
    y += p.px(40);
    let status = if a.loading {
        "正在读取歌单…".to_string()
    } else if !a.error.is_empty() {
        a.error.clone()
    } else if lists.is_empty() {
        "这个账号还没有歌单".into()
    } else {
        format!("{} · {} 个歌单", a.label, lists.len())
    };
    let color = if a.error.is_empty() || a.loading { &th.text_muted } else { &th.accent };
    p.text(CAPTION, rc(left, y - p.px(12), w, p.px(20)), &status, color, LEFT);
    y += p.px(20);
    for (i, list) in lists.iter().enumerate() {
        let r = grid.cell(&p, y, i);
        let note = if list.author.is_empty() || list.author == a.nickname {
            format!("{} 首", list.count)
        } else {
            format!("{} 首 · {}", list.count, list.author)
        };
        let open = command(AccountAction::Open { id: a.id.clone(), playlist: list.id.clone() });
        p.tile(r, &list.cover, i + a.id.len(), &list.name, &note, HitAction::RunOn(open, "library"));
    }
    p.end_scroll();
}

/// Ways to sign in, offered at the pointer.
pub(super) unsafe fn add(h: HWND) {
    let mut labels: Vec<String> = PLATFORMS.iter().map(|(_, name)| format!("扫码登录{name}")).collect();
    labels.extend(["微信扫码登录 QQ 音乐".into(), String::new(), "粘贴 Cookie 登录…".into()]);
    let action = match tray::menu(h, &labels) {
        n @ 1..=4 => AccountAction::Scan { source: PLATFORMS[n - 1].0.into(), wechat: false },
        5 => AccountAction::Scan { source: "tx".into(), wechat: true },
        7 => {
            let n = tray::menu(h, &PLATFORMS.map(|(_, name)| name.to_string()));
            let Some((source, name)) = n.checked_sub(1).and_then(|n| PLATFORMS.get(n)) else { return };
            let check = |v: &[String]| {
                if v[0].contains('=') {
                    Result::Ok(())
                } else {
                    Err("请粘贴完整的 Cookie，格式为 名称=值; 名称=值".into())
                }
            };
            let title = format!("用 Cookie 登录{name}");
            let note = "在浏览器登录该平台后，从开发者工具的请求头中复制 Cookie。验证通过后加密保存在这台电脑上。";
            let fields = vec![Field::new("Cookie", "", Kind::Lines)];
            let Some(mut v) = form::show(h, &title, note, "登录", fields, &check) else { return };
            AccountAction::Cookie { source: (*source).into(), cookie: v.remove(0) }
        }
        _ => return,
    };
    tray::run(h, command(action));
}

/// The open list when it is a platform playlist this account can edit.
pub(super) fn editable(snap: &KernelSnapshot) -> Option<&lx_contract::AccountPlaylistDto> {
    let (id, playlist) = snap.active_playlist_id.strip_prefix("account:")?.split_once(':')?;
    let account = snap.accounts.accounts.iter().find(|a| a.id == id)?;
    account.playlists.iter().find(|p| p.id == playlist && p.editable)
}
