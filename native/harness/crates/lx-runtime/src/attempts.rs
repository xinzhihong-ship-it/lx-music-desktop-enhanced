//! Finding the sound of an online song: which custom source, quality and platform are tried, and in
//! which order.
use crate::{
    library::Song,
    lx_source, quality,
    transfer::{self, Place},
    Result,
};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Another custom source.
    Script,
    /// A lower quality.
    Quality,
    /// The same song on another platform.
    Platform,
}
#[derive(Clone, Debug)]
pub struct Plan {
    /// The first changes first. What is missing never changes.
    pub steps: Vec<Step>,
    /// Custom sources to ask, 0 for all.
    pub scripts: usize,
    /// For playing: a file that is less than it was asked for counts as none.
    pub strict: bool,
}
static PLAN: Mutex<Plan> = Mutex::new(Plan { steps: Vec::new(), scripts: 0, strict: false });
static CHOSEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_plan(plan: Plan) {
    *PLAN.lock().unwrap_or_else(|e| e.into_inner()) = plan;
    CHOSEN.store(true, std::sync::atomic::Ordering::Release);
}
fn plan() -> Plan {
    if !CHOSEN.load(std::sync::atomic::Ordering::Acquire) {
        return Plan { steps: vec![Step::Script, Step::Quality, Step::Platform], scripts: 0, strict: false };
    }
    PLAN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pick {
    script: usize,
    quality: usize,
    platform: usize,
}
trait Tries {
    type Found;
    /// Whether a step has this many choices. The first always counts.
    fn has(&mut self, step: Step, index: usize) -> bool;
    fn attempt(&mut self, pick: Pick) -> Option<Self::Found>;
}
fn walk<T: Tries>(steps: &[Step], pick: Pick, tries: &mut T) -> Option<T::Found> {
    let Some((slowest, rest)) = steps.split_last() else {
        return tries.attempt(pick);
    };
    let mut index = 0;
    while index == 0 || tries.has(*slowest, index) {
        let mut pick = pick;
        *match slowest {
            Step::Script => &mut pick.script,
            Step::Quality => &mut pick.quality,
            Step::Platform => &mut pick.platform,
        } = index;
        if let Some(found) = walk(rest, pick, tries) {
            return Some(found);
        }
        index += 1;
    }
    None
}

struct Search<'a> {
    song: &'a Song,
    wanted: &'a str,
    scripts: Vec<PathBuf>,
    /// Those that did not answer in time. Another question would only take as long again.
    silent: Vec<PathBuf>,
    levels: usize,
    /// Whether the quality may go down.
    lower: bool,
    /// The song itself, then the same one elsewhere once that was asked for.
    songs: Vec<(Option<Song>, Value)>,
    looked: bool,
    end: Instant,
    error: Option<Box<dyn std::error::Error>>,
    strict: bool,
}
impl Search<'_> {
    /// The place, unless its file is known to be less than `asked`.
    fn judged(&mut self, place: Place, asked: &str) -> Option<Place> {
        let seconds = crate::catalog::seconds(&self.song.length);
        // Whoever cannot be asked now gets to try.
        let got = Some(&place.url).filter(|_| self.strict).and_then(|url| quality::probe(url).ok()).map(|spec| spec.against(asked, seconds));
        let Some((level, true)) = got else { return Some(place) };
        let level = level.map(quality::label).unwrap_or("更低的音质");
        self.error = Some(format!("{BELOW}：要的是{}，给的是{level}", quality::label(asked)).into());
        None
    }
    fn public(&mut self, platform: usize) -> Option<Place> {
        let (other, info) = &self.songs[platform];
        let found = match info["source"].as_str() {
            Some("wy") => transfer::netease_public(info).map(Place::from),
            Some("git") => crate::song_index::place(info).map(|(url, quality)| Place { url, quality: quality.into(), ..Default::default() }),
            Some("qs") => crate::soda::place(info, self.wanted),
            _ => return None,
        };
        match found {
            Ok(place) => Some(Place { other: other.clone(), ..place }),
            Err(e) => {
                if platform == 0 && self.error.is_none() {
                    self.error = Some(e);
                }
                None
            }
        }
    }
}
impl Tries for Search<'_> {
    type Found = Place;
    fn has(&mut self, step: Step, index: usize) -> bool {
        if Instant::now() > self.end {
            return false;
        }
        match step {
            Step::Script => index < self.scripts.len(),
            // The last one is what a platform gives out by itself.
            Step::Quality => index <= self.levels,
            Step::Platform => {
                if !std::mem::replace(&mut self.looked, true) {
                    let own = self.songs[0].1["source"].clone();
                    let others: Vec<String> = transfer::platforms().into_iter().filter(|p| own != p.as_str() && p != "bili" && (public(p) || lx_source::covers(p))).collect();
                    let found = crate::catalog::same_songs(self.song, &others);
                    self.songs.extend(found.into_iter().filter_map(|s| Some((Some(s.clone()), s.info().ok()?))));
                }
                index < self.songs.len()
            }
        }
    }
    fn attempt(&mut self, pick: Pick) -> Option<Place> {
        if self.lower && pick.quality == self.levels {
            // Whatever that is, going down was allowed.
            return (pick.script == 0).then(|| self.public(pick.platform)).flatten();
        }
        let path = self.scripts.get(pick.script).filter(|p| !self.silent.contains(p))?;
        let (other, info) = self.songs.get(pick.platform)?;
        let source = info["source"].as_str().unwrap_or_default();
        match lx_source::link(path, source, info, self.wanted, self.lower.then_some(pick.quality)) {
            Ok(Some(found)) => {
                let place = Place { url: found.url, quality: found.quality.clone(), other: other.clone(), ..Default::default() };
                self.judged(place, &found.quality)
            }
            Ok(None) => None,
            Err(e) => {
                if lx_source::was_silent(&e.to_string()) {
                    self.silent.push(path.clone());
                }
                // A failure says more than "does not have this platform".
                if pick.platform == 0 && (self.error.is_none() || !e.to_string().contains("不支持")) {
                    self.error = Some(e);
                }
                None
            }
        }
    }
}

/// Platforms that give out songs without a custom source.
fn public(source: &str) -> bool {
    matches!(source, "wy" | "git" | "qs")
}

/// What an error begins with when there was a file, but not one of the chosen quality.
pub const BELOW: &str = "实际音质低于所选音质";

/// Blocks. `wanted`: the best quality to ask for. `other`: whether another platform may help out.
/// `playing`: whether the choice about lower quality counts.
pub(crate) fn find(song: &Song, wanted: &str, other: bool, playing: bool) -> Result<Place> {
    let plan = plan();
    let info = song.info()?;
    let source = info["source"].as_str().unwrap_or_default().to_owned();
    let mut refused = None;
    match crate::bus::place(song, wanted, playing) {
        Some(Ok(place)) => return Ok(place),
        // Only its own plugin knows what is wrong with a song of such a platform.
        Some(Err(e)) if crate::bus::platform(&source).is_some() => refused = Some(e),
        _ => {}
    }
    let mut steps = plan.steps;
    steps.retain(|s| other || *s != Step::Platform);
    let mut scripts = lx_source::in_order();
    if plan.scripts > 0 {
        // Those that do not have the platform do not count.
        let (own, rest): (Vec<_>, Vec<_>) = scripts.into_iter().partition(|p| lx_source::has_platform(p, &source));
        scripts = own.into_iter().take(plan.scripts).chain(rest.into_iter().filter(|_| steps.contains(&Step::Platform)).take(plan.scripts)).collect();
    }
    let lower = steps.contains(&Step::Quality);
    let mut search = Search {
        song,
        wanted,
        scripts,
        silent: Vec::new(),
        levels: lx_source::levels(wanted),
        lower,
        songs: vec![(None, info)],
        looked: false,
        end: Instant::now() + Duration::from_secs(60),
        error: None,
        // Without another way to go there is nothing to be strict for.
        strict: playing && plan.strict && !steps.is_empty(),
    };
    if let Some(place) = walk(&steps, Pick::default(), &mut search) {
        return Ok(place);
    }
    // Sources that took all the time must not cost what is there without them.
    if !lower || Instant::now() > search.end {
        for i in 0..search.songs.len() {
            if let Some(place) = search.public(i).and_then(|p| search.judged(p, wanted)) {
                return Ok(place);
            }
        }
    }
    let none = || format!("{}的歌曲需要启用支持该平台的自定义音源（.js）", crate::catalog::platform_label(&source)).into();
    if let Some(e) = refused {
        return Err(e);
    }
    Err(search.error.filter(|_| public(&source) || lx_source::covers(&source)).unwrap_or_else(none))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Step::*;

    /// Two sources, two qualities, three platforms; remembers what was tried.
    struct Fake(Vec<(usize, usize, usize)>, Option<Pick>);
    impl Tries for Fake {
        type Found = Pick;
        fn has(&mut self, step: Step, index: usize) -> bool {
            index < match step { Script => 2, Quality => 2, Platform => 3 }
        }
        fn attempt(&mut self, pick: Pick) -> Option<Pick> {
            self.0.push((pick.script, pick.quality, pick.platform));
            (Some(pick) == self.1).then_some(pick)
        }
    }
    fn order(steps: &[Step]) -> Vec<(usize, usize, usize)> {
        let mut fake = Fake(vec![], None);
        assert!(walk(steps, Pick::default(), &mut fake).is_none());
        fake.0
    }
    #[test]
    fn the_first_step_changes_first() {
        assert_eq!(order(&[]), [(0, 0, 0)]);
        assert_eq!(order(&[Script, Quality]), [(0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 0)]);
        assert_eq!(order(&[Quality, Script]), [(0, 0, 0), (0, 1, 0), (1, 0, 0), (1, 1, 0)]);
        assert_eq!(order(&[Script, Quality, Platform])[3..6], [(1, 1, 0), (0, 0, 1), (1, 0, 1)]);
        assert_eq!(order(&[Script, Quality, Platform]).len(), 12);
        let wanted = Pick { script: 1, quality: 0, platform: 1 };
        let mut fake = Fake(vec![], Some(wanted));
        assert_eq!(walk(&[Script, Platform, Quality], Pick::default(), &mut fake), Some(wanted));
        assert_eq!(fake.0.len(), 4);
    }
}
