//! Sound effects: equalizer, rooms, surround and pitch.
use crate::memo::Shared;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CurveDto {
    pub id: String,
    pub name: String,
    /// Gain of the ten bands in decibels.
    pub bands: [i8; 10],
    /// Saved by the user.
    pub own: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomDto {
    pub id: String,
    pub name: String,
    /// The recording it uses.
    pub room: String,
    /// Loudness of the song and of the room in percent.
    pub dry: u16,
    pub wet: u16,
    pub own: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SoundDto {
    /// What the current engine can do: `all`, `equalizer` or `none`.
    pub engine: String,
    pub equalizer: EqualizerDto,
    pub rooms: RoomsDto,
    pub surround: SurroundDto,
    pub pitch: PitchDto,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EqualizerDto {
    pub enabled: bool,
    /// Middle of the bands in hertz.
    pub hz: [u16; 10],
    pub bands: [i8; 10],
    /// Curve with exactly these bands, if there is one.
    pub curve: String,
    pub curves: Shared<CurveDto>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoomsDto {
    pub enabled: bool,
    /// Chosen entry of `list`, empty for none.
    pub active: String,
    pub dry: u16,
    pub wet: u16,
    /// The levels differ from those of the chosen entry.
    pub changed: bool,
    pub list: Shared<RoomDto>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SurroundDto {
    pub enabled: bool,
    pub on: bool,
    /// 1 to 30, in tenths of a metre.
    pub distance: u8,
    /// Seconds for one turn, 1 to 36.
    pub turn: u8,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PitchDto {
    pub enabled: bool,
    /// 50 to 150.
    pub percent: u16,
    /// Playing faster or slower does not move the pitch.
    pub keep: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SoundAction {
    /// Gain of one band, −15 to 15 dB.
    Band { index: usize, gain: i8 },
    Bands { bands: [i8; 10] },
    /// Use a curve by its id or name.
    Curve { id: String },
    SaveCurve { name: String },
    RemoveCurve { id: String },
    /// Use a room by its id or name, or none with an empty id.
    Room { id: String },
    /// Loudness in percent, 0 to 500.
    Levels { dry: Option<u16>, wet: Option<u16> },
    SaveRoom { name: String },
    RemoveRoom { id: String },
    Surround { on: Option<bool>, distance: Option<u8>, turn: Option<u8> },
    Pitch { percent: Option<u16>, keep: Option<bool> },
    /// Everything back to the plain sound. Saved curves and rooms stay.
    Reset,
}
