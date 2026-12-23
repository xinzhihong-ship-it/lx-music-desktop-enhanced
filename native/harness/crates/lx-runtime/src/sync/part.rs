//! What the two synchronised parts, the song lists and the "不喜欢" rules, have in common.
use super::data::{Lists, Mode};
use super::session::{Session, Slot};
use super::{Cache, Core};
use crate::{catalog::md5_hex, dislike::Rules, store::{Store, Writing}, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Mutex;

pub(super) trait Part: Clone + PartialEq + Default + Send + 'static {
    /// Prefix of the function names.
    const NAME: &'static str;
    const ACTION: &'static str;
    fn from_remote(v: &Value) -> Self;
    fn to_remote(&self) -> Value;
    fn hash(&self) -> String;
    fn nothing(&self) -> bool;
    fn act(&mut self, action: &Value) -> Result<()>;
    fn actions(&self, new: &Self) -> Vec<Value>;
    fn seen_by(&self, mobile: bool) -> Self;
    fn with_hidden(self, local: &Self, mobile: bool) -> Self;
    fn choose(local: &Self, remote: &Self, mode: Mode) -> Self;
    fn merge(local: &Self, remote: &Self, base: &Self) -> Self;
    /// Something of `self` is missing in `new`.
    fn loses(&self, new: &Self) -> bool;
    fn load(db: &Store) -> Result<Self>;
    fn save(&self, old: &Self, db: &Store, lock: &Writing) -> Result<()>;
    fn cache(core: &Core) -> &Mutex<Cache<Self>>;
    fn slot(session: &Session) -> &Mutex<Slot<Self>>;
}

impl Part for Lists {
    const NAME: &'static str = "list";
    const ACTION: &'static str = "onListSyncAction";
    fn from_remote(v: &Value) -> Self {
        Self::from_value(v)
    }
    fn to_remote(&self) -> Value {
        self.to_value()
    }
    fn hash(&self) -> String {
        self.digest()
    }
    fn nothing(&self) -> bool {
        self.is_empty()
    }
    fn act(&mut self, action: &Value) -> Result<()> {
        self.apply(action)
    }
    fn actions(&self, new: &Self) -> Vec<Value> {
        self.changes(new)
    }
    fn seen_by(&self, mobile: bool) -> Self {
        self.visible(mobile)
    }
    fn with_hidden(self, local: &Self, mobile: bool) -> Self {
        self.restore(local, mobile)
    }
    fn choose(local: &Self, remote: &Self, mode: Mode) -> Self {
        super::data::combine(local, remote, mode)
    }
    fn merge(local: &Self, remote: &Self, base: &Self) -> Self {
        super::data::reconcile(local, remote, base)
    }
    fn loses(&self, new: &Self) -> bool {
        let ids = ["default", "love"].into_iter().chain(self.user.iter().map(|l| l.id.as_str()));
        ids.into_iter().any(|id| {
            let Some(there) = new.list(id) else { return true };
            let there: HashSet<&str> = there.iter().map(|t| super::data::track_id(t)).collect();
            self.list(id).into_iter().flatten().any(|t| !there.contains(super::data::track_id(t)))
        })
    }
    fn load(db: &Store) -> Result<Self> {
        db.shared()
    }
    fn save(&self, old: &Self, db: &Store, lock: &Writing) -> Result<()> {
        db.share(old, self, lock)
    }
    fn cache(core: &Core) -> &Mutex<Cache<Self>> {
        &core.lists
    }
    fn slot(session: &Session) -> &Mutex<Slot<Self>> {
        &session.lists
    }
}

impl Part for Rules {
    const NAME: &'static str = "dislike";
    const ACTION: &'static str = "onDislikeSyncAction";
    fn from_remote(v: &Value) -> Self {
        Self::parse(v.as_str().unwrap_or_default())
    }
    fn to_remote(&self) -> Value {
        self.text().into()
    }
    fn hash(&self) -> String {
        md5_hex(self.text().as_bytes())
    }
    fn nothing(&self) -> bool {
        self.is_empty()
    }
    fn act(&mut self, action: &Value) -> Result<()> {
        let data = &action["data"];
        match action["action"].as_str().unwrap_or_default() {
            "dislike_data_overwrite" => *self = Self::from_remote(data),
            "dislike_music_clear" => *self = Self::default(),
            "dislike_music_add" => {
                for song in data.as_array().into_iter().flatten() {
                    // The original joins and splits the text again, so an `@` ends the name.
                    let text = |k: &str| song[k].as_str().unwrap_or_default();
                    let line = Self::parse(&format!("{}@{}", text("name"), text("singer")).replace('\n', " "));
                    for rule in line.iter() {
                        let (name, singer) = rule.split_once('@').unwrap_or((rule, ""));
                        self.add(name, singer);
                    }
                }
            }
            other => return Err(format!("未知的同步操作 {other}").into()),
        }
        Ok(())
    }
    fn actions(&self, new: &Self) -> Vec<Value> {
        if self == new {
            return Vec::new();
        }
        if new.is_empty() {
            return vec![json!({ "action": "dislike_music_clear" })];
        }
        if new.iter().zip(self.iter()).take_while(|(a, b)| a == b).count() == self.len() {
            let added: Vec<Value> = new
                .iter()
                .skip(self.len())
                .map(|r| r.split_once('@').unwrap_or((r, "")))
                .map(|(name, singer)| json!({ "name": name, "singer": singer }))
                .collect();
            return vec![json!({ "action": "dislike_music_add", "data": added })];
        }
        vec![json!({ "action": "dislike_data_overwrite", "data": new.text() })]
    }
    fn seen_by(&self, _: bool) -> Self {
        self.clone()
    }
    fn with_hidden(self, _: &Self, _: bool) -> Self {
        self
    }
    fn choose(local: &Self, remote: &Self, mode: Mode) -> Self {
        let join = |a: &Self, b: &Self| Self::parse(&format!("{}\n{}", a.text(), b.text()));
        match mode {
            Mode::MergeLocal => join(local, remote),
            Mode::MergeRemote => join(remote, local),
            Mode::OverwriteRemote | Mode::OverwriteRemoteFull => local.clone(),
            Mode::OverwriteLocal | Mode::OverwriteLocalFull => remote.clone(),
        }
    }
    fn merge(local: &Self, remote: &Self, base: &Self) -> Self {
        let mut all = Self::choose(local, remote, Mode::MergeLocal);
        all.retain(|r| !base.has(r) || local.has(r) && remote.has(r));
        all
    }
    fn loses(&self, new: &Self) -> bool {
        self.iter().any(|r| !new.has(r))
    }
    fn load(db: &Store) -> Result<Self> {
        Ok(Rules::load(db))
    }
    fn save(&self, _: &Self, db: &Store, lock: &Writing) -> Result<()> {
        self.store(db)?;
        lock.changed();
        Ok(())
    }
    fn cache(core: &Core) -> &Mutex<Cache<Self>> {
        &core.rules
    }
    fn slot(session: &Session) -> &Mutex<Slot<Self>> {
        &session.rules
    }
}

#[test]
fn dislike_changes_and_merges() {
    let (a, b) = (Rules::parse("x\ny@z"), Rules::parse("x\ny@z\n@w\nq"));
    for (from, to, action) in [(&a, &b, "dislike_music_add"), (&b, &a, "dislike_data_overwrite"), (&a, &Rules::default(), "dislike_music_clear")] {
        let actions = from.actions(to);
        assert_eq!((actions.len(), actions[0]["action"].as_str().unwrap()), (1, action));
        let mut now = from.clone();
        now.act(&actions[0]).unwrap();
        assert_eq!(&now, to);
    }
    assert!(a.actions(&a).is_empty());
    // One side removed x and the other y@z; each added something.
    let merged = Rules::merge(&Rules::parse("y@z\nhere"), &Rules::parse("x\nthere"), &a);
    assert_eq!(merged.text(), "here\nthere");
}
