//! Folders of the computer the player runs on, for pages that let the user choose one. A browser does
//! not tell where a chosen folder is, and the page may be open on another computer.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const MOST: usize = 3000;
const MUSIC: [&str; 14] = ["mp3", "flac", "wav", "m4a", "ogg", "oga", "opus", "aac", "aiff", "aif", "alac", "ape", "mp4", "wma"];
const PICTURES: [&str; 9] = ["jpg", "jpeg", "png", "webp", "gif", "mp4", "m4v", "mov", "webm"];

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_absolute())
}
static OFFERED: std::sync::Mutex<Vec<(String, PathBuf)>> = std::sync::Mutex::new(Vec::new());
/// Folders with the names the user knows, instead of the usual ones. Phones say where theirs are.
pub fn offer(all: Vec<(String, PathBuf)>) {
    *OFFERED.lock().unwrap_or_else(|e| e.into_inner()) = all;
}
fn places() -> Vec<Value> {
    let offered = OFFERED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !offered.is_empty() {
        return offered.into_iter().filter(|p| p.1.is_dir()).map(|(name, path)| json!({ "name": name, "path": path })).collect();
    }
    let mut all: Vec<(String, PathBuf)> = Vec::new();
    if let Some(home) = home() {
        all.push(("个人文件夹".into(), home.clone()));
        for (name, folder) in [("音乐", "Music"), ("下载", "Downloads"), ("桌面", "Desktop"), ("文稿", "Documents")] {
            all.push((name.into(), home.join(folder)));
        }
    }
    if cfg!(windows) {
        all.extend(('A'..='Z').map(|c| (format!("{c}:"), PathBuf::from(format!("{c}:\\")))).filter(|d| d.1.exists()));
    } else {
        // Disks that were connected.
        for root in ["/Volumes", "/media", "/mnt"] {
            for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
                // The starting disk is there too, as a link to `/`.
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    all.push((e.file_name().to_string_lossy().into_owned(), e.path()));
                }
            }
        }
        all.push(("整个磁盘".into(), "/".into()));
    }
    all.into_iter().filter(|p| p.1.is_dir()).map(|(name, path)| json!({ "name": name, "path": path })).collect()
}
fn hidden(e: &std::fs::DirEntry) -> bool {
    #[cfg(windows)]
    if let Ok(m) = e.metadata() {
        use std::os::windows::fs::MetadataExt;
        // Hidden or of the system.
        if m.file_attributes() & 6 != 0 {
            return true;
        }
    }
    e.file_name().to_string_lossy().starts_with(['.', '$'])
}
/// What the user typed, as a whole path.
fn whole(typed: &str) -> Result<PathBuf, String> {
    let typed = typed.trim().trim_matches('"');
    let path = match (typed.strip_prefix('~'), home()) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(if typed.len() == 2 && typed.ends_with(':') { format!("{typed}\\") } else { typed.into() }),
    };
    if path.is_absolute() { Ok(path) } else { Err("请填写完整的路径".into()) }
}
fn trouble(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "没有这个文件夹".into(),
        std::io::ErrorKind::PermissionDenied if cfg!(target_os = "macos") => "macOS 不允许打开这个文件夹，可以在「系统设置 › 隐私与安全性 › 文件与文件夹」里允许".into(),
        std::io::ErrorKind::PermissionDenied => "没有权限打开这个文件夹".into(),
        _ => format!("无法打开这个文件夹: {e}"),
    }
}
/// The content of a folder. `want` is `music`, `song` (one of them), `picture` or `mpv` to see files as well. Without a path, or when
/// it does not exist, the nearest one that does.
pub fn list(typed: &str, want: &str, strict: bool) -> Value {
    let asked = if typed.trim().is_empty() { home().ok_or_else(|| "请填写完整的路径".to_string()) } else { whole(typed) };
    let mut path = match asked {
        Ok(path) => path,
        Err(e) => return json!({ "error": e, "places": places() }),
    };
    if !strict {
        while !path.is_dir() {
            match path.parent() {
                Some(up) => path = up.into(),
                None => break,
            }
        }
    }
    let read = match std::fs::read_dir(&path) {
        Ok(read) => read,
        Err(e) => return json!({ "path": path, "error": trouble(&e), "places": places() }),
    };
    let kinds: &[&str] = match want { "music" | "song" => &MUSIC, "picture" => &PICTURES, _ => &[] };
    let (mut folders, mut files, mut more) = (Vec::new(), Vec::new(), false);
    for e in read.flatten().filter(|e| !hidden(e)) {
        let name = e.file_name().to_string_lossy().into_owned();
        // Links count as what they lead to.
        let folder = e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink() && e.path().is_dir());
        let kind = Path::new(&name).extension().and_then(|x| x.to_str()).unwrap_or_default().to_ascii_lowercase();
        if folders.len() + files.len() >= MOST {
            more = true;
            break;
        }
        if want == "mpv" {
            // On a Mac the program lies within its app.
            let inside = format!("{name}/Contents/MacOS/mpv");
            if kind == "app" && path.join(&inside).is_file() {
                files.push(inside);
            } else if folder && kind != "app" {
                folders.push(name);
            } else if !folder && Path::new(&name).file_stem().is_some_and(|n| n.eq_ignore_ascii_case("mpv")) && ["", "exe"].contains(&kind.as_str()) {
                files.push(name);
            }
        } else if folder && kind != "app" {
            folders.push(name);
        } else if !folder && kinds.contains(&kind.as_str()) {
            files.push(name);
        }
    }
    folders.sort_by_cached_key(|n| order(n));
    files.sort_by_cached_key(|n| order(n));
    json!({ "path": path, "parent": path.parent(), "slash": std::path::MAIN_SEPARATOR.to_string(), "folders": folders, "files": files, "more": more, "places": places() })
}
/// `2` before `10`, small and capital letters alike.
fn order(name: &str) -> Vec<(u64, String)> {
    let mut out = vec![(0u64, String::new())];
    let mut digits = false;
    for c in name.to_lowercase().chars() {
        if let Some(d) = c.to_digit(10) {
            if !std::mem::replace(&mut digits, true) {
                out.push((0, String::new()));
            }
            let last = out.last_mut().unwrap();
            last.0 = last.0.saturating_mul(10).saturating_add(d.into());
        } else {
            digits = false;
            out.last_mut().unwrap().1.push(c);
        }
    }
    out
}
pub fn create(inside: &str, name: &str) -> Value {
    let name = name.trim();
    let bad = name.is_empty() || name.len() > 200 || name.starts_with('.') || name.contains(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c));
    let made = if bad { Err("这个名称不能用作文件夹名".into()) } else { whole(inside) }.and_then(|p| {
        let path = p.join(name);
        match std::fs::create_dir(&path) {
            Ok(()) => Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err("已经有同名的文件夹".into()),
            Err(e) => Err(format!("没有建成文件夹: {}", trouble(&e))),
        }
    });
    match made {
        Ok(path) => json!({ "path": path }),
        Err(e) => json!({ "error": e }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_listed_and_made() {
        let root = std::env::temp_dir().join(format!("lx-folders-{}", std::process::id()));
        for name in ["歌 10", "歌 2", ".git", "b"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
        for name in ["a.FLAC", "notes.txt", "cover.png"] {
            std::fs::write(root.join(name), b"x").unwrap();
        }
        let text = root.to_string_lossy();
        let all = list(&text, "", true);
        assert_eq!(all["folders"], json!(["b", "歌 2", "歌 10"]));
        assert_eq!(all["files"], json!([]));
        assert_eq!(list(&text, "music", true)["files"], json!(["a.FLAC"]));
        assert_eq!(list(&text, "picture", true)["files"], json!(["cover.png"]));
        // A folder that is gone leads to the nearest one, unless it was typed.
        let gone = root.join("x").join("y");
        assert_eq!(list(&gone.to_string_lossy(), "", false)["path"], json!(root));
        assert_eq!(list(&gone.to_string_lossy(), "", true)["error"], "没有这个文件夹");
        assert_eq!(list("Music", "", true)["error"], "请填写完整的路径");
        assert_eq!(create(&text, "新")["path"], json!(root.join("新")));
        assert_eq!(create(&text, "新")["error"], "已经有同名的文件夹");
        for bad in ["", "..", "a/b", "a\\b", "c:"] {
            assert_eq!(create(&text, bad)["error"], "这个名称不能用作文件夹名", "{bad}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
