//! Official plugin `lyrics.desktop-overlay`: the settings of the lyrics above the desktop. The
//! window itself belongs to the shell.
use super::Store;
use lx_contract::{DesktopLyricAction, DesktopLyricDto};
use std::time::{Duration, Instant};

pub(super) const ID: &str = "lyrics.desktop-overlay";
pub(super) const PREF: &str = "desktop_lyric";
pub(super) const OPEN: &str = "desktop_lyric_open";

pub(super) struct Desktop {
    pub open: bool,
    pub settings: DesktopLyricDto,
    dirty: Option<Instant>,
}

impl Desktop {
    pub fn open(db: Option<&Store>) -> Self {
        let mut settings = db.and_then(|db| db.get(PREF)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        tidy(&mut settings);
        Self { open: db.is_some_and(|db| db.get(OPEN).as_deref() == Some("true")), settings, dirty: None }
    }

    /// What `Show` does is up to the caller.
    pub fn apply(&mut self, action: &DesktopLyricAction) -> Result<(), String> {
        match action {
            DesktopLyricAction::Show { on } => self.open = *on,
            DesktopLyricAction::Set { settings } => {
                let mut new: DesktopLyricDto = super::options::merged(&self.settings, settings)?;
                if !matches!(new.mode.as_str(), "single" | "double" | "translation" | "flow" | "steps" | "tilt" | "live") {
                    return Err("显示方式只能是 single、double、translation、flow、steps、tilt 或 live".into());
                }
                if !matches!(new.align.as_str(), "left" | "center" | "right") {
                    return Err("对齐方式只能是 left、center 或 right".into());
                }
                if let Some(bad) = [&new.color, &new.played, &new.shadow, &new.backdrop].into_iter().find(|c| !is_color(c)) {
                    return Err(format!("颜色「{bad}」无效，请使用 #RRGGBB"));
                }
                tidy(&mut new);
                self.settings = new;
            }
            DesktopLyricAction::ResetWindow => (self.settings.place, self.settings.width) = (None, DesktopLyricDto::default().width),
            DesktopLyricAction::Reset => self.settings = DesktopLyricDto::default(),
        }
        if !matches!(action, DesktopLyricAction::Show { .. }) {
            self.dirty.get_or_insert_with(Instant::now);
        }
        Ok(())
    }

    /// The settings when it is time to write them. A slider changes them many times a second.
    pub fn due(&mut self) -> Option<String> {
        self.dirty.filter(|since| since.elapsed() > Duration::from_millis(400))?;
        self.unsaved()
    }
    pub fn unsaved(&mut self) -> Option<String> {
        self.dirty.take()?;
        serde_json::to_string(&self.settings).ok()
    }
}

fn is_color(text: &str) -> bool {
    text.is_empty() || text.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn tidy(s: &mut DesktopLyricDto) {
    s.size = s.size.clamp(12, 96);
    s.gap = s.gap.min(80);
    s.opacity = s.opacity.clamp(10, 100);
    s.width = s.width.clamp(240, 3000);
    s.font = s.font.trim().chars().take(31).collect();
}

#[test]
fn settings_are_checked_and_merged() {
    let mut d = Desktop::open(None);
    let set = |d: &mut Desktop, v: serde_json::Value| d.apply(&DesktopLyricAction::Set { settings: v });
    set(&mut d, serde_json::json!({ "size": 500, "locked": true, "place": [-20, 40] })).unwrap();
    assert_eq!((d.settings.size, d.settings.locked, d.settings.place), (96, true, Some((-20, 40))));
    for bad in [serde_json::json!({ "colour": 1 }), serde_json::json!({ "color": "red" }), serde_json::json!({ "mode": "x" }), serde_json::json!({ "size": "big" }), serde_json::json!(3)] {
        assert!(set(&mut d, bad).is_err());
    }
    assert!(d.settings.locked);
    d.apply(&DesktopLyricAction::ResetWindow).unwrap();
    assert_eq!((d.settings.size, d.settings.place), (96, None));
    assert!(d.unsaved().unwrap().contains("\"locked\":true"));
}
