//! Real cross-platform Rust runtime engines backing LX Harness official plugins.
//!
//! Ported from our verified 12/13 native desktop engines:
//! - Audio decoding, output devices, speed, modes (`player`)
//! - Sound effects: ten band equalizer, pitch, rooms, surround (`sound`)
//! - Native SQLite library & read-only legacy `lx.data.db` (`store`, `library`)
//! - Tags, embedded covers, synced/word-by-word lyrics & LRC export (`media`, `synced`)
//! - Public online search, 16 charts, playlists & related songs (`catalog`, `online`, `net`)
//! - LXMC / JSON playlist backup & WebDAV sync (`backup`)
//! - Folia Link local RPC bridge (`bridge`)
//! - Playing while a song arrives (`transfer`), the download list (`download`), other formats (`convert`)

pub mod account;
pub mod attempts;
pub mod awake;
pub mod chinese;
pub mod backup;
pub mod mirror;
pub mod update;
pub mod bili;
pub mod bridge;
pub mod bus;
pub mod browser;
pub mod dav;
pub mod catalog;
pub mod comments;
pub mod convert;
pub mod covers;
pub use convert::quiet as quiet_thread;
mod defrag;
pub mod dislike;
pub mod sound;
pub mod download;
pub mod folia;
pub mod kept;
pub mod key;
pub mod library;
pub mod limits;
pub mod lists;
pub mod lx_source;
pub mod lyrics;
pub mod media;
pub mod missing;
pub mod mpv;
pub mod program;
pub mod foreign;
#[cfg(any(target_os = "ios", test))]
pub mod inline_video;
pub mod net;
pub mod online;
pub mod player;
pub mod pulse;
pub mod process;
pub mod qr;
pub mod quality;
pub mod recognize;
pub mod record;
pub mod secret;
pub mod original;
pub mod scripts;
pub mod sing;
#[cfg(any(test, not(any(windows, target_os = "macos"))))]
mod tee;
pub mod voice;
pub mod soda;
pub mod song_index;
pub mod market;
mod zip;
pub mod store;
pub mod sync;
pub mod synced;
pub mod transfer;
pub mod film;
pub mod fonts;
pub mod video;
pub mod vst3;

pub use image;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
