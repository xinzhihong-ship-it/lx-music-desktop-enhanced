//! The interface in other languages. All of it is written in Chinese; whoever shows a text looks it up here
//! just before. What is not listed stays as it is, so names of songs and lyrics should not come this way.
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The plugin that is chosen. `base` is `auto`, `zh-cn`, `zh-tw` or `en-us`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LanguageDto {
    pub id: String,
    pub base: String,
    /// Texts of the user, which come before those of the base.
    #[serde(default)]
    pub strings: Vec<(String, String)>,
}
impl LanguageDto {
    pub fn of(id: &str, config: &serde_json::Value) -> Self {
        let strings = config["strings"].as_object().into_iter().flatten();
        Self {
            id: id.into(),
            base: config["base"].as_str().unwrap_or("auto").into(),
            strings: strings.filter_map(|(k, v)| Some((k.clone(), v.as_str().filter(|v| !v.is_empty())?.to_owned()))).collect(),
        }
    }
}
/// What `auto` means for a name like `zh-TW` or `en_US.UTF-8`.
pub fn nearest(locale: &str) -> &'static str {
    let name = locale.to_ascii_lowercase().replace('_', "-");
    match name.as_str() {
        n if n.starts_with("zh") => if ["tw", "hk", "mo", "hant"].iter().any(|p| n.contains(p)) { "zh-tw" } else { "zh-cn" },
        "" | "c" | "posix" | "c.utf-8" => "zh-cn",
        _ => "en-us",
    }
}
/// Chinese and its translation on each line, `{}` for what changes.
pub fn table(base: &str) -> Option<&'static str> {
    match base {
        "en-us" => Some(include_str!("../assets/lang/en-us.tsv")),
        "zh-tw" => Some(include_str!("../assets/lang/zh-tw.tsv")),
        _ => None,
    }
}

/// A text with gaps.
struct Shape {
    parts: Vec<String>,
    to: String,
    weight: usize,
}
fn chinese(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}
impl Shape {
    fn gaps<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let (first, last) = (self.parts.first()?, self.parts.last()?);
        let mut rest = text.strip_prefix(first.as_str())?.strip_suffix(last.as_str())?;
        let mut out = Vec::new();
        for part in &self.parts[1..self.parts.len() - 1] {
            let at = rest.find(part.as_str())?;
            out.push(&rest[..at]);
            rest = &rest[at + part.len()..];
        }
        out.push(rest);
        Some(out)
    }
}
fn fill(to: &str, gaps: &[String]) -> String {
    let (mut out, mut rest, mut next) = (String::new(), to, 0);
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('}') else { break };
        let n = rest[at + 1..at + end].parse().unwrap_or(next);
        next += 1;
        out.push_str(gaps.get(n).map_or("", String::as_str));
        rest = &rest[at + end + 1..];
    }
    out + rest
}

#[derive(Default)]
pub struct Language {
    exact: HashMap<String, String>,
    shapes: Vec<Shape>,
    known: RefCell<HashMap<String, Option<Rc<str>>>>,
}
impl Language {
    /// `None` when the texts stay as they are written.
    pub fn open(base: &str, own: &[(String, String)]) -> Option<Self> {
        let table = table(base);
        if table.is_none() && own.is_empty() {
            return None;
        }
        let mut new = Self::default();
        let lines = table.unwrap_or_default().lines().filter_map(|l| l.split_once('\t'));
        for (from, to) in lines.chain(own.iter().map(|(a, b)| (a.as_str(), b.as_str()))) {
            if from.contains("{}") {
                let parts: Vec<String> = from.split("{}").map(str::to_owned).collect();
                new.shapes.retain(|s| s.parts != parts);
                let weight = parts.iter().flat_map(|p| p.chars()).filter(|c| chinese(*c)).count();
                new.shapes.push(Shape { parts, to: to.into(), weight });
            } else {
                new.exact.insert(from.into(), to.into());
            }
        }
        new.shapes.sort_by_key(|s| std::cmp::Reverse((s.weight, s.parts.concat().len())));
        Some(new)
    }
    /// The text in this language, if there is one.
    pub fn say(&self, text: &str) -> Option<Rc<str>> {
        if !text.chars().any(chinese) {
            return None;
        }
        if let Some(known) = self.known.borrow().get(text) {
            return known.clone();
        }
        let new = self.find(text, 0).map(Rc::from);
        let mut known = self.known.borrow_mut();
        if known.len() > 4000 {
            known.clear();
        }
        known.insert(text.into(), new.clone());
        new
    }
    fn find(&self, text: &str, depth: u8) -> Option<String> {
        if let Some(to) = self.exact.get(text) {
            return Some(to.clone());
        }
        if depth > 3 || !text.chars().any(chinese) {
            return None;
        }
        for shape in &self.shapes {
            let Some(gaps) = shape.gaps(text) else { continue };
            let gaps: Vec<(String, bool)> = gaps.iter().map(|g| self.find(g, depth + 1).map_or_else(|| (g.to_string(), !g.chars().any(chinese)), |t| (t, true))).collect();
            // Two characters are too few to tell a text by, unless numbers or a name in 「」 stand around them.
            let named = |i: usize| shape.weight == 2 && shape.parts[i].ends_with('「') && shape.parts[i + 1].starts_with('」') && !gaps[i].0.contains('」');
            if shape.weight > 2 || gaps.iter().enumerate().all(|(i, g)| g.1 || named(i)) {
                return Some(fill(&shape.to, &gaps.into_iter().map(|g| g.0).collect::<Vec<_>>()));
            }
        }
        for between in ["\n", "  ·  ", " · "] {
            if text.contains(between) {
                let parts: Vec<Option<String>> = text.split(between).map(|p| self.find(p, depth + 1)).collect();
                if parts.iter().any(Option::is_some) {
                    return Some(parts.into_iter().zip(text.split(between)).map(|(new, old)| new.unwrap_or_else(|| old.into())).collect::<Vec<_>>().join(between));
                }
            }
        }
        // Marks and spaces around it.
        let odd = |c: char| !c.is_alphanumeric() && !"「」（）《》{}".contains(c);
        let inner = text.trim_matches(odd);
        if inner.len() < text.len() && !inner.is_empty() {
            let at = text.find(inner)?;
            return Some(format!("{}{}{}", &text[..at], self.find(inner, depth + 1)?, &text[at + inner.len()..]));
        }
        None
    }
}

#[test]
fn texts_are_found_with_what_changes_in_them() {
    let own = [("主页".to_string(), "Start".to_string()), ("还有 {} 天，{}".into(), "{1} for {0} days".into())];
    let en = Language::open("en-us", &own).unwrap();
    let say = |t: &str| en.say(t).map(|t| t.to_string());
    assert_eq!(say("主页").as_deref(), Some("Start"));
    assert_eq!(say("还有 3 天，设置").as_deref(), Some("Settings for 3 days"));
    assert_eq!(say("已新建歌单「我的歌」").as_deref(), Some("Created \"我的歌\""));
    assert_eq!(say("更新「短剧集」？").as_deref(), Some("Update “短剧集”?"));
    assert_eq!(say("更新短剧集？"), None);
    assert_eq!(say("内置原生 · v1").as_deref(), Some("Built in · v1"));
    assert_eq!(say("✓  滚动").as_deref(), Some("✓  Scroll"));
    assert_eq!(say("12 首").as_deref(), Some("12 songs"));
    assert_eq!(say("已从本地音乐移除 2 首").as_deref(), Some("Removed 2 songs from local music"));
    assert_eq!(say("已从歌单移除 2 首").as_deref(), Some("Removed 2 songs from the playlist"));
    let tw = Language::open("zh-tw", &[]).unwrap();
    assert_eq!(tw.say("已从本地音乐移除 2 首").as_deref(), Some("已從本地音樂移除 2 首"));
    assert_eq!(tw.say("已从歌单移除 2 首").as_deref(), Some("已從歌單移除 2 首"));
    let local = "歌单「A」里有这些歌，也会一起移除。设备里的文件会保留。";
    let synced = "歌单「A」里有这些歌，也会一起移除。正在同步的设备也会一起移除。设备里的文件会保留。";
    assert_eq!(say(local).unwrap().trim(), "These songs will also be removed from 「A」. The files will stay on the device.");
    assert_eq!(say(synced).as_deref(), Some("These songs will also be removed from 「A」. The files will stay on the device. Synced devices remove them too."));
    assert_eq!(tw.say(local).as_deref(), Some("歌單「A」裡有這些歌，也會一起移除。裝置裡的檔案會保留。"));
    assert_eq!(tw.say(synced).as_deref(), Some("歌單「A」裡有這些歌，也會一起移除。正在同步的裝置也會一起移除。裝置裡的檔案會保留。"));
    assert_eq!((say("最后一首"), say("晴天"), say("abc")), (None, None, None));
    assert!(Language::open("zh-cn", &[]).is_none());
    assert_eq!((nearest("zh-HK"), nearest("zh_CN.UTF-8"), nearest("de-DE"), nearest("C")), ("zh-tw", "zh-cn", "en-us", "zh-cn"));
}
/// Every line has as many gaps on both sides.
#[test]
fn tables_are_whole() {
    for base in ["en-us", "zh-tw"] {
        for line in table(base).unwrap().lines() {
            let (from, to) = line.split_once('\t').expect(line);
            let gaps = to.matches('{').count();
            assert_eq!(from.matches("{}").count(), gaps, "{line}");
            assert!(!from.is_empty() && !to.is_empty(), "{line}");
        }
    }
}
