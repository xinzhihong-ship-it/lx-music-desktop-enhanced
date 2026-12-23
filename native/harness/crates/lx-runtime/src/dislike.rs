//! Rules of the "不喜欢" list: `歌名@歌手`, `歌名` or `@歌手`, one per line, as in the original.
use crate::{library::Song, store::{writing, Store}, Result};
use std::collections::HashSet;

const KEY: &str = "dislike_rules";

/// Rules in their order. Both sides of a sync compare a hash of the text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    order: Vec<String>,
    all: HashSet<String>,
}

fn clean(text: &str) -> String {
    text.replace('@', "#").to_lowercase().trim().into()
}
fn rule(name: &str, singer: &str) -> String {
    let (name, singer) = (clean(name), clean(singer));
    if singer.is_empty() { name } else { format!("{name}@{singer}") }
}

impl Rules {
    pub fn parse(text: &str) -> Self {
        let mut rules = Self::default();
        for line in text.lines() {
            let mut parts = line.split('@');
            rules.add(parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        }
        rules
    }
    pub fn text(&self) -> String {
        self.order.join("\n")
    }
    pub fn len(&self) -> usize {
        self.order.len()
    }
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.order.iter().map(String::as_str)
    }
    pub fn has(&self, rule: &str) -> bool {
        self.all.contains(rule)
    }
    pub fn add(&mut self, name: &str, singer: &str) {
        let rule = rule(name, singer);
        if !rule.is_empty() && self.all.insert(rule.clone()) {
            self.order.push(rule);
        }
    }
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.order.retain(|r| keep(r));
        self.all = self.order.iter().cloned().collect();
    }
    /// The rule that blocks a song.
    pub fn blocking(&self, song: &Song) -> Option<String> {
        if self.order.is_empty() {
            return None;
        }
        let singer = clean(&song.artist);
        [rule(&song.name, &song.artist), clean(&song.name), format!("@{singer}")].into_iter().find(|r| r != "@" && self.all.contains(r))
    }
    pub fn load(db: &Store) -> Self {
        db.get(KEY).map(|t| Self::parse(&t)).unwrap_or_default()
    }
    pub(crate) fn store(&self, db: &Store) -> Result<()> {
        db.set(KEY, &self.text())
    }
    /// Change the stored rules, which other devices may have changed meanwhile.
    pub fn edit(db: &Store, change: impl FnOnce(&mut Self)) -> Result<Self> {
        let lock = writing();
        let mut rules = Self::load(db);
        change(&mut rules);
        rules.store(db)?;
        lock.changed();
        Ok(rules)
    }
}

#[test]
fn rules_match_like_the_original() {
    let rules = Rules::parse("  Hello @ Adele \n\n晴天\n@周杰伦\nhello@adele\nA@B@C\n@");
    assert_eq!(rules.text(), "hello@adele\n晴天\n@周杰伦\na@b");
    let song = |name: &str, artist: &str| Song { name: name.into(), artist: artist.into(), ..Song::from_other_device(&serde_json::json!({"id": "x"})) };
    assert_eq!(rules.blocking(&song("HELLO", "Adele")).unwrap(), "hello@adele");
    assert_eq!(rules.blocking(&song("晴天", "别人")).unwrap(), "晴天");
    assert_eq!(rules.blocking(&song("七里香", "周杰伦")).unwrap(), "@周杰伦");
    assert!(rules.blocking(&song("Hello", "别人")).is_none());
    assert!(rules.blocking(&song("", "")).is_none());
    let mut more = Rules::default();
    more.add("a@b", "");
    assert_eq!(more.text(), "a#b");
}
