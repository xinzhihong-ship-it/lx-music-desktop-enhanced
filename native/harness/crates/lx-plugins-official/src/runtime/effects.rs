//! Official plugin `dsp.vst3-bridge`: keeps the rack in step with the plugin switch and the player.
use super::PlayerCmd;
use lx_contract::{EffectAction, EffectPluginDto, EffectSlotDto, EffectsDto, PluginGate};
use lx_runtime::vst3::{Action, Found, Rack, BUFFERS};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{mpsc::Sender, Arc},
};

pub(super) const ID: &str = "dsp.vst3-bridge";

type Listing = (Arc<Vec<Found>>, Arc<Vec<EffectPluginDto>>);

#[derive(Default)]
pub(super) struct Effects {
    rack: Option<Rack>,
    routed: bool,
    /// Converted plugin list, reused until the scanner publishes another one.
    listing: RefCell<Option<Listing>>,
}

impl Effects {
    pub fn poll(&mut self, gate: &dyn PluginGate, folder: Option<PathBuf>, player: &Sender<PlayerCmd>) {
        if gate.is_plugin_enabled(ID) {
            if self.rack.is_none() {
                self.rack = folder.map(Rack::open);
            }
        } else if let Some(rack) = self.rack.take() {
            let _ = player.send(PlayerCmd::Effects(None));
            self.routed = false;
            // Saving plugin state may take a moment.
            std::thread::spawn(move || rack.close());
        }
        let wanted = self.rack.as_ref().filter(|r| r.wanted());
        if wanted.is_some() != self.routed {
            self.routed = wanted.is_some();
            let _ = player.send(PlayerCmd::Effects(wanted.cloned()));
        }
    }

    /// The plugins that were found, and how much is played ahead.
    pub fn found(&self) -> (Arc<Vec<Found>>, usize) {
        self.rack.as_ref().map(|r| r.view()).map_or_else(Default::default, |v| (v.plugins, v.buffer))
    }

    pub fn close(&mut self) {
        if let Some(rack) = self.rack.take() {
            rack.close();
        }
    }

    pub fn apply(&self, action: &EffectAction) -> Result<String, String> {
        let rack = self.rack.as_ref().ok_or("VST3 插件已停用，请在插件中心启用")?;
        let action = match action.clone() {
            EffectAction::Scan { full } => Action::Scan { full },
            EffectAction::Add { path } => Action::Add(path),
            EffectAction::Remove { id } => Action::Remove(id),
            EffectAction::Enable { id, enabled } => Action::Enable(id, enabled),
            EffectAction::Move { id, delta } => Action::Move(id, delta),
            EffectAction::Editor { id, open } => Action::Editor(id, open),
            EffectAction::AddFolder { path } => Action::AddFolder(path),
            EffectAction::RemoveFolder { path } => Action::RemoveFolder(path),
            EffectAction::Buffer { frames } => Action::Buffer(frames),
        };
        rack.apply(action).map_err(|e| e.to_string())
    }

    pub fn dto(&self, gate: &dyn PluginGate) -> EffectsDto {
        let Some(rack) = &self.rack else {
            return EffectsDto::default();
        };
        let view = rack.view();
        let ms = |samples: usize| samples as f32 * 1000. / view.rate.max(1) as f32;
        let mut listing = self.listing.borrow_mut();
        if !listing.as_ref().is_some_and(|(from, _)| Arc::ptr_eq(from, &view.plugins)) {
            let list = view
                .plugins
                .iter()
                .map(|p| EffectPluginDto {
                    path: p.path.clone(),
                    name: p.name.clone(),
                    vendor: p.vendor.clone(),
                    category: p.category.clone(),
                    error: p.error.clone(),
                })
                .collect();
            *listing = Some((view.plugins.clone(), Arc::new(list)));
        }
        EffectsDto {
            enabled: true,
            supported: gate.active_in_group("audio-engine").as_deref() == Some("audio.rust-native"),
            active: view.active,
            loading: view.loading,
            scanning: view.scanning,
            error: view.error,
            sample_rate: view.rate,
            latency_ms: ms(view.latency),
            buffer: view.buffer,
            buffer_options: BUFFERS.to_vec(),
            folders: view.folders,
            slots: view
                .slots
                .into_iter()
                .map(|s| EffectSlotDto {
                    latency_ms: if s.enabled { ms(s.latency) } else { 0. },
                    id: s.id,
                    path: s.path,
                    name: s.name,
                    vendor: s.vendor,
                    enabled: s.enabled,
                })
                .collect(),
            plugins: listing.as_ref().map(|(_, list)| list.clone()).unwrap_or_default(),
        }
    }
}
