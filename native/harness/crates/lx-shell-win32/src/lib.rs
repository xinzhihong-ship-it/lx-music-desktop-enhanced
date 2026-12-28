//! Ultra-light Windows Native Win32 + GDI+ UI Shell Plugin (`lx-shell-win32`).
//!
//! Only sandboxed HTML blocks load WebView2. The native shell renders directly from `lx-kernel::Kernel::snapshot()`
//! with double-buffered GDI+ vector shapes, crisp DPI-aware typography, and live
//! plugin hot-swapping. On non-Windows targets this crate compiles cleanly as a stub.

use lx_kernel::Kernel;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct Win32LaunchOptions {
    pub initial_view: String,
    pub web_url: Option<String>,
    pub screenshot_path: Option<PathBuf>,
    pub initial_preset: Option<String>,
    /// How long to keep drawing before the screenshot is taken.
    pub screenshot_wait: std::time::Duration,
    /// Links, songs and folders to open.
    pub open: Vec<String>,
    /// Begin in the tray.
    pub hidden: bool,
    /// Begin in the tray and open the page in a browser.
    pub browser: bool,
}

impl Default for Win32LaunchOptions {
    fn default() -> Self {
        Self {
            initial_view: "music".into(),
            web_url: None,
            screenshot_path: None,
            initial_preset: None,
            screenshot_wait: Default::default(),
            open: Vec::new(),
            hidden: false,
            browser: false,
        }
    }
}

#[cfg(windows)]
mod win32_app;

/// Asks whether to use this window or the page in a browser: `browser` and whether to keep the choice.
/// `None` when the question was closed.
#[cfg(windows)]
pub fn ask_start(theme: lx_contract::ThemeTokens, language: &std::sync::Arc<lx_contract::LanguageDto>) -> Option<(bool, bool)> {
    win32_app::ask(theme, language)
}
#[cfg(not(windows))]
pub fn ask_start(_: lx_contract::ThemeTokens, _: &std::sync::Arc<lx_contract::LanguageDto>) -> Option<(bool, bool)> {
    Some((false, false))
}

/// A window with the same library is open already and took over `lines`: links, files or commands.
#[cfg(windows)]
pub fn hand_over(lines: &[String]) -> bool {
    win32_app::hand_over(lines)
}
#[cfg(not(windows))]
pub fn hand_over(_: &[String]) -> bool {
    false
}

/// Shows the window of the running player, for the page in a browser.
#[cfg(windows)]
pub fn bring() -> bool {
    win32_app::bring()
}

/// Ends the window and with it the program, from any thread.
pub fn quit() {
    #[cfg(windows)]
    win32_app::end();
}

#[cfg(windows)]
pub fn run_win32_shell(
    kernel: Arc<Mutex<Kernel>>,
    opts: Win32LaunchOptions,
) -> Result<(), String> {
    win32_app::run(kernel, opts)
}

#[cfg(not(windows))]
pub fn run_win32_shell(
    _kernel: Arc<Mutex<Kernel>>,
    _opts: Win32LaunchOptions,
) -> Result<(), String> {
    Err("lx-shell-win32 仅用于 Windows 平台；在 macOS/Linux/Docker 请使用 --web 壳或对应平台原生壳。".into())
}
