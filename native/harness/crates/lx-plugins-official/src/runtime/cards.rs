//! What the corner card says beside downloads: what was just taken out of the lists and may come back, and why the song
//! that was chosen does not play.
use super::*;
use lx_contract::{JobDto, UNDO};
use lx_runtime::{lists::{LocalRemoval, Taken, REMOVAL_CHANGED}, missing};

/// Local file errors are actionable separately from a missing file, a bad
/// output device or an unavailable online source.
const DAMAGED_AUDIO: &str = "音频文件可能已损坏或不完整，请重新导入完整文件";
fn damaged_audio(err: &str) -> bool {
    let text = err.to_ascii_lowercase();
    ["end of stream", "end of file", "unexpected eof", "unexpected end", "truncated",
     "failed to fill whole buffer", "unknown format", "unrecognized format", "unsupported format",
     "unsupported codec", "unsupported feature", "no suitable format", "no supported track",
     "malformed", "decode error", "invalid audio", "invalid data found", "音频文件不完整"]
        .iter().any(|fragment| text.contains(fragment))
}


/// How long something can be undone.
const UNDO_FOR: Duration = Duration::from_secs(10);

enum Restore {
    Saved(Taken),
    Playing(Box<queue::Removed>),
}

struct Undo {
    id: String,
    who: String,
    until: Instant,
    text: String,
    restore: Restore,
}

struct Preview {
    who: String,
    until: Instant,
    plan: LocalRemoval,
}

#[derive(Default)]
pub(super) struct Cards {
    previews: Vec<Preview>,
    undo: Vec<Undo>,
    /// The identifier of the card, its title and why. It stays until something plays.
    trouble: Option<(&'static str, String, String)>,
}
impl Cards {
    fn remember(&mut self, who: &str, text: &str, restore: Restore) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.expire();
        self.undo.retain(|u| u.who != who);
        // One short-lived receipt per device, even if callers invent new device IDs.
        if self.undo.len() >= 13 {
            self.undo.remove(0);
        }
        let id = format!("undo-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        self.undo.push(Undo { id, who: who.into(), until: Instant::now() + UNDO_FOR, text: text.into(), restore });
    }
    pub fn taken(&mut self, who: &str, text: &str, taken: Taken) {
        if !taken.is_empty() {
            self.remember(who, text, Restore::Saved(taken));
        }
    }
    pub fn removed(&mut self, who: &str, removed: queue::Removed) {
        self.remember(who, "已从播放列表移除", Restore::Playing(Box::new(removed)));
    }
    pub(super) fn relocated(&mut self, changes: &[(String, Song)]) {
        self.expire();
        if self.undo.is_empty() { return; }
        let changed = changes.iter().map(|(old, song)| (old.as_str(), song)).collect();
        for receipt in &mut self.undo {
            match &mut receipt.restore {
                Restore::Saved(taken) => taken.relocated(&changed),
                Restore::Playing(queue) => queue.relocated(changes),
            }
        }
    }

    pub(super) fn dismiss_preview(&mut self, who: &str) {
        self.previews.retain(|p| p.who != who);
    }
    fn preview(&mut self, who: &str, plan: LocalRemoval) {
        self.expire();
        self.dismiss_preview(who);
        if self.previews.len() >= 13 { self.previews.remove(0); }
        self.previews.push(Preview { who: who.into(), until: Instant::now() + Duration::from_secs(120), plan });
    }
    pub(super) fn confirmation(&self, who: &str) -> Option<String> {
        self.previews.iter().find(|p| p.who == who && Instant::now() < p.until).map(|p| p.plan.confirmation.clone())
    }
    pub(super) fn approved(&mut self, who: &str, confirmation: &str) -> Result<LocalRemoval, String> {
        self.expire();
        if confirmation.is_empty() {
            return Err("请重新确认要从本地音乐移除的歌曲".into());
        }
        let at = self.previews.iter().position(|p| p.who == who && p.plan.confirmation == confirmation)
            .ok_or(REMOVAL_CHANGED)?;
        // Consume the exact receipt once, including when the database rejects
        // a stale plan. An old click must never invalidate a newer question.
        Ok(self.previews.remove(at).plan)
    }
    pub(super) fn forget(&mut self, who: &str) {
        self.dismiss_preview(who);
        self.undo.retain(|u| u.who != who);
    }
    pub fn expire(&mut self) {
        let now = Instant::now();
        self.undo.retain(|u| now < u.until);
        self.previews.retain(|p| now < p.until);
    }
    pub fn plays(&mut self) {
        self.trouble = None;
    }
    pub fn jobs(&self, who: &str) -> impl Iterator<Item = JobDto> + '_ {
        let trouble = self.trouble.iter().map(|(id, title, why)| JobDto { id: (*id).into(), title: title.clone(), detail: why.clone(), state: "ask".into(), ..Default::default() });
        let mine = self.undo.iter().find(|u| u.who == who && Instant::now() < u.until);
        trouble.chain(mine.map(|u| {
            let local = matches!(&u.restore, Restore::Saved(taken) if taken.from_local());
            JobDto { id: u.id.clone(), title: u.text.clone(), state: UNDO.into(),
                detail: if local { "音乐文件会保留。".into() } else { String::new() }, ..Default::default() }
        }))
    }
}
/// Always show every affected list, in library order.
fn names(all: &[String]) -> String {
    all.iter().map(|n| format!("「{n}」")).collect()
}

impl OfficialRuntime {
    pub(super) fn chose(&mut self, origin: PlayOrigin) {
        self.origin = origin;
        self.error_skip_streak = 0;
    }
    /// The song does not play and stays. Returns what is told where there is no card.
    pub(super) fn stay_on(&mut self, why: (&'static str, String)) -> String {
        let name = self.current_song.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        let card = (why.0, format!("「{name}」放不了"), why.1);
        let told = format!("{}：{}", card.1, card.2);
        self.cards.trouble = Some(card);
        self.stuck = true;
        told
    }
    /// Why the playing song failed, in words that help: the identifier of the card and the text.
    pub(super) fn why_not(&self, err: &str) -> (&'static str, String) {
        if let Some(Song { source: SongSource::File(path), .. }) = &self.current_song {
            if missing::is(path) || err.contains("本地文件已移动或不存在") {
                return (lx_contract::TROUBLE_FILE, format!("找不到文件「{}」，可能被移动或删除了", path.file_name().unwrap_or_default().to_string_lossy()));
            }
            if damaged_audio(err) {
                return (lx_contract::TROUBLE, DAMAGED_AUDIO.into());
            }
        }
        let online = self.current_song.as_ref().is_some_and(|s| !s.is_local());
        let needs = ["落雪源", "付费", "VIP", "未开放", "格式", "无效", "找不到"];
        if online && !lx_runtime::lx_source::has_active_scripts() && needs.iter().any(|w| err.contains(w)) {
            return (lx_contract::TROUBLE_SOURCE, "还没有音源，导入一个就能播放".into());
        }
        (lx_contract::TROUBLE, err.into())
    }
    pub(super) fn undo(&mut self, db: &Store, id: &str, gate: &dyn PluginGate) -> Result<String, String> {
        self.cards.expire();
        let at = self.cards.undo.iter().position(|u| u.who == self.screens.now && u.id == id)
            .ok_or("没有可以撤销的操作")?;
        // A worker may already have committed the new paths while this device
        // still holds their predecessors. Wait for the runtime to apply its reply.
        if self.relocating {
            return Err("正在查找文件，请稍后再试".into());
        }
        // Retain the receipt on failure. Neither a stale button nor a failed
        // transaction can consume the latest removal.
        match &self.cards.undo[at].restore {
            Restore::Saved(taken) => db.put_back(taken).map_err(|e| e.to_string())?,
            Restore::Playing(item) => self.restore_queue((**item).clone(), gate)?,
        }
        self.cards.undo.remove(at);
        self.prepared.clear();
        Ok("已撤销".into())
    }
    /// Whether this list, or without one that on screen, is 本地音乐.
    pub(super) fn is_local(&self, list_id: &str) -> bool {
        (if list_id.is_empty() { &self.active_playlist_id } else { list_id }) == LOCAL
    }
    /// What to ask before songs leave 本地音乐: the lists that lose them too. Nothing to ask when no list has them.
    pub(super) fn before_removing(&mut self, ids: &[String], list_id: &str, db: &Store) -> Result<Option<String>, String> {
        if !self.is_local(list_id) {
            return Ok(None);
        }
        let error = |e: Box<dyn std::error::Error>| e.to_string();
        let plan = db.local_removal(ids).map_err(error)?;
        let lists: Vec<_> = plan.impact.lists.iter().map(|l| store::shown_name(&l.id, l.name.clone())).collect();
        self.cards.preview(&self.screens.now, plan);
        if lists.is_empty() {
            return Ok(None);
        }
        let shared = if self.devices.dto().role == "off" { "" } else { "正在同步的设备也会一起移除。" };
        Ok(Some(format!("歌单{}里有这些歌，也会一起移除。{shared}设备里的文件会保留。", names(&lists))))
    }
}

#[test]
fn local_audio_failures() {
    for reason in ["end of stream", "IO: Unexpected EOF", "failed to fill whole buffer",
                   "decode error: truncated frame", "unsupported feature: core (probe): no suitable format reader found",
                   "Unknown format"] {
        assert!(damaged_audio(reason), "{reason}");
    }
    for reason in ["no output device", "permission denied", "本地文件已移动或不存在"] {
        assert!(!damaged_audio(reason), "{reason}");
    }
}

#[test]
fn a_few_lists_by_name() {
    let all: Vec<String> = ["a", "b", "c", "d", "e"].map(Into::into).into();
    assert_eq!(names(&all[..2]), "「a」「b」");
    assert_eq!(names(&all), "「a」「b」「c」「d」「e」");
}
