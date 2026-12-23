//! VST3 rack data shared by every shell.
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EffectSlotDto {
    pub id: String,
    pub path: String,
    pub name: String,
    pub vendor: String,
    pub enabled: bool,
    pub latency_ms: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EffectPluginDto {
    pub path: String,
    pub name: String,
    pub vendor: String,
    pub category: String,
    /// Why the plugin cannot be used. Empty when it can.
    #[serde(default)]
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EffectsDto {
    /// False when the plugin is disabled in the plugin center.
    pub enabled: bool,
    /// The active engine can route audio through the rack.
    pub supported: bool,
    pub active: bool,
    pub loading: bool,
    pub scanning: Option<String>,
    pub error: Option<String>,
    pub sample_rate: u32,
    pub latency_ms: f32,
    pub buffer: usize,
    pub buffer_options: Vec<usize>,
    pub folders: Vec<String>,
    pub slots: Vec<EffectSlotDto>,
    pub plugins: Arc<Vec<EffectPluginDto>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum EffectAction {
    /// `full` probes unchanged plugins again.
    Scan {
        #[serde(default)]
        full: bool,
    },
    Add { path: String },
    Remove { id: String },
    Enable { id: String, enabled: bool },
    Move { id: String, delta: i32 },
    Editor { id: String, open: bool },
    AddFolder { path: String },
    RemoveFolder { path: String },
    Buffer { frames: usize },
}
