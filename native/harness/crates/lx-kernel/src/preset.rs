//! Built-in presets composing the full Plugin Tree.

use lx_contract::PresetConfig;
use std::collections::BTreeMap;

/// MPV knows the most formats, but only on these systems can it draw into the window of the player.
const VIDEO: &str = if cfg!(any(windows, target_os = "linux")) { lx_contract::MPV_VIDEO } else { lx_contract::SYSTEM_VIDEO };

pub fn default_presets() -> Vec<PresetConfig> {
    let mut apple_dark_slots = BTreeMap::new();
    apple_dark_slots.insert("theme".into(), "theme.apple-dark".into());
    apple_dark_slots.insert("layout".into(), "layout.cover".into());
    apple_dark_slots.insert("audio-engine".into(), "audio.rust-native".into());
    apple_dark_slots.insert("video-engine".into(), VIDEO.into());
    apple_dark_slots.insert("video-player".into(), "video.player".into());

    let mut apple_light_slots = BTreeMap::new();
    apple_light_slots.insert("theme".into(), "theme.apple-light".into());
    apple_light_slots.insert("layout".into(), "layout.cover".into());
    apple_light_slots.insert("audio-engine".into(), "audio.rust-native".into());
    apple_light_slots.insert("video-engine".into(), VIDEO.into());
    apple_light_slots.insert("video-player".into(), "video.player".into());

    let mut classic_lx_slots = BTreeMap::new();
    classic_lx_slots.insert("theme".into(), "theme.apple-dark".into());
    classic_lx_slots.insert("layout".into(), "layout.classic-bottom".into());
    classic_lx_slots.insert("audio-engine".into(), "audio.rust-native".into());
    classic_lx_slots.insert("video-engine".into(), VIDEO.into());
    classic_lx_slots.insert("video-player".into(), "video.player".into());

    let mut web_docker_slots = BTreeMap::new();
    web_docker_slots.insert("theme".into(), "theme.apple-dark".into());
    web_docker_slots.insert("layout".into(), "layout.zen-compact".into());
    web_docker_slots.insert("audio-engine".into(), "audio.web-stream".into());
    web_docker_slots.insert("video-engine".into(), lx_contract::SYSTEM_VIDEO.into());
    web_docker_slots.insert("video-player".into(), "video.player".into());

    let full_default_plugins = vec![
        "library.native-sqlite".into(),
        "library.legacy-lxdb-ro".into(),
        "library.local-folder".into(),
        "library.search-history".into(),
        "library.hot-search".into(),
        "library.search-tips".into(),
        "library.dislike-list".into(),
        lx_contract::SONG_CACHE.into(),
        "library.artwork".into(),
        "library.webdav-remote".into(),
        "dsp.equalizer".into(),
        "dsp.rooms".into(),
        "dsp.surround".into(),
        "dsp.pitch".into(),
        "dsp.wav-converter".into(),
        "dsp.vst3-bridge".into(),
        "source.lx-sandbox".into(),
        "source.netease-public".into(),
        "source.qq-public".into(),
        "source.kugou-public".into(),
        "source.kuwo-public".into(),
        "source.migu-public".into(),
        "source.soda-public".into(),
        "source.bilibili-public".into(),
        "source.song-index".into(),
        "lyrics.karaoke-engine".into(),
        "lyrics.desktop-overlay".into(),
        "integration.downloader".into(),
        "integration.mcp-server".into(),
        "integration.open-api".into(),
        "integration.folia-link".into(),
        "integration.folia-stage".into(),
        "integration.lx-relay".into(),
        "integration.webdav-sync".into(),
        "integration.recognizer".into(),
        "integration.song-comments".into(),
        "lyrics.finder".into(),
        "lyrics.sing".into(),
        "lyrics.recorder".into(),
        "audio.song-key".into(),
        "integration.video-stage".into(),
        "integration.platform-accounts".into(),
        "integration.device-sync".into(),
        "integration.tray-hotkeys".into(),
        "integration.links".into(),
        "integration.plugin-market".into(),
        "integration.updater".into(),
        "integration.car".into(),
    ];

    vec![
        PresetConfig {
            id: "preset.official-original".into(),
            name: "深色".into(),
            description: "深灰背景，顶部播放栏".into(),
            exclusive_slots: apple_dark_slots,
            enabled_plugins: full_default_plugins.clone(),
        },
        PresetConfig {
            id: "preset.apple-light".into(),
            name: "浅色".into(),
            description: "浅色背景，顶部播放栏".into(),
            exclusive_slots: apple_light_slots,
            enabled_plugins: full_default_plugins.clone(),
        },
        PresetConfig {
            id: "preset.classic-bottom".into(),
            name: "洛雪经典".into(),
            description: "底部播放栏与紧凑列表".into(),
            exclusive_slots: classic_lx_slots,
            enabled_plugins: full_default_plugins,
        },
        PresetConfig {
            id: "preset.web-docker-lite".into(),
            name: "Web 轻量版".into(),
            description: "紧凑布局，浏览器出声".into(),
            exclusive_slots: web_docker_slots,
            enabled_plugins: vec![
                "library.native-sqlite".into(),
                "library.webdav-remote".into(),
                "source.lx-sandbox".into(),
                "source.netease-public".into(),
                "source.qq-public".into(),
                "source.kugou-public".into(),
                "source.kuwo-public".into(),
                "source.migu-public".into(),
                "source.soda-public".into(),
                "source.bilibili-public".into(),
                "source.song-index".into(),
                "lyrics.karaoke-engine".into(),
                "integration.mcp-server".into(),
                "integration.webdav-sync".into(),
                "integration.platform-accounts".into(),
                "integration.plugin-market".into(),
                "integration.updater".into(),
            ],
        },
    ]
}
