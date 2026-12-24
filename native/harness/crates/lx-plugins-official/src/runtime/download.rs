//! Official plugins `integration.downloader` and `dsp.wav-converter`: the download list and changing
//! songs into other formats.
use super::Store;
use lx_contract::{ConversionDto, DownloadSettingsDto, DownloadTaskDto, FormatDto, PluginGate, Shared, TransfersDto};
use lx_runtime::convert;
use std::sync::Arc;

pub(super) const ID: &str = "integration.downloader";
pub(super) const CONVERTER: &str = "dsp.wav-converter";
pub(super) const PREF: &str = "download";

pub(super) struct Downloads {
    pub settings: DownloadSettingsDto,
    formats: Shared<FormatDto>,
    /// What the engine was told last: whether each plugin is on.
    told: Option<(bool, bool)>,
    changed: bool,
    mpv: bool,
    dav: Option<Arc<lx_runtime::dav::Access>>,
}

impl Downloads {
    pub fn open(db: Option<&Store>) -> Self {
        let mut settings = db.and_then(|db| db.get(PREF)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        if tidy(&mut settings).is_err() {
            settings = DownloadSettingsDto::default();
        }
        if db.is_some() {
            let _ = lx_runtime::download::recover();
            let _ = convert::recover();
        }
        Self {
            settings,
            formats: Default::default(),
            told: None,
            changed: false,
            mpv: false,
            dav: None,
        }
    }
    pub fn dto(&self, conversions: Shared<ConversionDto>) -> TransfersDto {
        TransfersDto { settings: self.settings.clone(), formats: self.formats.clone(), conversions }
    }
    /// Changes some settings and returns all of them to be kept.
    pub fn set(&mut self, changes: &serde_json::Value) -> Result<String, String> {
        let mut all = serde_json::to_value(&self.settings).map_err(|e| e.to_string())?;
        for (key, value) in changes.as_object().ok_or("设置格式无效")? {
            *all.get_mut(key).ok_or_else(|| format!("下载没有「{key}」这个设置"))? = value.clone();
        }
        let mut new: DownloadSettingsDto = serde_json::from_value(all).map_err(|e| format!("设置无效: {e}"))?;
        tidy(&mut new)?;
        self.settings = new;
        self.changed = true;
        serde_json::to_string(&self.settings).map_err(|e| e.to_string())
    }
    pub fn set_dav(&mut self, access: Option<Arc<lx_runtime::dav::Access>>) {
        self.dav = access;
        self.changed = true;
    }
    pub fn poll(&mut self, gate: &dyn PluginGate) {
        let on = (gate.is_plugin_enabled(ID), gate.is_plugin_enabled(CONVERTER));
        // It writes formats that the system does not.
        let mpv = lx_runtime::mpv::installed();
        if self.told == Some(on) && !self.changed && self.mpv == mpv {
            return;
        }
        if self.formats.is_empty() || self.mpv != mpv {
            self.mpv = mpv;
            self.formats = convert::ALL.iter().map(|f| FormatDto { id: f.id().into(), name: f.label().into(), usable: f.usable() }).collect::<Vec<_>>().into();
        }
        {
            use lx_runtime::download::{self, Kinds};
            let s = &self.settings;
            if self.told.is_some_and(|t| t.0) && !on.0 {
                let _ = download::pause(&[]);
            }
            download::configure(download::Settings {
                folder: (!s.folder.is_empty()).then(|| s.folder.clone().into()),
                by_list: s.by_list,
                name: s.name.clone(),
                parallel: s.parallel.into(),
                skip_existing: s.skip_existing,
                other_source: s.other_source,
                picture: s.picture,
                tag_lyrics: Kinds { on: s.tag_lyrics, translation: s.tag_translation, roman: s.tag_roman, words: s.tag_words },
                file_lyrics: Kinds { on: s.file_lyrics, translation: s.file_translation, roman: s.file_roman, words: s.file_words },
                gbk: s.gbk,
                convert: convert::Format::named(&s.format).filter(|f| s.convert && on.1 && f.usable()),
                delete_source: s.delete_source,
                dav: self.dav.clone(),
            });
        }
        self.told = Some(on);
        self.changed = false;
    }
}

fn tidy(s: &mut DownloadSettingsDto) -> Result<(), String> {
    s.folder = s.folder.trim().into();
    if !s.folder.is_empty() && !std::path::Path::new(&s.folder).is_absolute() {
        return Err("下载目录必须是完整路径".into());
    }
    s.name = s.name.trim().chars().take(80).collect();
    if !s.name.contains("歌名") {
        return Err("命名方式里必须有「歌名」".into());
    }
    if convert::Format::named(&s.format).is_none() {
        return Err("格式只能是 flac、alac、wav、wavpack、mp3 或 aac".into());
    }
    s.parallel = s.parallel.clamp(1, 6);
    Ok(())
}

pub(super) fn tasks() -> Vec<DownloadTaskDto> {
    let all = lx_runtime::download::list().unwrap_or_default();
    let dto = |t: lx_runtime::download::Task| DownloadTaskDto {
        progress_pct: t.percent(),
        id: t.id,
        quality: lx_runtime::quality::short(&t.quality).into(),
        path: t.file.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        title: t.song.name,
        artist: t.song.artist,
        state: t.state,
        note: t.note,
        speed: t.speed,
    };
    all.into_iter().map(dto).collect()
}
pub(super) fn conversions() -> Vec<ConversionDto> {
    let label = |id: &str| convert::Format::named(id).map_or(id, |f| f.label()).to_owned();
    let dto = |t: convert::Task| ConversionDto {
        id: t.id,
        name: t.from.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        path: t.to.to_string_lossy().into_owned(),
        format: label(&t.format),
        state: t.state,
        percent: t.percent,
        note: t.note,
    };
    convert::list().unwrap_or_default().into_iter().map(dto).collect()
}

#[test]
fn settings_are_checked() {
    let mut d = Downloads::open(None);
    d.set(&serde_json::json!({ "parallel": 40, "name": " 歌手_歌名 ", "folder": if cfg!(windows) { "D:\\音乐" } else { "/music" } })).unwrap();
    assert_eq!((d.settings.parallel, d.settings.name.as_str()), (6, "歌手_歌名"));
    for bad in [serde_json::json!({ "name": "歌手" }), serde_json::json!({ "folder": "music" }), serde_json::json!({ "format": "ape" }), serde_json::json!({ "x": 1 }), serde_json::json!(1)] {
        assert!(d.set(&bad).is_err(), "{bad}");
    }
    assert_eq!(d.settings.parallel, 6);
}
