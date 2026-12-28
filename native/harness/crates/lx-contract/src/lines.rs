//! Ways to files on GitHub. Where GitHub cannot be reached, others hand out the same files: some take the
//! whole address behind their own, some have the files below `/gh/`. The user may add more of both.
use serde::{Deserialize, Serialize};

const GITHUB: &str = "https://raw.githubusercontent.com";
/// Gives files as they are when it is asked for `application/vnd.github.raw+json`.
pub const GITHUB_API: &str = "https://api.github.com/repos/";
/// What everybody has, in the order they are asked.
pub const LINES: [(&str, &str); 7] = [
    ("GitHub 直连", GITHUB),
    ("jsDelivr", "https://cdn.jsdelivr.net/gh"),
    ("GH-Proxy", "https://gh-proxy.com"),
    ("JSDMirror", "https://cdn.jsdmirror.com/gh"),
    ("GhProxy.net", "https://ghproxy.net"),
    ("jsDelivr Fastly", "https://fastly.jsdelivr.net/gh"),
    ("GH-Proxy 备用", "https://gh-proxy.org"),
];
/// The most lines a user may add.
pub const OWN_LINES: usize = 20;

/// One way, as the pages show it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LineDto {
    pub address: String,
    pub name: String,
    /// Added by the user.
    pub own: bool,
    pub on: bool,
    /// Always asked before the others.
    pub first: bool,
    /// `""` before a test, `testing`, `ok` or `failed`.
    pub state: String,
    pub ms: u32,
    pub error: String,
}

/// The address of a line in the one form that is kept, whatever was typed or pasted: a bare name, one with
/// an example behind it, or a pattern with `{url}`, or with `{repo}`, `{ref}` and `{path}`.
pub fn line_address(typed: &str) -> Result<String, String> {
    let mut text = typed.trim().to_owned();
    if text.is_empty() {
        return Err("请输入镜像地址".into());
    }
    if !text.contains("://") || text.find("://") > text.find('/') {
        text = format!("https://{text}");
    }
    let start = text.find("://").map_or(0, |i| i + 3);
    if text.contains(['{', '}']) {
        let known = ["{url}", "{repo}", "{ref}", "{path}"].iter().fold(text.clone(), |t, k| t.replace(k, ""));
        let whole = text.contains("{url}") || ["{repo}", "{ref}", "{path}"].iter().all(|k| text.contains(k));
        if known.contains(['{', '}']) || !whole {
            return Err("镜像地址里只能写 {url}，或者 {repo}、{ref} 和 {path}".into());
        }
    } else {
        let end = ["http:/", "https:/", "github.com/", "raw.githubusercontent.com/"].iter().filter_map(|k| text[start..].find(k)).filter(|i| *i > 0).min();
        if let Some(end) = end {
            text.truncate(start + end);
        } else if let Some(at) = text[start..].find("/gh/") {
            text.truncate(start + at + 3);
        }
        text.truncate(text.trim_end_matches('/').len());
    }
    let host = text[start.min(text.len())..].split(['/', ':', '?', '#']).next().unwrap_or_default();
    if text.len() > 300 || !host.contains('.') || text.contains(char::is_whitespace) {
        return Err("镜像地址无效，要像 https://example.com 这样".into());
    }
    Ok(text)
}
/// What to call it.
pub fn line_name(address: &str) -> &str {
    let host = || address.split("://").nth(1).unwrap_or(address).split('/').next().unwrap_or_default();
    LINES.iter().find(|l| l.1 == address).map_or_else(host, |l| l.0)
}

/// A file on GitHub: its address there, and where it lies if it is part of a repository.
#[derive(Debug, Clone, PartialEq)]
pub struct GitFile {
    url: String,
    /// Owner and repository, branch, and path.
    place: Option<(String, String, String)>,
}
impl GitFile {
    pub fn of(url: &str) -> Option<Self> {
        let at = |repo: &str, branch: &str, path: &str| {
            let path = path.split(['?', '#']).next().unwrap_or_default();
            let fine = repo.split('/').count() == 2 && !repo.starts_with('/') && !repo.ends_with('/') && !branch.is_empty() && !path.is_empty();
            fine.then(|| Self { url: format!("{GITHUB}/{repo}/{branch}/{path}"), place: Some((repo.into(), branch.into(), path.into())) })
        };
        let cut = |text: &'_ str, n: usize| text.match_indices('/').nth(n).map(|(i, _)| (text[..i].to_owned(), text[i + 1..].to_owned()));
        if let Some(rest) = url.strip_prefix("https://raw.githubusercontent.com/") {
            let (repo, rest) = cut(rest, 1)?;
            let (branch, path) = cut(rest.strip_prefix("refs/heads/").unwrap_or(&rest), 0)?;
            return at(&repo, &branch, &path);
        }
        if let Some(rest) = url.strip_prefix("https://github.com/") {
            let (repo, rest) = cut(rest, 1)?;
            if let Some(rest) = rest.strip_prefix("blob/").or_else(|| rest.strip_prefix("raw/")) {
                let (branch, path) = cut(rest.strip_prefix("refs/heads/").unwrap_or(rest), 0)?;
                return at(&repo, &branch, &path);
            }
            // Files of a release are not in the repository: only those that take a whole address have them.
            return rest.starts_with("releases/").then(|| Self { url: url.into(), place: None });
        }
        let (_, rest) = url.strip_prefix("https://").filter(|u| u.split('/').next().is_some_and(|h| h.ends_with("jsdelivr.net")))?.split_once("/gh/")?;
        let (repo, rest) = rest.split_once('@')?;
        let (branch, path) = cut(rest, 0)?;
        at(repo, &branch, &path)
    }
    /// Its address on a line, if that one can have it.
    pub fn on(&self, line: &str) -> Option<String> {
        if line == GITHUB {
            return Some(self.url.clone());
        }
        if line.contains("{url}") {
            return Some(line.replace("{url}", &self.url));
        }
        if line.contains('{') {
            let (repo, branch, path) = self.place.as_ref()?;
            return Some(line.replace("{repo}", repo).replace("{ref}", branch).replace("{path}", path));
        }
        if line.ends_with("/gh") {
            let (repo, branch, path) = self.place.as_ref()?;
            return Some(format!("{line}/{repo}@{branch}/{path}"));
        }
        Some(format!("{line}/{}", self.url))
    }
}

/// The settings of the lines: those of the user, those that are not asked, and the one to ask first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lines {
    pub own: Vec<String>,
    pub off: Vec<String>,
    pub first: String,
}
impl Lines {
    pub fn of(options: &crate::OptionsDto) -> Self {
        Self { own: options.lines.clone(), off: options.lines_off.clone(), first: options.line_first.clone() }
    }
    /// All of them as they are shown, with whether they are on.
    pub fn all(&self) -> impl Iterator<Item = (&str, bool)> {
        LINES.iter().map(|l| l.1).chain(self.own.iter().map(String::as_str)).map(|l| (l, !self.off.iter().any(|o| o == l)))
    }
    /// Every way to a file, the best one first. What is not on GitHub has only its own address.
    pub fn to(&self, url: &str, good: &str) -> Vec<(String, String)> {
        let direct = || vec![(String::new(), url.to_owned())];
        let Some(file) = GitFile::of(url) else { return direct() };
        let mut on: Vec<&str> = self.all().filter(|l| l.1).map(|l| l.0).collect();
        let rank = |l: &str| if l == self.first { 0 } else if l == good { 1 } else if self.own.iter().any(|o| o == l) { 2 } else { 3 };
        on.sort_by_key(|l| rank(l));
        let ways: Vec<_> = on.into_iter().filter_map(|l| Some((l.to_owned(), file.on(l)?))).collect();
        if ways.is_empty() { direct() } else { ways }
    }
    /// The same for a file that changes, such as a list. The lines below `/gh` keep what they once had for up
    /// to half a day and answer with that, so they come last unless the user wants one of them first.
    pub fn to_list(&self, url: &str, good: &str) -> Vec<(String, String)> {
        let mut ways = self.to(url, good);
        ways.sort_by_key(|w| w.0.ends_with("/gh") && w.0 != self.first);
        // GitHub keeps files for five minutes, its interface for one. It allows sixty questions an hour, so this
        // is one more way and not the only one.
        if ways.iter().any(|w| w.0 == GITHUB) {
            if let Some((repo, branch, path)) = GitFile::of(url).and_then(|f| f.place) {
                ways.push((GITHUB.into(), format!("{GITHUB_API}{repo}/contents/{path}?ref={branch}")));
            }
        }
        ways
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_understood_however_it_is_typed() {
        for (typed, kept) in [
            ("ghproxy.net", "https://ghproxy.net"),
            (" https://ghproxy.net/ ", "https://ghproxy.net"),
            ("ghproxy.net/https://github.com", "https://ghproxy.net"),
            ("https://ghproxy.net/https://raw.githubusercontent.com/a/b/main/c", "https://ghproxy.net"),
            ("https://x.example/raw.githubusercontent.com/a/b/main/c", "https://x.example"),
            ("cdn.jsdmirror.com/gh/", "https://cdn.jsdmirror.com/gh"),
            ("https://cdn.jsdmirror.com/gh/a/b@main/c.js", "https://cdn.jsdmirror.com/gh"),
            ("http://192.168.1.5:8080/", "http://192.168.1.5:8080"),
            ("https://x.example/?q={url}", "https://x.example/?q={url}"),
            ("https://x.example/{repo}/{ref}/{path}", "https://x.example/{repo}/{ref}/{path}"),
            ("https://raw.githubusercontent.com", "https://raw.githubusercontent.com"),
        ] {
            assert_eq!(line_address(typed).as_deref(), Ok(kept), "{typed}");
        }
        for bad in ["", "  ", "镜像", "https://", "https://x.example/{other}", "https://x.example/{repo}", "a b.example"] {
            assert!(line_address(bad).is_err(), "{bad}");
        }
        for (name, address) in LINES {
            assert_eq!((line_address(address).as_deref(), line_name(address)), (Ok(address), name));
        }
        assert_eq!(line_name("https://x.example/gh"), "x.example");
    }

    #[test]
    fn a_list_comes_from_where_it_is_new() {
        let (raw, old) = ("https://raw.githubusercontent.com/a/b/main/index.json", "https://cdn.jsdelivr.net/gh");
        let names = |lines: &Lines, good: &str| lines.to_list(raw, good).into_iter().map(|w| w.0).collect::<Vec<_>>();
        let usual = names(&Lines::default(), old);
        assert_eq!((usual.len(), usual[0].as_str(), usual[LINES.len()].as_str()), (LINES.len() + 1, GITHUB, GITHUB));
        assert_eq!(Lines::default().to_list(raw, "").pop().unwrap().1, "https://api.github.com/repos/a/b/contents/index.json?ref=main");
        assert!(!names(&Lines { off: vec![GITHUB.into()], ..Default::default() }, "").iter().any(|l| l == GITHUB), "switched off is switched off");
        assert_eq!(Lines::default().to_list("https://a.example/index.json", "").len(), 1);
        let at = usual.iter().position(|l| l.ends_with("/gh")).unwrap();
        assert!(usual[at..LINES.len()].iter().all(|l| l.ends_with("/gh")), "{usual:?}");
        assert_eq!(names(&Lines::default(), "https://gh-proxy.com")[0], "https://gh-proxy.com");
        assert_eq!(names(&Lines { first: old.into(), ..Default::default() }, "")[0], old, "the user has the last word");
        assert_eq!(Lines::default().to(raw, old)[0].0, old, "a file that stays the same may come from anywhere");
    }
    #[test]
    fn one_file_on_every_line() {
        let raw = "https://raw.githubusercontent.com/a/b/main/p/c.json";
        let file = GitFile::of(raw).unwrap();
        for same in ["https://github.com/a/b/blob/main/p/c.json?raw=1", "https://github.com/a/b/raw/refs/heads/main/p/c.json", "https://raw.githubusercontent.com/a/b/refs/heads/main/p/c.json", "https://cdn.jsdelivr.net/gh/a/b@main/p/c.json"] {
            assert_eq!(GitFile::of(same).as_ref(), Some(&file), "{same}");
        }
        assert_eq!(file.on(LINES[0].1).unwrap(), raw);
        assert_eq!(file.on("https://cdn.jsdelivr.net/gh").unwrap(), "https://cdn.jsdelivr.net/gh/a/b@main/p/c.json");
        assert_eq!(file.on("https://gh-proxy.com").unwrap(), format!("https://gh-proxy.com/{raw}"));
        assert_eq!(file.on("https://x.example/?q={url}").unwrap(), format!("https://x.example/?q={raw}"));
        assert_eq!(file.on("https://x.example/{repo}/{ref}/{path}").unwrap(), "https://x.example/a/b/main/p/c.json");
        let release = GitFile::of("https://github.com/a/b/releases/download/v1/c.lxplugin").unwrap();
        assert!(release.on("https://cdn.jsdelivr.net/gh").is_none() && release.on("https://gh-proxy.com").unwrap().ends_with("v1/c.lxplugin"));
        for other in ["https://example.com/a/b/main/c", "https://github.com/a/b", "https://raw.githubusercontent.com/a/b", "http://github.com/a/b/blob/main/c", ""] {
            assert!(GitFile::of(other).is_none(), "{other}");
        }
    }
}
