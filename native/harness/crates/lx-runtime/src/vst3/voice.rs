//! Takes the voice out of a song with any VST3 plugin that can tell it from the band.
//!
//! Such plugins come in two kinds: some leave the band, others the voice. Whichever it is, the other half is what is
//! missing from the song, once both are laid over each other. That needs the delay of the plugin to the sample.
use super::{host, source, Found, Host, Outcome, Processor, Rack};
use crate::Result;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicI64, AtomicU32, AtomicU8, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// What comes out of the plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gives {
    Band,
    Voice,
}

/// The song as it went into the plugin, for as long as the plugin may hold it back.
#[derive(Default)]
struct Past(VecDeque<(f32, f32)>);
impl Past {
    const LONGEST: usize = 1 << 18;
    /// The new block, and then what was `late` samples before each of its samples.
    fn pass(&mut self, pcm: &[f32], late: usize) -> impl Iterator<Item = (f32, f32)> + '_ {
        let n = pcm.len() / 2;
        self.0.extend((0..n).map(|i| (pcm[i], pcm[n + i])));
        let over = self.0.len().saturating_sub(Self::LONGEST);
        self.0.drain(..over);
        let end = self.0.len();
        (0..n).map(move |i| (end - n + i).checked_sub(late).map_or((0., 0.), |at| self.0[at]))
    }
}

struct Inner {
    rack: Rack,
    /// 0 until it is known.
    gives: AtomicU8,
    /// How much later than it says the plugin is, in nanoseconds.
    extra: AtomicI64,
    past: Mutex<Past>,
    /// Part of the time that the plugin needs, in thousandths.
    load: AtomicU32,
}
/// Cheap to clone.
#[derive(Clone)]
pub struct Remover(Arc<Inner>);

impl Remover {
    pub fn open(folder: PathBuf) -> Self {
        Self(Arc::new(Inner {
            rack: Rack::single(folder),
            gives: AtomicU8::new(0),
            extra: AtomicI64::new(0),
            past: Mutex::default(),
            load: AtomicU32::new(0),
        }))
    }
    pub fn rack(&self) -> &Rack {
        &self.0.rack
    }
    pub fn choose(&self, plugin: Option<&Found>) -> Result<()> {
        self.know(None, 0.);
        self.0.load.store(0, Ordering::Relaxed);
        self.0.rack.choose(plugin)
    }
    /// Loads the plugin, or lets go of it.
    pub fn switch(&self, on: bool) {
        self.0.rack.switch(on);
    }
    pub fn buffer(&self, frames: usize) {
        self.0.rack.buffer(frames);
    }
    /// It and its knobs, once they are set.
    pub fn plugin(&self) -> Option<(String, Option<Value>)> {
        self.0.rack.copy()
    }
    /// The song is heard as it is until it is known which half the plugin gives.
    pub fn know(&self, gives: Option<Gives>, extra: f64) {
        self.0.extra.store((extra * 1e9) as i64, Ordering::Relaxed);
        self.0.gives.store(match gives { None => 0, Some(Gives::Band) => 1, Some(Gives::Voice) => 2 }, Ordering::Relaxed);
    }
    pub fn known(&self) -> Option<Gives> {
        match self.0.gives.load(Ordering::Relaxed) {
            1 => Some(Gives::Band),
            2 => Some(Gives::Voice),
            _ => None,
        }
    }
    /// How much of the time the plugin needs to keep up with the song, in percent.
    pub fn load(&self) -> u32 {
        self.0.load.load(Ordering::Relaxed) / 10
    }
    pub(crate) fn processor(&self) -> Arc<dyn Processor> {
        self.0.clone()
    }
}

impl Processor for Inner {
    fn prepare(&self, rate: u32) {
        self.past.lock().unwrap().0.clear();
        self.rack.0.prepare(rate);
    }
    fn process(&self, rate: u32, pcm: &mut [f32], slack: Duration) -> Outcome {
        let gives = self.gives.load(Ordering::Relaxed);
        if gives == 0 {
            return Outcome::Dry;
        }
        let (dry, began) = (pcm.to_vec(), Instant::now());
        let Outcome::Wet(latency) = self.rack.0.process(rate, pcm, slack) else {
            self.past.lock().unwrap().0.clear();
            return Outcome::Dry;
        };
        let n = pcm.len() / 2;
        let need = began.elapsed().as_secs_f32() * rate as f32 / n as f32 * 1000.;
        let load = self.load.load(Ordering::Relaxed) as f32;
        self.load.store((load + (need - load) * 0.02).min(1e6) as u32 + (need > load) as u32, Ordering::Relaxed);
        let late = latency.saturating_add_signed((self.extra.load(Ordering::Relaxed) as f64 * rate as f64 / 1e9).round() as isize);
        // The band is heard as the plugin gives it, with everything the user set there. Of a voice it is what is left.
        for (i, (l, r)) in self.past.lock().unwrap().pass(&dry, late).enumerate() {
            if gives == 2 {
                (pcm[i], pcm[n + i]) = (l - pcm[i], r - pcm[n + i]);
            }
        }
        Outcome::Wet(late)
    }
    fn reset(&self) {
        self.past.lock().unwrap().0.clear();
        self.rack.0.reset();
    }
    fn buffer_frames(&self) -> usize {
        self.rack.0.buffer_frames()
    }
}

/// The plugin in a helper of its own, to go through a song as fast as it can.
pub(crate) struct Splitter {
    host: Host,
    block: Vec<(f32, f32)>,
    fed: VecDeque<(i64, f32, f32)>,
    skip: usize,
    latency: usize,
}
impl Splitter {
    /// `extra` samples more than the plugin says it is late.
    pub fn start(path: &str, state: Option<Value>, rate: u32, extra: isize) -> Result<Self> {
        let mut host = Host::start(&host::executable()?)?;
        host.calm();
        let spec = json!({"id": "voice", "path": path, "sample_rate": rate, "block_size": source::BLOCK, "state": state});
        let reply = host.request(&json!({"command": "load_chain", "plugins": [spec]}))??;
        let latency = reply["latency_samples"].as_u64().unwrap_or(0) as usize;
        Ok(Self { host, block: Vec::with_capacity(source::BLOCK), fed: VecDeque::new(), skip: latency.saturating_add_signed(extra), latency })
    }
    /// One sample of the song and its place in it, -1 for nothing. `out` gets places with the song and what the plugin made of it.
    pub fn feed(&mut self, at: i64, l: f32, r: f32, out: &mut dyn FnMut(i64, [f32; 4])) -> Result<()> {
        self.fed.push_back((at, l, r));
        self.block.push((l, r));
        if self.block.len() < source::BLOCK {
            return Ok(());
        }
        let mut pcm: Vec<f32> = self.block.iter().map(|v| v.0).chain(self.block.iter().map(|v| v.1)).collect();
        self.block.clear();
        // Some look at several seconds at once.
        let latency = self.host.process(&mut pcm, Duration::from_secs(20))?;
        self.skip += latency.saturating_sub(self.latency);
        self.latency = latency;
        let (left, right) = pcm.split_at(source::BLOCK);
        for (l, r) in left.iter().zip(right) {
            if self.skip > 0 {
                self.skip -= 1;
                continue;
            }
            match self.fed.pop_front() {
                Some((at, a, b)) if at >= 0 => out(at, [a, b, *l, *r]),
                _ => {}
            }
        }
        Ok(())
    }
    /// What the plugin still holds.
    pub fn end(&mut self, out: &mut dyn FnMut(i64, [f32; 4])) -> Result<()> {
        while self.fed.iter().any(|v| v.0 >= 0) {
            for _ in 0..source::BLOCK {
                self.feed(-1, 0., 0., out)?;
            }
        }
        Ok(())
    }
}

/// The switches that silence the voice, for a plugin that was never opened before, so that nobody has to look for them.
pub(super) fn knobs(list: &Value) -> Vec<(u64, f64)> {
    let all: Vec<(String, u64, bool)> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["is_read_only"] != true && p["is_bypass"] != true)
        .filter_map(|p| Some((p["name"].as_str()?.to_lowercase(), p["id"].as_u64()?, p["step_count"] == 1)))
        .collect();
    let voice = |name: &str| ["voice", "vocal", "vox", "人声"].iter().any(|w| name.contains(w));
    let named = |name: &str, words: &[&str]| words.iter().any(|w| name.contains(w));
    let mutes: Vec<_> = all.iter().filter(|(n, _, switch)| *switch && voice(n) && named(n, &["mute", "静音"])).map(|p| (p.1, 1.)).collect();
    if !mutes.is_empty() {
        return mutes;
    }
    // How loud each part of the song is: only where the others can be set too, else it is the level of everything.
    let parts = all.iter().any(|(n, ..)| named(n, &["drum", "bass", "instrument", "music", "other", "ambien", "band", "backing", "accomp", "伴奏"]));
    let levels = all.iter().filter(|(n, _, switch)| {
        !*switch && voice(n) && !named(n, &["solo", "mute", "pan", "width", "sens", "attack", "release", "freq", "thresh", "reduc"])
            && (n.split_whitespace().count() == 1 || named(n, &["gain", "level", "volume", "amount", "mix"]))
    });
    if parts { levels.map(|p| (p.1, 0.)).collect() } else { vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_switches_for_the_voice() {
        let list = |all: &[(&str, u64)]| Value::Array(all.iter().enumerate().map(|(i, (n, steps))| json!({"id": i, "name": n, "step_count": steps})).collect());
        assert_eq!(knobs(&list(&[("Ambience Gain", 0), ("Ambience Mute", 1), ("Voice Gain", 0), ("Voice Solo", 1), ("Voice Mute", 1), ("Voice Reverb Mute", 1)])), [(4, 1.), (5, 1.)]);
        assert_eq!(knobs(&list(&[("Vocals Level", 0), ("Vocals Sensitivity", 0), ("Drums Level", 0), ("Vocals Solo", 1)])), [(0, 0.)]);
        assert_eq!(knobs(&list(&[("Vocals", 0), ("Bass", 0), ("Other", 0)])), [(0, 0.)]);
        // The only knob of something that cleans voices.
        assert_eq!(knobs(&list(&[("Voice Level", 0), ("Threshold", 0)])), []);
        assert_eq!(knobs(&Value::Null), []);
    }

    #[test]
    fn the_song_is_kept_as_long_as_the_plugin_holds_it() {
        let mut past = Past::default();
        let block = |from: usize| -> Vec<f32> { (from..from + 4).map(|i| i as f32).chain((from..from + 4).map(|i| -(i as f32))).collect() };
        assert_eq!(past.pass(&block(1), 2).map(|v| v.0).collect::<Vec<_>>(), [0., 0., 1., 2.]);
        assert_eq!(past.pass(&block(5), 2).map(|v| v.1).collect::<Vec<_>>(), [-3., -4., -5., -6.]);
        assert_eq!(past.pass(&block(9), 0).map(|v| v.0).collect::<Vec<_>>(), [9., 10., 11., 12.]);
        assert_eq!(past.pass(&block(13), 99).map(|v| v.0).sum::<f32>(), 0.);
    }
}
