//! Song recognition from system audio or the microphone.
pub(crate) mod capture;
mod engines;
#[cfg(windows)]
mod own;
mod signature;
#[cfg(target_os = "macos")]
mod tap;

use crate::{secret, Result};
pub(crate) use capture::{once, title};
pub use capture::{choose_microphone, find_microphones, level, microphones, want_microphones, Ear, Input, Microphones};
#[cfg(target_os = "macos")]
pub use tap::serve as listen;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex, MutexGuard,
    },
    time::Duration,
};

const MAX_HISTORY: usize = 50;
const MAX_ALTERNATIVES: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Match {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub url: String,
    pub provider: String,
    /// Provider and its track id, such as `wy:123`.
    pub track: String,
    pub time: u64,
    /// Only regional services matched, or the user has not picked a candidate yet.
    #[serde(default)]
    pub uncertain: bool,
}
impl Match {
    fn new(provider: &str, track: &str, time: u64) -> Self {
        Self {
            id: format!("{provider}:{track}:{time}"),
            provider: provider.into(),
            track: format!("{provider}:{track}"),
            time,
            ..Self::default()
        }
    }
    fn titled(mut self, title: String) -> Self {
        self.title = title;
        self
    }
}

#[derive(Clone, Default)]
pub struct Acrcloud {
    pub enabled: bool,
    pub host: String,
    pub key: String,
    pub secret: String,
}
impl Acrcloud {
    fn ready(&self) -> bool {
        self.enabled && [&self.host, &self.key, &self.secret].iter().all(|v| !v.is_empty())
    }
}

/// What the player is playing. It settles covers and live versions that sound alike.
#[derive(Clone, Default)]
pub struct Hint {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Idle,
    Listening(f32),
    Identifying,
    Matched,
    Uncertain,
    NotFound,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub engine: &'static str,
    pub matched: bool,
    pub error: Option<String>,
}

#[derive(Clone, Default)]
pub struct View {
    pub stage: Stage,
    pub result: Option<Match>,
    pub alternatives: Vec<Match>,
    pub reports: Vec<Report>,
    pub history: Vec<Match>,
    pub acrcloud: Acrcloud,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    history: Vec<Match>,
    #[serde(default)]
    acr_enabled: bool,
    #[serde(default)]
    acr_host: String,
    #[serde(default)]
    acr_key: String,
    #[serde(default)]
    acr_secret: String,
}

struct Shared {
    file: PathBuf,
    view: Mutex<View>,
    /// Changing it cancels the running task.
    ticket: AtomicU64,
}
#[derive(Clone)]
pub struct Recognizer(Arc<Shared>);

impl Shared {
    fn view(&self) -> MutexGuard<'_, View> {
        self.view.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn save(&self) -> Result<()> {
        let view = self.view();
        let saved = Saved {
            history: view.history.clone(),
            acr_enabled: view.acrcloud.enabled,
            acr_host: view.acrcloud.host.clone(),
            acr_key: view.acrcloud.key.clone(),
            acr_secret: secret::seal(&view.acrcloud.secret)?,
        };
        drop(view);
        secret::write_private(&self.file, &serde_json::to_vec(&saved)?)
    }
}

impl Recognizer {
    pub fn open(file: PathBuf) -> Self {
        let saved: Saved = std::fs::read(&file)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        Self(Arc::new(Shared {
            file,
            view: Mutex::new(View {
                history: saved.history,
                acrcloud: Acrcloud {
                    enabled: saved.acr_enabled,
                    host: saved.acr_host,
                    key: saved.acr_key,
                    secret: secret::open(&saved.acr_secret),
                },
                ..View::default()
            }),
            ticket: AtomicU64::new(0),
        }))
    }
    pub fn view(&self) -> View {
        self.0.view().clone()
    }
    pub fn busy(&self) -> bool {
        matches!(self.0.view().stage, Stage::Listening(_) | Stage::Identifying)
    }

    pub fn start(&self, input: Input, output: String, hint: Option<Hint>) -> Result<()> {
        if self.busy() {
            return Err("正在识别，请稍候".into());
        }
        let shared = self.0.clone();
        let ticket = shared.ticket.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut view = shared.view();
            view.stage = Stage::Listening(0.);
            view.result = None;
            view.alternatives.clear();
            view.reports.clear();
        }
        std::thread::Builder::new()
            .name("lx-recognize".into())
            .spawn(move || {
                let cancelled = || shared.ticket.load(Ordering::SeqCst) != ticket;
                let publish = |stage: Stage| {
                    let mut view = shared.view();
                    if shared.ticket.load(Ordering::SeqCst) == ticket {
                        view.stage = stage;
                    }
                };
                let pcm = capture::record(input, &output, |p| publish(Stage::Listening(p)), cancelled);
                match pcm {
                    Ok(Some(pcm)) => {
                        publish(Stage::Identifying);
                        let acrcloud = shared.view().acrcloud.clone();
                        if let Some(replies) = ask_all(pcm, acrcloud, cancelled) {
                            let outcome = decide(replies, hint.as_ref());
                            let mut view = shared.view();
                            if cancelled() {
                                return;
                            }
                            if let Some(found) = &outcome.result {
                                view.history.retain(|m| m.track != found.track);
                                view.history.insert(0, found.clone());
                                view.history.truncate(MAX_HISTORY);
                            }
                            view.stage = outcome.stage;
                            view.result = outcome.result;
                            view.alternatives = outcome.alternatives;
                            view.reports = outcome.reports;
                            drop(view);
                            let _ = shared.save();
                        }
                    }
                    Ok(None) => {}
                    Err(e) => publish(Stage::Failed(e.to_string())),
                }
            })?;
        Ok(())
    }

    pub fn stop(&self) {
        self.0.ticket.fetch_add(1, Ordering::SeqCst);
        let mut view = self.0.view();
        if matches!(view.stage, Stage::Listening(_) | Stage::Identifying) {
            view.stage = Stage::Idle;
        }
    }

    /// Replace the shown result with one of the candidates.
    pub fn confirm(&self, id: &str) -> Result<()> {
        let mut view = self.0.view();
        let position = view.alternatives.iter().position(|m| m.id == id).ok_or("该候选已失效")?;
        let current = view.result.clone().ok_or("该候选已失效")?;
        let mut chosen = view.alternatives.remove(position);
        view.alternatives.insert(0, Match { uncertain: true, ..current.clone() });
        chosen.uncertain = false;
        chosen.time = current.time;
        if let Some(entry) = view.history.iter_mut().find(|m| m.id == current.id) {
            *entry = chosen.clone();
        }
        view.stage = Stage::Matched;
        view.result = Some(chosen);
        drop(view);
        self.0.save()
    }
    pub fn forget(&self, id: Option<&str>) -> Result<()> {
        match id {
            Some(id) => self.0.view().history.retain(|m| m.id != id),
            None => self.0.view().history.clear(),
        }
        self.0.save()
    }
    pub fn find(&self, id: &str) -> Option<Match> {
        let view = self.0.view();
        view.result.iter().chain(&view.alternatives).chain(&view.history).find(|m| m.id == id).cloned()
    }
    /// `secret` of `None` keeps the stored one.
    pub fn configure(&self, enabled: bool, host: &str, key: &str, secret: Option<&str>) -> Result<()> {
        let host = host.trim().trim_start_matches("https://").trim_end_matches('/');
        if !host.is_empty() && !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
            return Err("ACRCloud 主机名无效".into());
        }
        {
            let mut view = self.0.view();
            view.acrcloud.host = host.into();
            view.acrcloud.key = key.trim().into();
            if let Some(secret) = secret {
                view.acrcloud.secret = secret.trim().into();
            }
            view.acrcloud.enabled = enabled;
            if enabled && !view.acrcloud.ready() {
                view.acrcloud.enabled = false;
                return Err("请填写完整的 ACRCloud 主机、Key 和 Secret".into());
            }
        }
        self.0.save()
    }
}

type Reply = (&'static str, std::result::Result<Vec<Match>, String>);
type Engine = Box<dyn FnOnce(&[i16]) -> Result<Vec<Match>> + Send>;

/// Replies in order of trust, or `None` when cancelled.
fn ask_all(pcm: Vec<i16>, acr: Acrcloud, cancelled: impl Fn() -> bool) -> Option<Vec<Reply>> {
    let mut jobs: Vec<(&'static str, Engine)> = vec![("shazam", Box::new(engines::shazam))];
    if acr.ready() {
        jobs.push(("acrcloud", Box::new(move |pcm| engines::acrcloud(pcm, &acr))));
    }
    jobs.push(("kg", Box::new(engines::kugou)));
    jobs.push(("wy", Box::new(engines::netease)));
    let pcm = Arc::new(pcm);
    let (tx, rx) = mpsc::channel();
    let mut replies: Vec<Reply> = Vec::new();
    for (i, (name, job)) in jobs.into_iter().enumerate() {
        replies.push((name, Err("服务没有响应".into())));
        let (tx, pcm) = (tx.clone(), pcm.clone());
        std::thread::spawn(move || {
            let _ = tx.send((i, job(&pcm).map_err(|e| e.to_string())));
        });
    }
    drop(tx);
    let mut waited = Duration::ZERO;
    let tick = Duration::from_millis(100);
    // Shazam may need three requests.
    while waited < Duration::from_secs(40) {
        if cancelled() {
            return None;
        }
        match rx.recv_timeout(tick) {
            Ok((i, reply)) => replies[i].1 = reply,
            Err(mpsc::RecvTimeoutError::Timeout) => waited += tick,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    Some(replies)
}

fn plain_title(title: &str) -> String {
    let mut depth = 0;
    let folded: String = title
        .chars()
        // Full-width Latin letters and brackets compare equal to the ASCII forms.
        .map(|c| match c as u32 {
            n @ 0xFF01..=0xFF5E => char::from_u32(n - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect();
    folded
        .chars()
        .filter(|c| match c {
            '(' | '[' | '【' => {
                depth += 1;
                false
            }
            ')' | ']' | '】' => {
                depth = (depth - 1).max(0);
                false
            }
            _ => depth == 0 && c.is_alphanumeric(),
        })
        .flat_map(char::to_lowercase)
        .collect()
}
fn same_title(a: &str, b: &str) -> bool {
    let a = plain_title(a);
    !a.is_empty() && a == plain_title(b)
}
fn artists(value: &str) -> Vec<String> {
    let lower = value.to_lowercase().replace("feat.", "/").replace("ft.", "/").replace(" feat ", "/");
    lower
        .split(['、', ',', '，', '&', '/', '·', ';'])
        .map(|a| a.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
        .filter(|a| !a.is_empty())
        .collect()
}
fn shares_artist(a: &str, b: &str) -> bool {
    let b = artists(b);
    artists(a).iter().any(|name| b.contains(name))
}

struct Outcome {
    stage: Stage,
    result: Option<Match>,
    alternatives: Vec<Match>,
    reports: Vec<Report>,
}

fn decide(replies: Vec<Reply>, hint: Option<&Hint>) -> Outcome {
    let reports: Vec<Report> = replies
        .iter()
        .map(|(engine, reply)| Report {
            engine,
            matched: reply.as_ref().is_ok_and(|l| !l.is_empty()),
            error: reply.as_ref().err().cloned(),
        })
        .collect();
    let candidates: Vec<Match> = replies
        .iter()
        .filter_map(|(_, r)| r.as_ref().ok()?.first())
        .chain(replies.iter().filter_map(|(_, r)| r.as_ref().ok()?.get(1..)).flatten())
        .cloned()
        .collect();
    let Some(first) = candidates.first() else {
        let failed = reports.iter().all(|r| r.error.is_some());
        let error = reports.iter().find_map(|r| r.error.clone());
        return Outcome {
            stage: match error {
                Some(e) if failed => Stage::Failed(format!("识曲服务暂不可用，{e}")),
                _ => Stage::NotFound,
            },
            result: None,
            alternatives: Vec::new(),
            reports,
        };
    };
    let mut chosen = first.clone();
    if let Some(hint) = hint {
        let titled = || candidates.iter().filter(|m| same_title(&m.title, &hint.title));
        if let Some(exact) = candidates.iter().find(|m| m.track == hint.track) {
            chosen = exact.clone();
        } else if let Some(same) = titled().find(|m| shares_artist(&m.artist, &hint.artist)) {
            chosen = same.clone();
        } else if let (Some(heard), true) = (titled().next(), hint.track.contains(':')) {
            // The melody is confirmed, only the version differs. Trust the playing track.
            chosen = Match {
                id: format!("{}:{}", hint.track, heard.time),
                title: hint.title.clone(),
                artist: hint.artist.clone(),
                album: hint.album.clone(),
                provider: hint.track.split(':').next().unwrap_or_default().into(),
                track: hint.track.clone(),
                time: heard.time,
                ..Match::default()
            };
        }
    }
    let supported = hint.is_some_and(|h| same_title(&chosen.title, &h.title) && shares_artist(&chosen.artist, &h.artist));
    // Regional services often return covers, so on their own they only suggest.
    let verified = reports.iter().any(|r| r.matched && matches!(r.engine, "shazam" | "acrcloud"));
    chosen.uncertain = !(supported || verified);
    let rank = |m: &Match| match (same_title(&m.title, &chosen.title), shares_artist(&m.artist, &chosen.artist)) {
        (true, true) => 0,
        (true, false) => 1,
        _ => 2,
    };
    let mut alternatives: Vec<Match> = Vec::new();
    let mut sorted: Vec<&Match> = candidates.iter().collect();
    sorted.sort_by_key(|m| rank(m));
    for m in sorted {
        if m.track != chosen.track && alternatives.iter().all(|a| a.track != m.track) {
            alternatives.push(Match { uncertain: true, ..m.clone() });
        }
    }
    alternatives.truncate(MAX_ALTERNATIVES);
    Outcome {
        stage: if chosen.uncertain { Stage::Uncertain } else { Stage::Matched },
        result: Some(chosen),
        alternatives,
        reports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(track: &str, title: &str, artist: &str) -> Match {
        let (provider, id) = track.split_once(':').unwrap();
        Match { artist: artist.into(), ..Match::new(provider, id, 5) }.titled(title.into())
    }

    #[test]
    fn titles_and_artists_compare_like_the_original() {
        for a in ["！？♪", "(Live)", "【伴奏】", ""] {
            assert!(!same_title(a, a) && !same_title(a, "Song"));
        }
        assert!(same_title("Ｓｏｎｇ（Live）", "song【伴奏】"));
        assert!(shares_artist("Jay Chou feat. 甲", "甲/乙"));
        assert!(!shares_artist("", ""));
    }

    #[test]
    fn verified_engines_win_and_platform_matches_stay_uncertain() {
        let replies = || vec![
            ("shazam", Ok(vec![])),
            ("kg", Ok(vec![song("kg:1", "晴天", "翻唱"), song("kg:2", "晴天", "周杰伦")])),
            ("wy", Ok(vec![song("wy:3", "晴天", "周杰伦"), song("wy:4", "雨天", "乙")])),
        ];
        let plain = decide(replies(), None);
        assert_eq!(plain.stage, Stage::Uncertain);
        assert_eq!(plain.result.unwrap().track, "kg:1");
        assert_eq!(plain.alternatives.len(), 3);
        assert_eq!(plain.alternatives.last().unwrap().track, "wy:4");

        let hint = Hint { title: "晴天 (Live)".into(), artist: "周杰伦".into(), track: "tx:9".into(), ..Hint::default() };
        let hinted = decide(replies(), Some(&hint));
        assert_eq!(hinted.stage, Stage::Matched);
        assert_eq!(hinted.result.unwrap().track, "wy:3");

        let mut with_shazam = replies();
        with_shazam[0].1 = Ok(vec![song("shazam:7", "Sunny Day", "Jay Chou")]);
        let verified = decide(with_shazam, None);
        assert_eq!((verified.stage, verified.result.unwrap().track.as_str()), (Stage::Matched, "shazam:7"));

        let none = decide(vec![("shazam", Ok(vec![])), ("kg", Err("超时".into()))], None);
        assert_eq!(none.stage, Stage::NotFound);
        let down = decide(vec![("shazam", Err("断网".into())), ("kg", Err("超时".into()))], None);
        assert!(matches!(down.stage, Stage::Failed(e) if e.contains("断网")));
    }

    #[test]
    fn history_confirm_and_secret_storage() {
        let file = std::env::temp_dir().join(format!("lx-rec-{}/r.json", crate::process::uuid().unwrap()));
        let r = Recognizer::open(file.clone());
        {
            let mut view = r.0.view();
            view.result = Some(song("kg:1", "晴天", "翻唱"));
            view.history = vec![song("kg:1", "晴天", "翻唱"), song("wy:8", "旧", "甲")];
            view.alternatives = vec![song("wy:3", "晴天", "周杰伦")];
        }
        r.confirm("wy:3:5").unwrap();
        assert!(r.confirm("wy:3:5").is_err());
        assert!(r.configure(true, "https://identify.example.com/", "key", None).is_err());
        assert!(r.configure(true, "bad host/", "key", Some("s")).is_err());
        r.configure(true, "https://identify.example.com/", "key", Some("top-secret")).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("top-secret"));
        let again = Recognizer::open(file.clone());
        assert_eq!(again.view().history[0].track, "wy:3");
        assert!(again.view().acrcloud.ready());
        again.configure(false, "identify.example.com", "key", None).unwrap();
        assert_eq!(again.view().acrcloud.secret, "top-secret");
        again.forget(Some("wy:8:5")).unwrap();
        assert_eq!(again.view().history.len(), 1);
        again.forget(None).unwrap();
        assert!(Recognizer::open(file.clone()).view().history.is_empty());
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }
}
