//! Official plugin `integration.recognizer`. The device opens only while a started recognition runs.
use lx_contract::{EngineReportDto, PluginGate, RecognitionDto, RecognizeAction, RecognizedDto};
use lx_runtime::recognize::{Hint, Input, Match, Recognizer, Stage};
use std::path::PathBuf;

pub(super) const ID: &str = "integration.recognizer";

#[derive(Default)]
pub(super) struct Recognition(Option<Recognizer>);

fn label(provider: &str) -> &str {
    match provider {
        "shazam" => "Shazam",
        "acrcloud" => "ACRCloud",
        "wy" => "网易云",
        "tx" => "QQ音乐",
        "kg" => "酷狗",
        "kw" => "酷我",
        "mg" => "咪咕",
        other => other,
    }
}

fn dto(m: Match) -> RecognizedDto {
    RecognizedDto {
        provider_label: label(&m.provider).into(),
        id: m.id,
        title: m.title,
        artist: m.artist,
        album: m.album,
        cover: m.cover,
        url: m.url,
        provider: m.provider,
        time: m.time,
        uncertain: m.uncertain,
    }
}

impl Recognition {
    pub fn poll(&mut self, gate: &dyn PluginGate, folder: Option<PathBuf>) {
        if gate.is_plugin_enabled(ID) {
            if self.0.is_none() {
                self.0 = folder.map(|d| Recognizer::open(d.join("recognition.json")));
            }
        } else if let Some(r) = self.0.take() {
            r.stop();
        }
    }
    pub fn close(&mut self) {
        if let Some(r) = self.0.take() {
            r.stop();
        }
    }
    /// Words to search for, or the text to show.
    pub fn apply(&self, action: &RecognizeAction, output: String, hint: Option<Hint>) -> Result<Outcome, String> {
        let r = self.0.as_ref().ok_or("听歌识曲插件已停用，请在插件中心启用")?;
        let done = |text: &str| Ok(Outcome::Notice(text.into()));
        let fail = |e: Box<dyn std::error::Error>| e.to_string();
        match action {
            RecognizeAction::Start { mic } => {
                let input = if *mic { Input::Microphone } else { Input::System };
                // A song playing here says nothing about what the microphone hears.
                r.start(input, output, hint.filter(|_| !*mic)).map_err(fail)?;
                done(if *mic { "正在通过麦克风识曲…" } else { "正在识别电脑播放的歌曲…" })
            }
            RecognizeAction::Stop => {
                r.stop();
                done("已停止识曲")
            }
            RecognizeAction::Confirm { id } => {
                r.confirm(id).map_err(fail)?;
                done("已更正识别结果")
            }
            RecognizeAction::Search { id } => {
                let m = r.find(id).ok_or("该识别结果已失效")?;
                Ok(Outcome::Search(format!("{} {}", m.title, m.artist).trim().into()))
            }
            RecognizeAction::Forget { id } => {
                r.forget(Some(id)).map_err(fail)?;
                done("已删除该条识别记录")
            }
            RecognizeAction::ClearHistory => {
                r.forget(None).map_err(fail)?;
                done("识别历史已清空")
            }
            RecognizeAction::Acrcloud { enabled, host, key, secret } => {
                r.configure(*enabled, host, key, secret.as_deref()).map_err(fail)?;
                done("ACRCloud 设置已保存")
            }
        }
    }
    pub fn dto(&self) -> RecognitionDto {
        let Some(r) = &self.0 else {
            return RecognitionDto::default();
        };
        let view = r.view();
        let (stage, progress, message) = match view.stage {
            Stage::Idle => ("idle", 0., String::new()),
            Stage::Listening(p) => ("listening", p, String::new()),
            Stage::Identifying => ("identifying", 1., String::new()),
            Stage::Matched => ("matched", 1., String::new()),
            Stage::Uncertain => ("uncertain", 1., String::new()),
            Stage::NotFound => ("not-found", 1., String::new()),
            Stage::Failed(e) => ("failed", 0., e),
        };
        RecognitionDto {
            enabled: true,
            stage: stage.into(),
            progress,
            seconds: lx_runtime::limits::LISTEN.get() as u8,
            message,
            result: view.result.map(dto),
            alternatives: view.alternatives.into_iter().map(dto).collect(),
            reports: view
                .reports
                .into_iter()
                .map(|r| EngineReportDto {
                    name: label(r.engine).into(),
                    matched: r.matched,
                    error: r.error.unwrap_or_default(),
                })
                .collect(),
            history: view.history.into_iter().map(dto).collect(),
            acr_enabled: view.acrcloud.enabled,
            acr_host: view.acrcloud.host,
            acr_key: view.acrcloud.key,
            acr_secret_set: !view.acrcloud.secret.is_empty(),
        }
    }
}

pub(super) enum Outcome {
    Notice(String),
    Search(String),
}
