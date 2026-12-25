//! Files from addresses the user or a market names, and archives of them. Nothing is written here.
use crate::{net, process, zip, Result};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

/// Encrypted, or in the user's own network.
pub fn check(url: &str) -> Result<()> {
    let plain = url.strip_prefix("http://").map(|r| r.split(['/', ':', '?', '#']).next().unwrap_or_default());
    match plain {
        Some(host) if net::near(host) => Ok(()),
        Some(_) => Err("插件地址要以 https:// 开头".into()),
        None if url.starts_with("https://") => net::address(url).map(drop),
        None => Err("请输入以 https:// 开头的地址".into()),
    }
}
/// The page of a file on GitHub shows it in a web page; the file itself has another address.
fn file_itself(url: &str) -> String {
    let split = url.strip_prefix("https://github.com/").and_then(|r| r.split_once("/blob/"));
    match split {
        Some((repo, file)) if repo.split('/').count() == 2 => format!("https://raw.githubusercontent.com/{repo}/{}", file.split(['?', '#']).next().unwrap_or(file)),
        _ => url.to_owned(),
    }
}
/// All of a file, as long as `go_on` says so.
pub fn fetch(url: &str, most: u64, go_on: &dyn Fn() -> bool) -> Result<Vec<u8>> {
    check(url)?;
    let url = &file_itself(url);
    let mut from = net::get_media(url, None, url.starts_with("http://"))?;
    let mut all = Vec::new();
    let mut part = vec![0; 64 << 10];
    loop {
        if !go_on() {
            return Err("已取消".into());
        }
        match from.read(&mut part)? {
            0 => return Ok(all),
            n if all.len() as u64 + n as u64 > most => return Err(format!("文件超过 {} MB", most >> 20).into()),
            n => all.extend(&part[..n]),
        }
    }
}
pub fn sum(raw: &[u8]) -> String {
    process::hex(&Sha256::digest(raw))
}

/// Name and content of every file. `most` bytes together, and not more than `count` of them.
pub fn read_zip(raw: &[u8], most: u64, count: usize) -> Result<Vec<(String, Vec<u8>)>> {
    let mut all: Vec<(String, Vec<u8>)> = Vec::new();
    zip::each(Cursor::new(raw), most, &mut |path, folder, from, _| {
        if folder {
            return Ok(());
        }
        if all.len() >= count {
            return Err("包里的文件太多".into());
        }
        let mut data = Vec::new();
        from.read_to_end(&mut data)?;
        all.push((path.into(), data));
        Ok(())
    })?;
    Ok(all)
}
pub fn write_zip(files: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    zip::write(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_addresses() {
        for fine in ["https://example.com/a.lxplugin", "http://192.168.1.3:8080/a", "http://nas.local/a"] {
            assert!(check(fine).is_ok(), "{fine}");
        }
        for bad in ["http://example.com/a", "ftp://a", "file:///c:/a", "", "https://user:pw@example.com/a"] {
            assert!(check(bad).is_err(), "{bad}");
        }
        assert_eq!(file_itself("https://github.com/a/b/blob/main/x/y.lxplugin?raw=1"), "https://raw.githubusercontent.com/a/b/main/x/y.lxplugin");
        assert_eq!(file_itself("https://example.com/a/blob/b"), "https://example.com/a/blob/b");
    }
}
