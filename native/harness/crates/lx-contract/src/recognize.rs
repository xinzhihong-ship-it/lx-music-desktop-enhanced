//! Song recognition data shared by every shell.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecognizedDto {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
    /// Shazam page, when there is one.
    pub url: String,
    pub provider: String,
    pub provider_label: String,
    /// Unix milliseconds.
    pub time: u64,
    pub uncertain: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EngineReportDto {
    pub name: String,
    pub matched: bool,
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecognitionDto {
    /// False when the plugin is disabled in the plugin center.
    pub enabled: bool,
    /// idle, listening, identifying, matched, uncertain, not-found or failed
    pub stage: String,
    pub progress: f32,
    /// How long it listens.
    #[serde(default)]
    pub seconds: u8,
    pub message: String,
    pub result: Option<RecognizedDto>,
    pub alternatives: Vec<RecognizedDto>,
    pub reports: Vec<EngineReportDto>,
    pub history: Vec<RecognizedDto>,
    pub acr_enabled: bool,
    pub acr_host: String,
    pub acr_key: String,
    /// The secret itself never leaves the runtime.
    pub acr_secret_set: bool,
}
impl RecognitionDto {
    pub fn busy(&self) -> bool {
        matches!(self.stage.as_str(), "listening" | "identifying")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum RecognizeAction {
    /// `mic` listens to the microphone, otherwise to what the computer plays.
    Start {
        #[serde(default)]
        mic: bool,
    },
    Stop,
    /// Pick one of the candidates as the right song.
    Confirm { id: String },
    /// Search every enabled platform for a recognized song.
    Search { id: String },
    Forget { id: String },
    ClearHistory,
    /// Leaving out `secret` keeps the stored one.
    Acrcloud {
        enabled: bool,
        host: String,
        key: String,
        #[serde(default)]
        secret: Option<String>,
    },
}
