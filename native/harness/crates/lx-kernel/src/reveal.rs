//! Shows where a plugin lies, in the file manager of the computer the player runs on.
use crate::{security::is_safe_plugin_relpath, Kernel};
use std::path::{Path, PathBuf};

impl Kernel {
    /// The file of a plugin. Those that are compiled in have none: then it is the program itself.
    pub fn plugin_place(&self, id: &str) -> Result<(PathBuf, bool), String> {
        let m = &self.records.get(id).ok_or("插件不存在")?.manifest;
        let files = [m.config["script_file"].as_str(), m.config["font_file"].as_str(), m.source_path.as_deref()];
        let own = files.into_iter().flatten().filter(|rel| is_safe_plugin_relpath(rel)).map(|rel| self.plugins_dir.join(rel)).find(|p| p.is_file());
        if let Some(path) = own {
            return Ok((std::path::absolute(&path).unwrap_or(path), true));
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        // Not into the inside of an app of macOS.
        let app = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf);
        Ok((app.unwrap_or(exe), false))
    }
    pub(crate) fn reveal_plugin(&self, id: &str) -> Result<String, String> {
        let (path, own) = self.plugin_place(id)?;
        show(&path)?;
        let name = &self.records[id].manifest.name;
        Ok(if own { "ok".into() } else { format!("「{name}」编译在播放器里，没有单独的文件，已打开播放器所在的位置。点「编辑」会生成一份可以修改的配置文件") })
    }
}

/// Opens the folder of a file, with the file marked in it.
pub fn show(path: &Path) -> Result<(), String> {
    // For tests, which must not open windows.
    if let Some(file) = std::env::var_os("LX_REVEAL_FILE") {
        return std::fs::write(file, path.to_string_lossy().as_bytes()).map_err(|e| e.to_string());
    }
    let failed = |e: std::io::Error| format!("打不开文件夹：{e}。位置：{}", path.display());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let path = path.to_string_lossy().replace('/', "\\");
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().map(drop).map_err(failed)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open").arg("-R").arg(path).status().map_err(failed).and_then(|s| if s.success() { Ok(()) } else { Err(format!("打不开访达。位置：{}", path.display())) })
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return Err(format!("这台电脑没有桌面环境。位置：{}", path.display()));
        }
        std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn().map(drop).map_err(failed)
    }
}
