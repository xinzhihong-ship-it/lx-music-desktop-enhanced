//! Lyrics in a window of their own above the desktop.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopLyricDto {
    /// The mouse passes through and the window stays where it is.
    pub locked: bool,
    pub on_top: bool,
    /// Come back to the top every second, against programs that do the same.
    pub raise: bool,
    pub taskbar: bool,
    pub fullscreen_hide: bool,
    /// Nearly transparent while paused.
    pub pause_fade: bool,
    /// Gone while paused, whatever `pause_fade` says.
    pub pause_hide: bool,
    /// Nearly transparent under the mouse while locked.
    pub hover_fade: bool,
    /// Stay within the screen.
    pub inside: bool,
    /// `single`, `double` or `translation`; `flow`, `steps` and `tilt` as on the lyrics page;
    /// `live` for singing to an audience: the next line comes early and is counted in.
    pub mode: String,
    /// Fill the line word by word instead of all at once.
    pub words: bool,
    pub vertical: bool,
    /// `left`, `center` or `right`.
    pub align: String,
    /// Empty for the font of the program.
    pub font: String,
    pub size: u16,
    /// Distance of the rows.
    pub gap: u16,
    /// Colours as #RRGGBB. An empty one for sung words is the accent of the theme.
    pub color: String,
    pub played: String,
    pub shadow: String,
    /// Fills the window, for programs that take a colour out of a recording. Empty for none.
    pub backdrop: String,
    /// 10 to 100.
    pub opacity: u8,
    /// Length of the window along the text.
    pub width: u16,
    /// Corner on the screen, absent for the usual place.
    pub place: Option<(i32, i32)>,
}
impl Default for DesktopLyricDto {
    fn default() -> Self {
        Self {
            locked: false,
            on_top: true,
            raise: false,
            taskbar: false,
            fullscreen_hide: true,
            pause_fade: true,
            pause_hide: false,
            hover_fade: false,
            inside: true,
            mode: "double".into(),
            words: true,
            vertical: false,
            align: "center".into(),
            font: String::new(),
            size: 30,
            gap: 15,
            color: "#FFFFFF".into(),
            played: String::new(),
            shadow: "#000000".into(),
            backdrop: String::new(),
            opacity: 95,
            width: 760,
            place: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum DesktopLyricAction {
    Show { on: bool },
    /// Any of the fields of `DesktopLyricDto`.
    Set { settings: serde_json::Value },
    /// Usual size and place.
    ResetWindow,
    Reset,
}
