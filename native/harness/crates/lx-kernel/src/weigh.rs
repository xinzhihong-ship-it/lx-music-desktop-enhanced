//! Looks at a plugin before it is given to others, and at a package before it is installed: does it fit this
//! player, or is it a program of another kind that was packed as a plugin? Nothing is refused here, only said.
use super::*;
use lx_contract::{newer, PackageFile, Permission, PluginCheck, PluginRuntime};
use std::collections::BTreeSet;

const PROGRAMS: [&[u8]; 7] = [b"MZ", b"\x7fELF", b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\xfe\xed\xfa\xcf", b"\xfe\xed\xfa\xce"];
/// What stands in a program that brings all of its surroundings.
const WHOLE: [(&[u8], &str); 4] = [(b"NODE_SEA_FUSE", "Node.js"), (b"Electron Framework", "Electron"), (b"PyInstaller", "Python"), (b"_MEIPASS", "Python")];

fn mega(bytes: usize) -> String {
    format!("{:.1} MB", bytes as f64 / f64::from(1 << 20))
}
fn has(data: &[u8], what: &[u8]) -> bool {
    let mut from = 0;
    while let Some(at) = data[from..].iter().position(|b| *b == what[0]) {
        if data[from + at..].starts_with(what) {
            return true;
        }
        from += at + 1;
    }
    false
}
/// The programs of a package: path, size, and what they bring with them.
fn heavy(files: &[PackageFile]) -> Vec<(&str, usize, &'static str)> {
    let program = |f: &&PackageFile| PROGRAMS.iter().any(|p| f.data.starts_with(p)) || f.path.ends_with(".asar") || f.path.ends_with(".node");
    let brings = |f: &PackageFile| if f.path.ends_with(".asar") { "Electron" } else { WHOLE.iter().find(|w| has(&f.data, w.0)).map_or("", |w| w.1) };
    files.iter().filter(program).map(|f| (f.path.as_str(), f.data.len(), brings(f))).collect()
}
/// For the person who is asked whether to install it.
pub(super) fn arrived(files: &[PackageFile]) -> Vec<String> {
    let programs = heavy(files);
    if programs.is_empty() {
        return Vec::new();
    }
    let size: usize = programs.iter().map(|p| p.1).sum();
    let whole: BTreeSet<&str> = programs.iter().map(|p| p.2).filter(|w| !w.is_empty()).collect();
    let what = if whole.is_empty() { String::new() } else { format!("，包括整套 {}", whole.into_iter().collect::<Vec<_>>().join("、")) };
    vec![format!("这个插件自带程序，共 {}{what}。一般的插件只是一个小脚本。自带的程序在手机和车机上用不了，运行时另外占用内存", mega(size))]
}

/// What stands in a script that does not work here, and servers it may not ask.
fn written(code: &str, hosts: &[&str], advice: &mut Vec<String>) {
    let lines: Vec<&str> = code.lines().map(str::trim_start).filter(|l| !l.starts_with("//") && !l.starts_with('*') && !l.starts_with("/*")).collect();
    let foreign: Vec<_> = ["require(", "process.env", "child_process", "localStorage.", "new XMLHttpRequest", "new WebSocket"].into_iter().filter(|w| lines.iter().any(|l| l.contains(w))).collect();
    if !foreign.is_empty() {
        advice.push(format!("脚本里有 {}。播放器里没有 Node.js 和浏览器，用到时会出错，能用什么见开发说明的「脚本」", foreign.join("、")));
    }
    let allowed = |host: &str| hosts.iter().map(|h| h.trim().trim_start_matches("*.")).any(|h| h == "*" || host == h || host.ends_with(&format!(".{h}")));
    // The templates write addresses that nobody has.
    let example = |host: &str| host == "example.com" || host.ends_with(".example.com");
    let named = lines.iter().flat_map(|l| l.match_indices("://").map(|(at, _)| &l[at + 3..])).map(|rest| rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-').next().unwrap_or_default());
    let missing: BTreeSet<&str> = named.filter(|h| h.contains('.') && !allowed(h) && !example(h)).collect();
    if !missing.is_empty() {
        advice.push(format!("permissions 里没有 {}。用 lx.fetch 访问的域名要写进去，只是封面、歌曲地址或链接的不用", missing.into_iter().collect::<Vec<_>>().join("、")));
    }
}
/// For the person who made it.
fn made(m: &PluginManifest, files: &[PackageFile], check: &mut PluginCheck) {
    let advice = &mut check.advice;
    let programs = heavy(files);
    for (path, size, whole) in &programs {
        if !whole.is_empty() || *size > 5 << 20 {
            let inside = if whole.is_empty() { String::new() } else { format!("，里面是整套 {whole}") };
            advice.push(format!("{path} 有 {}{inside}。插件应该是一个小脚本：联网用 lx.fetch，页面用 lx.page，声音交给播放器放", mega(*size)));
        }
    }
    if files.iter().any(|f| f.path.split('/').any(|p| p == "node_modules")) {
        advice.push("里面有 node_modules，播放器用不到，请去掉".into());
    }
    let total: usize = files.iter().map(|f| f.data.len()).sum();
    if total > 1 << 20 && programs.is_empty() && !matches!(m.group, PluginGroup::Font | PluginGroup::Theme) {
        advice.push(format!("全部文件有 {}，一般的插件不到 1 MB，请去掉用不到的文件", mega(total)));
    }
    if total > 25 << 20 {
        advice.push("GitHub 的网页一次最多传 25 MB，这个插件可能要用 git 提交".into());
    }
    let source = m.group == PluginGroup::Source;
    let hosts: Vec<&str> = m.permissions.iter().filter_map(|p| if let Permission::NetDomains(h) = p { Some(h) } else { None }).flatten().map(|h| h.trim()).collect();
    if let Some(script) = m.config["script_file"].as_str().filter(|_| m.runtime == PluginRuntime::SandboxedScript).and_then(|rel| files.iter().find(|f| f.path == rel.replace('\\', "/"))) {
        if script.data.len() > 2 << 20 {
            check.problems.push(format!("{} 超过 2 MB，播放器不会运行它", script.path));
        } else if script.data.len() > 200 << 10 && !source {
            advice.push(format!("{} 有 {} KB，一般不到 200 KB，看看是不是带进了整个库", script.path, script.data.len() >> 10));
        }
        // A source is written for other players as well, and may ask everybody.
        if !source {
            written(&String::from_utf8_lossy(&script.data), &hosts, advice);
        }
    }
    if !source && hosts.contains(&"*") {
        advice.push("permissions 写了任何网站，请只写实际要访问的域名".into());
    }
    if hosts.iter().any(|h| h.starts_with("127.") || h.starts_with("localhost")) {
        advice.push("permissions 里有这台电脑上的服务。插件不要自己开服务，直接用 lx.fetch 访问网站".into());
    }
    let asks: Vec<&str> = m.permissions.iter().filter_map(|p| if let Permission::Programs(all) = p { Some(all) } else { None }).flatten().map(String::as_str).collect();
    if !asks.is_empty() || !programs.is_empty() {
        advice.push(format!("要运行程序{}。手机和车机上用不了，每个用户都要先点「允许」。脚本能做的事不要交给程序", if asks.is_empty() { String::new() } else { format!("：{}", asks.join("、")) }));
    }
    if m.author.trim().is_empty() || m.author == "User" {
        advice.push("还没有写作者（author）".into());
    }
    if m.description.trim().is_empty() || m.description.starts_with("用户新建插件") {
        advice.push("还没有写说明（description），别人看不出它是做什么的".into());
    }
    let end = m.id.rsplit('.').next().unwrap_or_default();
    if end.strip_prefix("my-").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())) {
        advice.push(format!("id 是「{}」，别人的插件可能也叫这个，装上时会互相覆盖。请在「编辑清单」里把结尾换成自己的名称", m.id));
    }
}

impl Kernel {
    /// Whether a plugin of the user is fit to be given to others, and whether it runs here.
    pub fn check_plugin(&mut self, id: &str) -> Result<PluginCheck, String> {
        let rec = self.records.get(id).ok_or_else(|| format!("没有插件 {id}"))?;
        let (m, active, blocked) = (rec.manifest.clone(), rec.active || rec.enabled, matches!(rec.security, SecurityLevel::Blocked(_)));
        let mut check = PluginCheck { active, ..Default::default() };
        if !rec.problem.is_empty() {
            check.problems.push(rec.problem.clone());
        }
        if let (SecurityLevel::Blocked(why), true) = (&rec.security, blocked) {
            check.problems.push(why.clone());
        }
        match self.files_for(&m) {
            Ok(files) => {
                (check.size, check.files) = (files.iter().map(|f| f.data.len() as u64).sum(), files.len());
                made(&m, &files, &mut check);
            }
            Err(e) => check.problems.push(e),
        }
        if let Some(theirs) = self.offered(id) {
            if theirs.author != m.author {
                check.advice.push(format!("市场里已经有 id 相同的插件「{}」，作者是「{}」。不是同一个插件的话，请换一个 id", theirs.name, theirs.author));
            } else if !newer(&m.version, &theirs.version) {
                check.advice.push(format!("市场里已经是 {}，提交新版本前把 version 改大", theirs.version));
            }
        }
        let snap = self.snapshot("check");
        if m.runtime == PluginRuntime::SandboxedScript && m.group != PluginGroup::Source {
            let script = snap.scripts.iter().find(|s| s.id == id);
            match script {
                Some(s) if s.state == "failed" => check.problems.push(format!("脚本停止了：{}", s.error)),
                None if active && rec_runs(&snap, id) => check.problems.push("脚本没有运行".into()),
                _ => {}
            }
            let wrong = |l: &&String| ["出错", "没有访问", "没有加上", "没有使用", "清单里没有写"].iter().any(|w| l.contains(w));
            for line in script.into_iter().flat_map(|s| &s.log).filter(wrong) {
                let line = format!("日志：{line}");
                if !check.problems.contains(&line) {
                    check.problems.push(line);
                }
            }
        }
        if !active {
            check.advice.insert(0, "插件没有启用，还没有试过能不能运行".into());
        }
        Ok(check)
    }
}
/// One that waits for the user to allow its programs does not run yet.
fn rec_runs(snap: &KernelSnapshot, id: &str) -> bool {
    snap.plugins.iter().any(|r| r.manifest.id == id && r.asks.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn file(path: &str, data: &[u8]) -> PackageFile {
        PackageFile { path: path.into(), data: data.into() }
    }
    fn check(more: serde_json::Value, code: &str, files: Vec<PackageFile>) -> PluginCheck {
        let mut m = json!({ "id": "user.x.shows", "name": "甲", "version": "1", "group": "integration", "runtime": "sandboxed-script", "author": "a", "description": "b", "provides": [], "permissions": [{ "kind": "net-domains", "scope": ["good.example"] }], "platforms": [], "editable": true, "config": { "script_file": "scripts/a.js" } });
        m.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let mut check = PluginCheck::default();
        made(&serde_json::from_value(m).unwrap(), &[vec![file("scripts/a.js", code.as_bytes())], files].concat(), &mut check);
        check
    }
    #[test]
    fn a_small_script_is_fine() {
        let got = check(json!({}), "// https://comment.example\nlx.fetch('https://a.good.example/x'); const url = 'https://media.example.com/1.mp3'", vec![]);
        assert_eq!(got, PluginCheck::default());
    }
    #[test]
    fn a_whole_program_is_seen() {
        let engine = [b"MZ".as_slice(), &vec![b'N'; 3 << 20], b"NODE_SEA_FUSE_x"].concat();
        let files = vec![file("scripts/engine", &engine), file("scripts/node_modules/a.js", b"")];
        let said = arrived(&files).join("");
        assert!(said.contains("3.0 MB，包括整套 Node.js"), "{said}");
        let got = check(json!({ "id": "user.x.my-1", "author": "User", "permissions": [{ "kind": "net-domains", "scope": ["127.0.0.1:3000", "*"] }] }), "const h = require('http')", files);
        for what in ["整套 Node.js", "node_modules", "require(", "任何网站", "这台电脑上的服务", "要运行程序", "作者", "id 是「user.x.my-1」"] {
            assert!(got.advice.iter().any(|a| a.contains(what)), "{what}: {:?}", got.advice);
        }
        assert!(arrived(&[file("a.js", b"x")]).is_empty());
    }
    #[test]
    fn servers_that_are_not_named_are_told() {
        let got = check(json!({}), "lx.fetch(`https://bad.example/${id}`)", vec![]);
        assert_eq!(got.advice.len(), 1);
        assert!(got.advice[0].contains("没有 bad.example。"));
    }
}
