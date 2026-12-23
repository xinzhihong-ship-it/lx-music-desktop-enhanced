//! WebDAV sign-in for the remote music folder. The password goes straight into the command and is
//! never saved.
use super::form::{self, Field, Kind};
use super::*;

pub(super) unsafe fn prompt(h: HWND) -> Option<KernelCommand> {
    let fields = vec![
        Field::new("HTTPS 文件夹地址", "", Kind::Text),
        Field::new("用户名", "", Kind::Text),
        Field::new("应用密码", "", Kind::Secret),
    ];
    let check = |v: &[String]| {
        if !v[0].starts_with("https://") || v[0].contains('#') {
            return Err("请输入完整的 HTTPS 文件夹地址。".into());
        }
        Result::Ok(())
    };
    let note = "只读取当前目录中的音乐文件，切换目录后需重新连接。凭据仅在内存中保留，关闭曲库插件即断开。";
    let values = form::show(h, "打开 WebDAV 音乐文件夹", note, "打开曲库", fields, &check)?;
    let [url, user, pass] = <[String; 3]>::try_from(values).ok()?;
    Some(KernelCommand::BrowseWebDav { url, user, pass })
}
