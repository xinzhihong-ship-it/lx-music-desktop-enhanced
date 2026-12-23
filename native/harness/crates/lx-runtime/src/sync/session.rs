//! One connected device. The same code serves both roles: `known` is what the other device has, and
//! whatever differs from the local lists is sent to it.
use super::data::{Lists, Mode};
use super::part::Part;
use super::wire::{Answer, Peer, FAILED};
use super::{lock, Core};
use crate::{dislike::Rules, store::revision, Result};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Slot<T> {
    known: T,
    ready: bool,
    /// `known` changed since it was written to disk.
    dirty: bool,
}
pub(super) struct Session {
    pub id: String,
    pub name: String,
    pub mobile: bool,
    pub peer: Arc<Peer>,
    /// First synchronisation finished.
    pub ready: AtomicBool,
    pub lists: Mutex<Slot<Lists>>,
    pub rules: Mutex<Slot<Rules>>,
}
/// Work the reading thread hands to the session's own thread, which may wait for answers.
pub(super) enum Task {
    Features { id: String, features: Value },
}

/// Changes that can remove many songs at once; a copy of the lists is kept before them.
const SWEEPING: [&str; 6] = ["list_data_overwrite", "list_remove", "list_music_overwrite", "list_music_clear", "dislike_data_overwrite", "dislike_music_clear"];

impl Session {
    pub fn new(id: String, name: String, mobile: bool, peer: Arc<Peer>) -> Arc<Self> {
        Arc::new(Self { id, name, mobile, peer, ready: false.into(), lists: Mutex::default(), rules: Mutex::default() })
    }

    /// An edit made on the other device.
    fn receive<T: Part>(&self, core: &Core, action: &Value) -> Result<()> {
        let mut slot = lock(T::slot(self));
        if !slot.ready {
            return Ok(());
        }
        let sweeping = action["action"].as_str().is_some_and(|a| SWEEPING.contains(&a));
        core.edit::<T>(sweeping.then_some(&self.name), |local| {
            // Applied to what that device sees, so its positions stay right and hidden songs survive.
            let mut seen = local.seen_by(self.mobile);
            seen.act(action)?;
            Ok(seen.with_hidden(local, self.mobile))
        })?;
        slot.known.act(action)?;
        slot.dirty = true;
        Ok(())
    }
    /// Send local edits. `known` follows with each answer, so an interrupted run continues later.
    fn push<T: Part>(&self, core: &Core) -> Result<()> {
        let actions = {
            let slot = lock(T::slot(self));
            if !slot.ready {
                return Ok(());
            }
            slot.known.actions(&core.read::<T>()?.seen_by(self.mobile))
        };
        for action in actions {
            self.peer.call(T::ACTION, json!([action]))?;
            let mut slot = lock(T::slot(self));
            slot.known.act(&action)?;
            slot.dirty = true;
        }
        Ok(())
    }
    fn settle<T: Part>(&self, core: &Core, known: T) {
        let mut slot = lock(T::slot(self));
        *slot = Slot { known, ready: true, dirty: true };
        core.remember::<T>(&self.id, &slot.known);
        slot.dirty = false;
    }
    pub fn save(&self, core: &Core) {
        fn one<T: Part>(session: &Session, core: &Core) {
            let mut slot = lock(T::slot(session));
            if std::mem::take(&mut slot.dirty) {
                core.remember::<T>(&session.id, &slot.known);
            }
        }
        one::<Lists>(self, core);
        one::<Rules>(self, core);
    }
    /// Send every local edit until the connection ends.
    fn follow(&self, core: &Core, tasks: &Receiver<Task>) {
        let mut sent = 0;
        loop {
            if self.peer.is_closed() {
                return;
            }
            let now = revision();
            if now != sent {
                if let Err(e) = self.push::<Lists>(core).and_then(|()| self.push::<Rules>(core)) {
                    core.message(&format!("与「{}」同步失败：{e}", self.name));
                    return self.peer.close(FAILED);
                }
                sent = now;
            }
            match tasks.recv_timeout(Duration::from_millis(250)) {
                Ok(Task::Features { id, features }) => {
                    self.serve::<Lists>(core, &features);
                    self.serve::<Rules>(core, &features);
                    self.peer.answer(&id, Ok(Value::Null));
                    sent = 0;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    // ---- This computer is the server ----

    /// The whole life of a client's connection after the handshake; `Session::answer_client` reads.
    pub fn lead(&self, core: &Core, tasks: &Receiver<Task>) {
        core.message(super::SYNCING);
        let first = || -> Result<()> {
            let features = self.peer.call("getEnabledFeatures", json!(["desktop-app", { "list": 1, "dislike": 1 }]))?;
            self.serve::<Lists>(core, &features);
            self.serve::<Rules>(core, &features);
            self.peer.call("finished", json!([]))?;
            Ok(())
        };
        if let Err(e) = first() {
            if !self.peer.is_closed() {
                core.message(&format!("与「{}」同步失败：{e}", self.name));
                self.peer.close(FAILED);
            }
            return;
        }
        self.ready.store(true, Ordering::Release);
        core.synced();
        self.follow(core, tasks);
    }
    pub fn answer_client(&self, core: &Core, tasks: &Sender<Task>, id: &str, name: &str, args: &[Value]) -> Answer {
        let action = args.first().unwrap_or(&Value::Null);
        let done = match name {
            "onListSyncAction" => self.receive::<Lists>(core, action),
            "onDislikeSyncAction" => self.receive::<Rules>(core, action),
            "onFeatureChanged" => {
                let _ = tasks.send(Task::Features { id: id.into(), features: action.clone() });
                return None;
            }
            _ => Err(format!("{name} is not defined").into()),
        };
        Some(done.map(|()| Value::Null).map_err(|e| e.to_string()))
    }
    fn serve<T: Part>(&self, core: &Core, features: &Value) {
        let feature = &features[T::NAME];
        if feature.is_null() {
            return;
        }
        lock(T::slot(self)).ready = false;
        if !feature.is_object() && feature != &Value::Bool(true) {
            return;
        }
        // One device at a time, so that each merge starts from the result of the last.
        let _turn = lock(&core.turn);
        if self.peer.is_closed() {
            return;
        }
        // As in the original, a cancelled part does not stop the other one.
        if let Err(e) = self.first_sync::<T>(core, feature["skipSnapshot"] == true) {
            if !self.peer.is_closed() {
                core.message(&format!("与「{}」同步失败：{e}", self.name));
            }
        }
    }
    fn first_sync<T: Part>(&self, core: &Core, fresh: bool) -> Result<()> {
        let call = |what: &str, args: Value| self.peer.call(&format!("{}_sync_{what}", T::NAME), args);
        let base = if fresh { None } else { core.recall::<T>(&self.id) };
        let before = core.read::<T>()?.seen_by(self.mobile);
        let known = if call("get_md5", json!([]))? == before.hash() {
            before
        } else {
            let mut remote = T::from_remote(&call("get_list_data", json!([]))?);
            let mut mode = None;
            if base.is_none() && !before.nothing() && !remote.nothing() {
                mode = Some(core.ask(&self.name, T::NAME, &|| self.peer.is_closed())?);
                // It may have changed while the user was choosing.
                remote = T::from_remote(&call("get_list_data", json!([]))?);
            }
            let mut merged = T::default();
            core.edit::<T>(Some(&self.name), |local| {
                let seen = local.seen_by(self.mobile);
                merged = match (&base, mode) {
                    (_, Some(mode)) => T::choose(&seen, &remote, mode),
                    (Some(base), _) => T::merge(&seen, &remote, base),
                    // One side is empty.
                    _ => T::choose(&seen, &remote, Mode::MergeLocal),
                };
                Ok(merged.clone().with_hidden(local, self.mobile))
            })?;
            if merged != remote {
                call("set_list_data", json!([merged.to_remote()]))?;
            }
            merged
        };
        // The client may send edits as soon as it has been told.
        self.settle(core, known);
        call("finished", json!([]))?;
        Ok(())
    }

    // ---- This computer is the client ----

    pub fn follow_server(&self, core: &Core, tasks: &Receiver<Task>) {
        while !self.ready.load(Ordering::Acquire) {
            if self.peer.is_closed() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.follow(core, tasks);
    }
    pub fn answer_server(self: &Arc<Self>, core: &Arc<Core>, id: &str, name: &str, args: &[Value]) -> Answer {
        let first = args.first().unwrap_or(&Value::Null);
        let result = match name {
            "getEnabledFeatures" => {
                let supported = args.get(1).unwrap_or(&Value::Null);
                let mut features = serde_json::Map::new();
                for part in ["list", "dislike"] {
                    if supported[part] == 1 {
                        features.insert(part.into(), json!({ "skipSnapshot": false }));
                    }
                }
                Ok(features.into())
            }
            "finished" => {
                self.ready.store(true, Ordering::Release);
                core.synced();
                Ok(Value::Null)
            }
            "onListSyncAction" => self.receive::<Lists>(core, first).map(|()| Value::Null),
            "onDislikeSyncAction" => self.receive::<Rules>(core, first).map(|()| Value::Null),
            _ => match (name.strip_prefix("list_sync_"), name.strip_prefix("dislike_sync_")) {
                (_, Some(what)) => return self.obey::<Rules>(core, id, what, first),
                (Some(what), _) => return self.obey::<Lists>(core, id, what, first),
                _ => Err(format!("{name} is not defined").into()),
            },
        };
        Some(result.map_err(|e: Box<dyn std::error::Error>| e.to_string()))
    }
    fn obey<T: Part>(self: &Arc<Self>, core: &Arc<Core>, id: &str, what: &str, data: &Value) -> Answer {
        let run = || -> Result<Value> {
            Ok(match what {
                "get_md5" | "get_list_data" => {
                    let mut slot = lock(T::slot(self));
                    slot.ready = false;
                    slot.known = core.read::<T>()?.seen_by(false);
                    if what == "get_md5" { slot.known.hash().into() } else { slot.known.to_remote() }
                }
                "set_list_data" => {
                    let mut slot = lock(T::slot(self));
                    let new = T::from_remote(data);
                    core.edit::<T>(Some(&self.name), |local| {
                        let seen = local.seen_by(false);
                        // Edits made while the server was merging are kept and sent afterwards.
                        let merged = if seen == slot.known { new.clone() } else { T::merge(&seen, &new, &slot.known) };
                        Ok(merged.with_hidden(local, false))
                    })?;
                    slot.known = new;
                    Value::Null
                }
                "finished" => {
                    let known = lock(T::slot(self)).known.clone();
                    self.settle(core, known);
                    Value::Null
                }
                other => return Err(format!("{other} is not defined").into()),
            })
        };
        if what == "get_sync_mode" {
            let (session, core, id) = (self.clone(), core.clone(), id.to_owned());
            std::thread::spawn(move || {
                let mode = core.ask(&session.name, T::NAME, &|| session.peer.is_closed()).map(|m| m.name().into()).map_err(|e| e.to_string());
                if let Err(e) = &mode {
                    core.message(e);
                }
                session.peer.answer(&id, mode);
            });
            return None;
        }
        Some(run().map_err(|e| e.to_string()))
    }
}
