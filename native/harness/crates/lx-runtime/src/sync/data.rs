//! Lists as the sync protocol of the original application sees them. Pure functions only:
//! applying and producing actions, merging two sides, and hiding what the other side must not get.
use crate::{catalog::md5_hex, Result};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub type Track = Arc<Value>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserList {
    pub id: String,
    /// Everything but the songs, in the field order of the original.
    pub info: Map<String, Value>,
    pub songs: Vec<Track>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub trial: Vec<Track>,
    pub love: Vec<Track>,
    pub user: Vec<UserList>,
}

pub fn track_id(t: &Value) -> &str {
    t["id"].as_str().unwrap_or_default()
}
fn tracks(v: &Value) -> Vec<Track> {
    v.as_array().into_iter().flatten().filter(|t| !track_id(t).is_empty()).cloned().map(Arc::new).collect()
}

impl UserList {
    /// Fields in a fixed order, because both sides compare a hash of the text.
    pub fn new(mut info: Map<String, Value>, songs: Vec<Track>) -> Option<Self> {
        info.remove("list");
        info.remove("position");
        let id = info.get("id")?.as_str().filter(|s| !s.is_empty())?.to_owned();
        let mut sorted = Map::new();
        for key in ["id", "name", "source", "sourceListId", "locationUpdateTime"] {
            if let Some(v) = info.remove(key) {
                sorted.insert(key.into(), v);
            }
        }
        sorted.extend(info);
        Some(Self { id, info: sorted, songs })
    }
    fn from_value(v: &Value) -> Option<Self> {
        Self::new(v.as_object()?.clone(), tracks(&v["list"]))
    }
    fn moved(&self) -> f64 {
        self.info.get("locationUpdateTime").and_then(Value::as_f64).unwrap_or(0.)
    }
}

impl Lists {
    pub fn from_value(v: &Value) -> Self {
        let mut seen = HashSet::new();
        let user = v["userList"].as_array().into_iter().flatten().filter_map(UserList::from_value);
        Self {
            trial: tracks(&v["defaultList"]),
            love: tracks(&v["loveList"]),
            user: user.filter(|l| seen.insert(l.id.clone())).collect(),
        }
    }
    pub fn to_value(&self) -> Value {
        let user: Vec<Value> = self
            .user
            .iter()
            .map(|l| {
                let mut v = l.info.clone();
                v.insert("list".into(), json!(l.songs));
                Value::Object(v)
            })
            .collect();
        json!({ "defaultList": self.trial, "loveList": self.love, "userList": user })
    }
    pub fn digest(&self) -> String {
        md5_hex(self.to_value().to_string().as_bytes())
    }
    pub fn is_empty(&self) -> bool {
        self.trial.is_empty() && self.love.is_empty() && self.user.is_empty()
    }
    pub fn songs(&self) -> usize {
        self.trial.len() + self.love.len() + self.user.iter().map(|l| l.songs.len()).sum::<usize>()
    }
    pub fn list(&self, id: &str) -> Option<&Vec<Track>> {
        match id {
            "default" => Some(&self.trial),
            "love" => Some(&self.love),
            _ => self.user.iter().find(|l| l.id == id).map(|l| &l.songs),
        }
    }
    fn list_mut(&mut self, id: &str) -> Option<&mut Vec<Track>> {
        match id {
            "default" => Some(&mut self.trial),
            "love" => Some(&mut self.love),
            _ => self.user.iter_mut().find(|l| l.id == id).map(|l| &mut l.songs),
        }
    }

    /// Apply one action of the protocol the way the original database does.
    pub fn apply(&mut self, event: &Value) -> Result<()> {
        let data = &event["data"];
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let ids = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        let position = |v: &Value, len: usize| v.as_i64().filter(|n| (0..len as i64).contains(n)).map_or(len, |n| n as usize);
        let set = |v: &Value| ids(v).into_iter().collect::<HashSet<_>>();
        match event["action"].as_str().unwrap_or_default() {
            "list_data_overwrite" => *self = Self::from_value(data),
            "list_create" => {
                let mut at = position(&data["position"], self.user.len());
                for info in data["listInfos"].as_array().into_iter().flatten() {
                    let Some(list) = info.as_object().and_then(|i| UserList::new(i.clone(), Vec::new())) else { continue };
                    if matches!(list.id.as_str(), "default" | "love" | "temp") || self.user.iter().any(|l| l.id == list.id) {
                        continue;
                    }
                    self.user.insert(at, list);
                    at += 1;
                }
            }
            "list_remove" => {
                let gone = set(data);
                self.user.retain(|l| !gone.contains(&l.id));
            }
            "list_update" => {
                for info in data.as_array().into_iter().flatten() {
                    let Some(new) = info.as_object().and_then(|i| UserList::new(i.clone(), Vec::new())) else { continue };
                    if let Some(list) = self.user.iter_mut().find(|l| l.id == new.id) {
                        list.info = new.info;
                    }
                }
            }
            "list_update_position" => {
                let moving = set(&data["ids"]);
                let (mut picked, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.user).into_iter().partition(|l| moving.contains(&l.id));
                let now = now_ms();
                picked.iter_mut().for_each(|l| {
                    l.info.insert("locationUpdateTime".into(), now.into());
                });
                let at = position(&data["position"], rest.len());
                rest.splice(at..at, picked);
                self.user = rest;
            }
            "list_music_add" => {
                if let Some(list) = self.list_mut(&text(&data["id"])) {
                    add(list, tracks(&data["musicInfos"]), data["addMusicLocationType"] == "top");
                }
            }
            "list_music_move" => {
                let songs = tracks(&data["musicInfos"]);
                let gone: HashSet<_> = songs.iter().map(|t| track_id(t).to_owned()).collect();
                let (from, to) = (text(&data["fromId"]), text(&data["toId"]));
                if from != to {
                    if let Some(list) = self.list_mut(&from) {
                        list.retain(|t| !gone.contains(track_id(t)));
                    }
                    if let Some(list) = self.list_mut(&to) {
                        add(list, songs, data["addMusicLocationType"] == "top");
                    }
                }
            }
            "list_music_remove" => {
                let gone = set(&data["ids"]);
                if let Some(list) = self.list_mut(&text(&data["listId"])) {
                    list.retain(|t| !gone.contains(track_id(t)));
                }
            }
            "list_music_update" => {
                for item in data.as_array().into_iter().flatten() {
                    let new = &item["musicInfo"];
                    let list = self.list_mut(&text(&item["id"]));
                    if let Some(old) = list.and_then(|l| l.iter_mut().find(|t| track_id(t) == track_id(new) && !track_id(t).is_empty())) {
                        *old = Arc::new(new.clone());
                    }
                }
            }
            "list_music_update_position" => {
                let order = ids(&data["ids"]);
                if let Some(list) = self.list_mut(&text(&data["listId"])) {
                    let moving: HashSet<_> = order.iter().map(String::as_str).collect();
                    let (picked, mut rest): (Vec<_>, Vec<_>) = std::mem::take(list).into_iter().partition(|t| moving.contains(track_id(t)));
                    let by_id: HashMap<_, _> = picked.iter().map(|t| (track_id(t), t)).collect();
                    let mut used = HashSet::new();
                    let picked: Vec<Track> =
                        order.iter().filter(|id| used.insert(id.as_str())).filter_map(|id| by_id.get(id.as_str()).map(|t| (*t).clone())).collect();
                    let at = position(&data["position"], rest.len());
                    rest.splice(at..at, picked);
                    *list = rest;
                }
            }
            "list_music_overwrite" => {
                let songs = tracks(&data["musicInfos"]);
                if let Some(list) = self.list_mut(&text(&data["listId"])) {
                    list.clear();
                    add(list, songs, false);
                }
            }
            "list_music_clear" => {
                for id in ids(data) {
                    if let Some(list) = self.list_mut(&id) {
                        list.clear();
                    }
                }
            }
            _ => return Err("unknown list sync action".into()),
        }
        Ok(())
    }

    /// Actions that turn `self` into `new` on a device that has `self`.
    pub fn changes(&self, new: &Self) -> Vec<Value> {
        let mut out = Vec::new();
        let act = |action: &str, data: Value| json!({ "action": action, "data": data });
        let kept: HashSet<&str> = new.user.iter().map(|l| l.id.as_str()).collect();
        let gone: Vec<&str> = self.user.iter().map(|l| l.id.as_str()).filter(|id| !kept.contains(id)).collect();
        let mut order: Vec<&str> = self.user.iter().map(|l| l.id.as_str()).filter(|id| kept.contains(id)).collect();
        if !gone.is_empty() {
            out.push(act("list_remove", json!(gone)));
        }
        let old: HashMap<&str, &UserList> = self.user.iter().map(|l| (l.id.as_str(), l)).collect();
        for (at, list) in new.user.iter().enumerate() {
            match old.get(list.id.as_str()) {
                None => {
                    let place = if at >= order.len() { -1 } else { at as i64 };
                    order.insert(at.min(order.len()), &list.id);
                    out.push(act("list_create", json!({ "position": place, "listInfos": [list.info] })));
                }
                Some(_) if order.get(at) != Some(&list.id.as_str()) => {
                    order.retain(|id| *id != list.id);
                    order.insert(at.min(order.len()), &list.id);
                    out.push(act("list_update_position", json!({ "position": at, "ids": [list.id] })));
                }
                _ => {}
            }
        }
        // Every device notes the time of a move by itself, so that alone is no difference. Sending it
        // back would also undo a rename the other device makes meanwhile.
        let differs = |a: &Map<String, Value>, b: &Map<String, Value>| a.iter().chain(b).any(|(k, _)| k != "locationUpdateTime" && a.get(k) != b.get(k));
        let infos: Vec<_> = new.user.iter().filter(|l| old.get(l.id.as_str()).is_some_and(|o| differs(&o.info, &l.info))).map(|l| &l.info).collect();
        if !infos.is_empty() {
            out.push(act("list_update", json!(infos)));
        }
        let empty = Vec::new();
        songs_changed("default", &self.trial, &new.trial, &mut out);
        songs_changed("love", &self.love, &new.love, &mut out);
        for list in &new.user {
            songs_changed(&list.id, old.get(list.id.as_str()).map_or(&empty, |l| &l.songs), &list.songs, &mut out);
        }
        out
    }

    /// The part another device may see.
    pub fn visible(&self, mobile: bool) -> Self {
        let pick = |l: &[Track]| l.iter().filter(|t| !hidden(t, mobile)).cloned().collect();
        let user = self.user.iter().filter(|l| !hidden_list(l, mobile));
        Self {
            trial: pick(&self.trial),
            love: pick(&self.love),
            user: user.map(|l| UserList { songs: pick(&l.songs), ..l.clone() }).collect(),
        }
    }
    /// Put what was hidden from the other device back into its answer, next to its old neighbours.
    pub fn restore(self, local: &Self, mobile: bool) -> Self {
        let songs = |old: &[Track], new| restore(old, new, |t: &Track| track_id(t).to_owned(), |t| hidden(t, mobile));
        let user = self.user.into_iter().map(|mut l| {
            if let Some(old) = local.user.iter().find(|o| o.id == l.id) {
                l.songs = songs(&old.songs, l.songs);
            }
            l
        });
        Self {
            trial: songs(&local.trial, self.trial),
            love: songs(&local.love, self.love),
            user: restore(&local.user, user.collect(), |l| l.id.clone(), |l| hidden_list(l, mobile)),
        }
    }
}

/// Direct links may carry private credentials, so they never leave this computer.
/// Phones know neither Bilibili nor Soda Music nor the song index.
fn hidden(t: &Track, mobile: bool) -> bool {
    t["source"] == "https" || t["source"] == "http" || mobile && ["bili", "git", "qs"].iter().any(|s| t["source"] == *s)
}
fn hidden_list(l: &UserList, mobile: bool) -> bool {
    mobile && l.info.get("source").is_some_and(|s| s == "bili" || s == "qs")
}

fn restore<T: Clone>(old: &[T], new: Vec<T>, id: impl Fn(&T) -> String, hidden: impl Fn(&T) -> bool) -> Vec<T> {
    let present: HashSet<String> = new.iter().map(&id).collect();
    let mut after: HashMap<Option<String>, Vec<T>> = HashMap::new();
    let mut anchor = None;
    for item in old {
        let key = id(item);
        if present.contains(&key) {
            anchor = Some(key);
        } else if hidden(item) {
            after.entry(anchor.clone()).or_default().push(item.clone());
        }
    }
    if after.is_empty() {
        return new;
    }
    let mut out = after.remove(&None).unwrap_or_default();
    for item in new {
        let group = after.remove(&Some(id(&item)));
        out.push(item);
        out.extend(group.into_iter().flatten());
    }
    out
}

fn add(list: &mut Vec<Track>, songs: Vec<Track>, top: bool) {
    let mut seen: HashSet<String> = list.iter().map(|t| track_id(t).to_owned()).collect();
    let songs: Vec<_> = songs.into_iter().filter(|t| seen.insert(track_id(t).to_owned())).collect();
    let at = if top { 0 } else { list.len() };
    list.splice(at..at, songs);
}

fn songs_changed(id: &str, old: &[Track], new: &[Track], out: &mut Vec<Value>) {
    if old == new {
        return;
    }
    let act = |action: &str, data: Value| json!({ "action": action, "data": data });
    if new.is_empty() {
        out.push(act("list_music_clear", json!([id])));
        return;
    }
    let before: HashMap<&str, &Track> = old.iter().map(|t| (track_id(t), t)).collect();
    let after: HashSet<&str> = new.iter().map(|t| track_id(t)).collect();
    let kept: Vec<&str> = old.iter().map(|t| track_id(t)).filter(|id| after.contains(id)).collect();
    let fresh: Vec<&Track> = new.iter().filter(|t| !before.contains_key(track_id(t))).collect();
    let still: Vec<&str> = new.iter().map(|t| track_id(t)).filter(|id| before.contains_key(id)).collect();
    let bottom = new[new.len() - fresh.len()..].iter().eq(fresh.iter().copied());
    let top = new[..fresh.len()].iter().eq(fresh.iter().copied());
    if kept != still || !(top || bottom) || kept.is_empty() {
        out.push(act("list_music_overwrite", json!({ "listId": id, "musicInfos": new })));
        return;
    }
    let gone: Vec<&str> = old.iter().map(|t| track_id(t)).filter(|id| !after.contains(id)).collect();
    if !gone.is_empty() {
        out.push(act("list_music_remove", json!({ "listId": id, "ids": gone })));
    }
    let edited: Vec<Value> = new
        .iter()
        .filter(|t| before.get(track_id(t)).is_some_and(|o| *o != *t))
        .map(|t| json!({ "id": id, "musicInfo": t }))
        .collect();
    if !edited.is_empty() {
        out.push(act("list_music_update", json!(edited)));
    }
    if !fresh.is_empty() {
        let place = if bottom { "bottom" } else { "top" };
        out.push(act("list_music_add", json!({ "id": id, "musicInfos": fresh, "addMusicLocationType": place })));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    MergeLocal,
    MergeRemote,
    OverwriteRemote,
    OverwriteLocal,
    OverwriteRemoteFull,
    OverwriteLocalFull,
}
impl Mode {
    /// Names of the protocol; "local" is the side that asks.
    const NAMES: [(&'static str, Self); 6] = [
        ("merge_local_remote", Self::MergeLocal),
        ("merge_remote_local", Self::MergeRemote),
        ("overwrite_local_remote", Self::OverwriteRemote),
        ("overwrite_remote_local", Self::OverwriteLocal),
        ("overwrite_local_remote_full", Self::OverwriteRemoteFull),
        ("overwrite_remote_local_full", Self::OverwriteLocalFull),
    ];
    pub fn parse(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|(n, _)| *n == name).map(|(_, m)| *m)
    }
    pub fn name(self) -> &'static str {
        Self::NAMES.iter().find(|(_, m)| *m == self).map_or("", |(n, _)| n)
    }
}

fn union(source: &[Track], target: &[Track]) -> Vec<Track> {
    join(source, target, &HashSet::new())
}
/// Songs only `target` has go to the top, where the original puts new songs.
fn join(source: &[Track], target: &[Track], without: &HashSet<&str>) -> Vec<Track> {
    let mut seen = HashSet::new();
    let mut out: Vec<Track> = target
        .iter()
        .chain(source)
        .rev()
        .filter(|t| !without.contains(track_id(t)) && seen.insert(track_id(t)))
        .cloned()
        .collect();
    out.reverse();
    out
}
fn place(lists: &mut Vec<UserList>, index: usize, list: UserList) {
    if list.moved() > 0. {
        lists.insert(index.min(lists.len()), list);
    } else {
        lists.push(list);
    }
}

fn merge(source: &Lists, target: &Lists, overwrite: bool) -> Lists {
    let songs = |a: &[Track], b: &[Track]| if overwrite { a.to_vec() } else { union(a, b) };
    let mut user = source.user.clone();
    for (index, list) in target.user.iter().enumerate() {
        let Some(at) = user.iter().position(|l| l.id == list.id) else {
            place(&mut user, index, list.clone());
            continue;
        };
        if overwrite {
            continue;
        }
        user[at].songs = union(&user[at].songs, &list.songs);
        if list.moved() < user[at].moved() {
            let mut moved = user.remove(at);
            moved.info.insert("locationUpdateTime".into(), list.info.get("locationUpdateTime").cloned().unwrap_or(Value::Null));
            user.insert(index.min(user.len()), moved);
        }
    }
    Lists { trial: songs(&source.trial, &target.trial), love: songs(&source.love, &target.love), user }
}

/// First contact of two devices that both have songs; the user chose how.
pub fn combine(local: &Lists, remote: &Lists, mode: Mode) -> Lists {
    match mode {
        Mode::MergeLocal => merge(local, remote, false),
        Mode::MergeRemote => merge(remote, local, false),
        Mode::OverwriteRemote => merge(local, remote, true),
        Mode::OverwriteLocal => merge(remote, local, true),
        Mode::OverwriteRemoteFull => local.clone(),
        Mode::OverwriteLocalFull => remote.clone(),
    }
}

/// Three-way merge from the state both devices had after their last contact.
pub fn reconcile(local: &Lists, remote: &Lists, base: &Lists) -> Lists {
    // With edits on one side only, that side is right in every detail, also in its order.
    if local == base {
        return remote.clone();
    }
    if remote == base {
        return local.clone();
    }
    let songs = |local: &[Track], remote: &[Track], base: &[Track]| {
        if local == base {
            return remote.to_vec();
        }
        if remote == base {
            return local.to_vec();
        }
        let here: HashSet<&str> = local.iter().map(|t| track_id(t)).collect();
        let there: HashSet<&str> = remote.iter().map(|t| track_id(t)).collect();
        let gone = base.iter().map(|t| track_id(t)).filter(|id| !here.contains(id) || !there.contains(id)).collect();
        join(local, remote, &gone)
    };
    fn index(lists: &Lists) -> HashMap<&str, &UserList> {
        lists.user.iter().map(|l| (l.id.as_str(), l)).collect()
    }
    let (here, there, before) = (index(local), index(remote), index(base));
    let gone: HashSet<&str> = before.keys().copied().filter(|id| !here.contains_key(id) || !there.contains_key(id)).collect();
    let mut user = Vec::new();
    for list in local.user.iter().filter(|l| !gone.contains(l.id.as_str())) {
        let mut list = list.clone();
        if let Some(other) = there.get(list.id.as_str()) {
            let old = before.get(list.id.as_str());
            for key in ["name", "source", "sourceListId"] {
                // Unchanged here means that the other side's value is the newer one.
                if old.map_or(Some(&Value::Null), |o| o.info.get(key)) == list.info.get(key) {
                    if let Some(v) = other.info.get(key) {
                        list.info.insert(key.into(), v.clone());
                    }
                }
            }
            list.songs = songs(&list.songs, &other.songs, old.map_or(&[], |o| &o.songs));
        }
        user.push(list);
    }
    for (index, list) in remote.user.iter().enumerate().filter(|(_, l)| !gone.contains(l.id.as_str())) {
        let Some(at) = user.iter().position(|l| l.id == list.id) else {
            place(&mut user, index, list.clone());
            continue;
        };
        if user[at].moved() < list.moved() {
            let mut moved = user.remove(at);
            moved.info.insert("locationUpdateTime".into(), list.info["locationUpdateTime"].clone());
            user.insert(index.min(user.len()), moved);
        }
    }
    Lists {
        trial: songs(&local.trial, &remote.trial, &base.trial),
        love: songs(&local.love, &remote.love, &base.love),
        user,
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Track {
        Arc::new(json!({ "id": id, "name": id, "singer": "s", "source": id.split('_').next(), "interval": "01:00", "meta": { "songId": id } }))
    }
    fn songs(ids: &str) -> Vec<Track> {
        ids.split_whitespace().map(song).collect()
    }
    fn list(id: &str, ids: &str) -> UserList {
        let info = json!({ "id": id, "name": id, "source": null, "sourceListId": null, "locationUpdateTime": null });
        UserList::new(info.as_object().unwrap().clone(), songs(ids)).unwrap()
    }
    fn ids(list: &[Track]) -> String {
        list.iter().map(|t| track_id(t)).collect::<Vec<_>>().join(" ")
    }

    /// Small deterministic generator, enough to shuffle test data.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % n
        }
        fn lists(&mut self) -> Lists {
            let mut pick = |n: usize| {
                let mut all: Vec<_> = (0..12).map(|i| song(&format!("{}_{i}", ["wy", "bili", "https", "tx"][i % 4]))).collect();
                let len = self.roll(n);
                (0..len).map(|_| { let i = self.roll(all.len()); all.remove(i) }).collect::<Vec<_>>()
            };
            let (trial, love, a, b, c) = (pick(9), pick(9), pick(9), pick(9), pick(9));
            let mut user = Vec::new();
            for (i, songs) in [a, b, c].into_iter().enumerate() {
                if self.roll(4) > 0 {
                    let mut l = list(&format!("list{i}"), "");
                    l.songs = songs;
                    if self.roll(3) == 0 {
                        l.info.insert("name".into(), format!("name{}", self.roll(3)).into());
                    }
                    if i == 1 {
                        l.info.insert("source".into(), "bili".into());
                    }
                    let at = self.roll(user.len() + 1);
                    user.insert(at, l);
                }
            }
            Lists { trial, love, user }
        }
    }
    /// Moving a list stamps it with the current time on every device.
    fn unstamped(mut l: Lists) -> Lists {
        l.user.iter_mut().for_each(|u| { u.info.insert("locationUpdateTime".into(), Value::Null); });
        l
    }

    #[test]
    fn actions_reproduce_any_change() {
        let mut dice = Dice(7);
        for _ in 0..800 {
            let (old, new) = (dice.lists(), dice.lists());
            let mut copy = old.clone();
            for action in old.changes(&new) {
                copy.apply(&action).unwrap();
            }
            assert_eq!(unstamped(copy), unstamped(new.clone()));
            assert!(new.changes(&new).is_empty());
            assert_eq!(Lists::from_value(&new.to_value()), new);
        }
    }
    #[test]
    fn hidden_songs_never_leave_and_never_vanish() {
        let mut dice = Dice(11);
        for round in 0..800 {
            let mobile = round % 2 == 0;
            let local = dice.lists();
            let shown = local.visible(mobile);
            assert!(!shown.to_value().to_string().contains("https_"));
            assert!(!mobile || !shown.to_value().to_string().contains("bili"));
            // An untouched answer changes nothing, whatever was hidden.
            assert_eq!(shown.clone().restore(&local, mobile), local);
            let edited = Lists { trial: Vec::new(), love: songs("tx_99"), user: shown.user.clone() };
            let back = edited.restore(&local, mobile);
            let count = |l: &[Track]| l.iter().filter(|t| hidden(t, mobile)).count();
            assert_eq!(count(&back.trial), count(&local.trial));
            assert_eq!(count(&back.love), count(&local.love));
            assert_eq!(back.user, local.user);
        }
    }
    #[test]
    fn small_edits_become_small_actions() {
        let old = Lists { love: songs("wy_1 wy_2 wy_3"), ..Default::default() };
        let one = |ids: &str| {
            let actions = old.changes(&Lists { love: songs(ids), ..Default::default() });
            assert_eq!(actions.len(), 1, "{actions:?}");
            (actions[0]["action"].as_str().unwrap().to_owned(), actions[0]["data"]["addMusicLocationType"].as_str().unwrap_or_default().to_owned())
        };
        assert_eq!(one("wy_1 wy_2 wy_3 wy_4"), ("list_music_add".into(), "bottom".into()));
        assert_eq!(one("wy_9 wy_1 wy_2 wy_3"), ("list_music_add".into(), "top".into()));
        assert_eq!(one("wy_1 wy_3").0, "list_music_remove");
        assert_eq!(one("wy_3 wy_2 wy_1").0, "list_music_overwrite");
        assert_eq!(one("").0, "list_music_clear");
    }
    #[test]
    fn both_sides_edits_survive_a_reconnect() {
        let base = Lists { love: songs("wy_1 wy_2 wy_3"), user: vec![list("a", "wy_1"), list("b", "wy_1")], ..Default::default() };
        let mut local = base.clone();
        local.love = songs("wy_1 wy_3 wy_4");
        local.user[0].info.insert("name".into(), "renamed here".into());
        let mut remote = base.clone();
        remote.love = songs("wy_5 wy_1 wy_2");
        remote.user.remove(1);
        remote.user.push(list("c", "wy_8"));
        let merged = reconcile(&local, &remote, &base);
        assert_eq!(ids(&merged.love), "wy_5 wy_1 wy_4");
        assert_eq!(merged.user.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(merged.user[0].info["name"], "renamed here");
        assert_eq!(reconcile(&base, &base, &base), base);
    }
}
