//! Plugins from the network and from files: the index of a market, and packages. Everything is read as it
//! comes, checked, and handed on in memory: nothing is written here.
use lx_contract::{MarketArrival, MarketIndex, MarketWant, PackageFile, PluginManifest, PACKAGE_ENDING};
use lx_runtime::{
    market::{check, fetch, read_zip, sum, write_zip},
    Result,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

/// Fonts are the largest of what a package may have.
const LARGEST: u64 = 64 << 20;
const UNPACKED: u64 = 160 << 20;
const FILES: usize = 400;
const INDEX: u64 = 4 << 20;

static ARRIVED: Mutex<Vec<MarketArrival>> = Mutex::new(Vec::new());
/// A package that was given up does not arrive any more.
static TURN: AtomicU64 = AtomicU64::new(0);

pub fn start(want: MarketWant) -> std::result::Result<(), String> {
    match &want {
        MarketWant::Index(urls) | MarketWant::Package { urls, .. } => {
            for url in urls {
                check(url).map_err(|e| e.to_string())?;
            }
        }
    }
    let turn = if matches!(want, MarketWant::Package { .. }) { TURN.fetch_add(1, Ordering::AcqRel) + 1 } else { 0 };
    let run = move || {
        let news = match want {
            MarketWant::Index(urls) => MarketArrival::Index(index(&urls).map_err(|e| e.to_string())),
            MarketWant::Package { urls, sha256 } => {
                let got = package(&urls, &sha256, &|| TURN.load(Ordering::Acquire) == turn).map_err(|e| e.to_string());
                if TURN.load(Ordering::Acquire) != turn {
                    return;
                }
                MarketArrival::Package(got)
            }
        };
        ARRIVED.lock().unwrap_or_else(|e| e.into_inner()).push(news);
        lx_runtime::pulse::wake();
    };
    std::thread::Builder::new().name("lx-market".into()).spawn(run).map(drop).map_err(|e| e.to_string())
}
/// The package on its way is not wanted any more.
pub fn give_up() {
    TURN.fetch_add(1, Ordering::AcqRel);
}
pub fn arrived() -> Vec<MarketArrival> {
    std::mem::take(&mut ARRIVED.lock().unwrap_or_else(|e| e.into_inner()))
}

fn index(urls: &[String]) -> Result<(String, MarketIndex)> {
    let mut why = "没有市场地址".into();
    for url in urls {
        let got = fetch(url, INDEX, &|| true).and_then(|raw| {
            let index: MarketIndex = serde_json::from_slice(raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw)).map_err(|_| "这个地址不是插件市场的列表")?;
            if index.format != 1 {
                return Err(if index.format > 1 { "这个市场需要更新的播放器" } else { "这个地址不是插件市场的列表" }.into());
            }
            Ok(index)
        });
        match got {
            Ok(index) => return Ok((url.clone(), index)),
            Err(e) => why = e,
        }
    }
    Err(why)
}
fn package(urls: &[String], sha256: &str, go_on: &dyn Fn() -> bool) -> Result<Vec<PackageFile>> {
    let mut why = "没有下载地址".into();
    for url in urls {
        match fetch(url, LARGEST, go_on) {
            Ok(raw) if !sha256.is_empty() && !sum(&raw).eq_ignore_ascii_case(sha256) => why = "下载的文件与市场登记的不一致，没有安装".into(),
            Ok(raw) => return unpack(&raw),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// The files of a package. A single `.plugin.json` is a package with one file.
pub fn unpack(raw: &[u8]) -> Result<Vec<PackageFile>> {
    if raw.len() as u64 > LARGEST {
        return Err(format!("插件包超过 {} MB", LARGEST >> 20).into());
    }
    let text = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw);
    if text.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
        let m: PluginManifest = serde_json::from_slice(text).map_err(|e| format!("插件文件有错：{e}"))?;
        if let Some(file) = ["script_file", "font_file"].iter().find_map(|k| m.config[k].as_str()) {
            return Err(format!("这个插件还要用到 {file}，请选择打包好的 .{} 文件", PACKAGE_ENDING).into());
        }
        let name: String = m.id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        let folder = match m.group.id().as_str() {
            "theme" => "themes",
            "layout" => "layouts",
            "language" => "languages",
            "font" => "fonts",
            _ => "integrations",
        };
        return Ok(vec![PackageFile { path: format!("{folder}/{name}.plugin.json"), data: text.to_vec() }]);
    }
    if !raw.starts_with(b"PK") {
        let page = text.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<');
        return Err(if page { "这个地址是网页，不是插件包".into() } else { format!("这不是插件包，插件包是 .{} 或 .zip 文件", PACKAGE_ENDING) }.into());
    }
    let mut all: Vec<PackageFile> = read_zip(raw, UNPACKED, FILES)?.into_iter().map(|(path, data)| PackageFile { path, data }).collect();
    // One folder around everything, as archives of GitHub and of many programs have it.
    let outer = all.iter().find(|f| f.path.ends_with(".plugin.json")).filter(|f| f.path.matches('/').count() > 1).and_then(|f| Some(format!("{}/", f.path.split_once('/')?.0)));
    if let Some(outer) = outer.filter(|o| all.iter().all(|f| f.path.starts_with(o.as_str()))) {
        for f in &mut all {
            f.path.drain(..outer.len());
        }
    }
    Ok(all)
}

pub fn pack(files: &[PackageFile]) -> Result<Vec<u8>> {
    let raw = write_zip(&files.iter().map(|f| (f.path.as_str(), f.data.as_slice())).collect::<Vec<_>>())?;
    if raw.len() as u64 > LARGEST {
        return Err(format!("打包后超过 {} MB", LARGEST >> 20).into());
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(path: &str, data: &[u8]) -> PackageFile {
        PackageFile { path: path.into(), data: data.into() }
    }

    #[test]
    fn what_was_packed_comes_out_again() {
        let files = vec![file("scripts/甲.js", "lx.log('你好')".repeat(300).as_bytes()), file("scripts/a.plugin.json", b"{}"), file("readme.md", b"")];
        let raw = pack(&files).unwrap();
        assert!(raw.len() < 1200, "it is packed: {}", raw.len());
        assert_eq!(unpack(&raw).unwrap(), files);
        let around: Vec<_> = files.iter().map(|f| file(&format!("repo-main/{}", f.path), &f.data)).collect();
        assert_eq!(unpack(&pack(&around).unwrap()).unwrap(), files, "a folder around everything is left out");
        for bad in ["../a.js", "/a.js", "C:/a.js", "a\\b.js"] {
            assert!(pack(&[file(bad, b"x")]).and_then(|raw| unpack(&raw)).is_err(), "{bad}");
        }
        assert!(unpack(b"<html>").unwrap_err().to_string().contains("网页"));
        assert!(unpack(b"MZ").is_err() && unpack(b"").is_err() && unpack(b"PK").is_err());
    }
}
