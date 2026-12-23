//! Sound effects of the original player: ten band equalizer, pitch, rooms and the voice that
//! circles around the listener. They run in this order in blocks on the way to the output.
mod fft;
mod meter;
mod pitch;
mod room;
mod stage;

pub use meter::{bars, BARS};
pub use room::{room_of, Room, ROOMS};
use room::Impulse;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};

/// Frames handled at once.
pub(crate) const BLOCK: usize = 512;
pub const BANDS: [f32; 10] = [31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.];
/// Largest gain of a band in decibels, up and down.
pub const REACH: f32 = 15.;

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub bands: [f32; 10],
}
/// Curves of the original player.
pub const PRESETS: [Preset; 10] = [
    Preset { id: "flat", name: "原声", bands: [0.; 10] },
    Preset { id: "pop", name: "流行", bands: [6., 5., -3., -2., 5., 4., -4., -3., 6., 4.] },
    Preset { id: "dance", name: "舞曲", bands: [4., 3., -4., -6., 0., 0., 3., 4., 4., 5.] },
    Preset { id: "rock", name: "摇滚", bands: [7., 6., 2., 1., -3., -4., 2., 1., 4., 5.] },
    Preset { id: "classical", name: "古典", bands: [6., 7., 1., 2., -1., 1., -4., -6., -7., -8.] },
    Preset { id: "vocal", name: "人声", bands: [-5., -6., -4., -3., 3., 4., 5., 4., -3., -3.] },
    Preset { id: "slow", name: "慢歌", bands: [5., 4., 2., 0., -2., 0., 3., 6., 7., 8.] },
    Preset { id: "electronic", name: "电子乐", bands: [6., 5., 0., -5., -4., 0., 6., 8., 8., 7.] },
    Preset { id: "subwoofer", name: "重低音", bands: [8., 7., 5., 4., 0., 0., 0., 0., 0., 0.] },
    Preset { id: "soft", name: "柔和", bands: [-5., -5., -4., -4., 3., 2., 4., 4., 0., 0.] },
];

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Gain of the bands in decibels.
    pub bands: [f32; 10],
    /// Index in `ROOMS`, loudness of the song and of the room.
    pub room: Option<(usize, f32, f32)>,
    /// Radius of the circle and seconds per turn.
    pub circle: Option<(f32, f32)>,
    /// Factor of all frequencies.
    pub pitch: f32,
    /// Whether MPV keeps the pitch when the song is played faster or slower.
    pub keep: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self { bands: [0.; 10], room: None, circle: None, pitch: 1., keep: true }
    }
}
impl Config {
    /// The equalizer as audio filter of MPV. The other effects have no counterpart there.
    pub fn mpv(&self) -> String {
        let bands: Vec<String> = BANDS
            .iter()
            .zip(self.bands)
            .filter(|(_, gain)| *gain != 0.)
            .map(|(hz, gain)| format!("equalizer=f={hz}:t=q:w=1.4:g={gain}"))
            .collect();
        if bands.is_empty() {
            String::new()
        } else {
            format!("lavfi=[{}]", bands.join(","))
        }
    }
}

#[derive(Default)]
struct Shared {
    /// Counts changes of `config` and `rooms`.
    version: AtomicU64,
    config: Mutex<Config>,
    /// Rooms made ready in the background, newest first.
    rooms: Mutex<Vec<Arc<Impulse>>>,
    /// Sample rate of the song that began last.
    rate: Mutex<u32>,
}

/// The settings as shared with the songs that are playing.
#[derive(Clone, Default)]
pub struct Sound(Arc<Shared>);

impl Sound {
    pub fn set(&self, config: Config) {
        *self.0.config.lock().unwrap() = config;
        self.0.version.fetch_add(1, Ordering::Release);
        self.prepare();
    }
    pub fn config(&self) -> Config {
        self.0.config.lock().unwrap().clone()
    }
    /// Rendered with the effects; follows later changes of the settings.
    pub(crate) fn apply<S: rodio::Source>(&self, input: S) -> stage::Stage<S> {
        *self.0.rate.lock().unwrap() = input.sample_rate();
        self.prepare();
        stage::Stage::new(input, self.clone())
    }

    /// Loads the wanted room on a thread of its own, since that takes too long for the output.
    fn prepare(&self) {
        let rate = *self.0.rate.lock().unwrap();
        let Some((room, ..)) = self.config().room else {
            self.0.rooms.lock().unwrap().clear();
            return;
        };
        if rate == 0 || self.room(room, rate).is_some() {
            return;
        }
        let sound = self.clone();
        let _ = std::thread::Builder::new().name("lx-room".into()).spawn(move || {
            let Ok(impulse) = Impulse::load(room, rate) else { return };
            let mut rooms = sound.0.rooms.lock().unwrap();
            rooms.insert(0, Arc::new(impulse));
            rooms.truncate(2);
            drop(rooms);
            sound.0.version.fetch_add(1, Ordering::Release);
        });
    }
    fn room(&self, room: usize, rate: u32) -> Option<Arc<Impulse>> {
        self.0.rooms.lock().unwrap().iter().find(|r| r.room == room && r.rate == rate).cloned()
    }
}
