//! What takes a while and goes on behind the pages. Every shell shows it on all of them.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JobDto {
    /// `mpv` or `songs`. `plugins`, `player` and `player-ready` are new versions.
    pub id: String,
    pub title: String,
    /// How much is there, how fast it goes and how long it takes. Or why it failed.
    pub detail: String,
    pub percent: u8,
    /// `running`, `failed` or `done`. `ask`: the user may have it or not, which the shells offer by `id`. `undo`: what
    /// was just removed can come back.
    pub state: String,
}
/// The card for `ListsAction::Undo`.
pub const UNDO: &str = "undo";
/// The chosen song does not play. The second has no source for it, the third is a file that is gone.
pub const TROUBLE: &str = "trouble";
pub const TROUBLE_SOURCE: &str = "trouble-source";
pub const TROUBLE_FILE: &str = "trouble-file";
/// A notice that repeats what a card in the corner says is not shown.
pub fn told_by_card(jobs: &[JobDto], notice: &str) -> bool {
    jobs.iter().any(|j| notice == j.title || notice.strip_prefix(&j.title).and_then(|rest| rest.strip_prefix('：')) == Some(&j.detail))
}

/// Bytes the way people read them: `12.3 MB`.
pub fn amount(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000. { format!("{:.2} GB", mb / 1000.) } else if mb >= 1. { format!("{mb:.1} MB") } else { format!("{:.0} KB", bytes as f64 / 1000.) }
}
/// `12.3 / 47.9 MB · 3.1 MB/s · 还要 12 秒`
pub fn progress(done: u64, total: u64, speed: u64) -> String {
    let mut text = format!("{:.1} / {:.1} MB", done as f64 / 1e6, total as f64 / 1e6);
    if speed > 0 {
        let left = total.saturating_sub(done).div_ceil(speed);
        text += &format!(" · {}/s · ", amount(speed));
        text += &if left < 60 { format!("还要 {left} 秒") } else { format!("还要 {} 分钟", left.div_ceil(60)) };
    }
    text
}

#[test]
fn progress_in_words() {
    assert_eq!(progress(12_300_000, 47_900_000, 3_100_000), "12.3 / 47.9 MB · 3.1 MB/s · 还要 12 秒");
    assert_eq!(progress(0, 47_900_000, 0), "0.0 / 47.9 MB");
    assert_eq!(progress(0, 47_900_000, 200_000), "0.0 / 47.9 MB · 200 KB/s · 还要 4 分钟");
}
#[test]
fn a_card_and_a_notice_do_not_say_the_same() {
    let card = |title: &str, detail: &str| JobDto { title: title.into(), detail: detail.into(), ..Default::default() };
    let all = [card("「歌」放不了", "没有网络"), card("已移除 3 首", "")];
    assert!(told_by_card(&all, "「歌」放不了：没有网络") && told_by_card(&all, "已移除 3 首"));
    assert!(!told_by_card(&all, "「歌」放不了：找不到") && !told_by_card(&all, "已撤销"));
}
