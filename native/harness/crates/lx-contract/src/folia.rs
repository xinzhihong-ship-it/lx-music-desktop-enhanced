//! Folia on this computer, see the plugins `integration.folia-link` and `integration.folia-stage`.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FoliaPartDto {
    /// The plugin is enabled.
    pub enabled: bool,
    /// The user turned it on.
    pub on: bool,
    /// `off`, `waiting`, `connected`, `blocked` (another LX program is used) or `paused` (the link
    /// is used instead of the stage).
    pub state: String,
    pub port: u16,
    /// Something else uses the stage until the next song.
    #[serde(default)]
    pub detached: bool,
    #[serde(default)]
    pub error: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FoliaDto {
    pub link: FoliaPartDto,
    pub stage: FoliaPartDto,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum FoliaAction {
    /// Let Folia search, read the lists and control playback.
    Link { enabled: bool },
    /// Push the playing song to the lyric stage of Folia.
    Stage { enabled: bool },
}
impl FoliaDto {
    /// What the state means, for every interface.
    pub fn link_text(&self) -> String {
        let p = &self.link;
        match p.state.as_str() {
            _ if !p.error.is_empty() => p.error.clone(),
            "waiting" => "等待 Folia 连接。请使用 Folia 落雪对接版，在 Folia 里选择「落雪」平台".into(),
            "connected" => "已连接 Folia".into(),
            "blocked" => "Folia 正由另一个 LX Music 接管，退出它后会自动切换到这里".into(),
            _ => "未开启".into(),
        }
    }
    pub fn stage_text(&self) -> String {
        let p = &self.stage;
        match p.state.as_str() {
            "waiting" => "未检测到 Folia。请打开 Folia，在「设置 → 连接与集成」里开启「舞台模式」，「舞台数据来源」选 Stage API".into(),
            "connected" if p.detached => "已连接 Folia，舞台正被其他来源使用，下一首歌开始时再推送".into(),
            "connected" => format!("已连接 Folia（端口 {}）", p.port),
            "paused" => "Folia 已经通过「Folia 对接」连着，舞台推送暂停".into(),
            _ => "未开启".into(),
        }
    }
}
