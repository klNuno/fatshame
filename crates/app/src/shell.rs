//! Hands a path to the OS file manager.

use std::path::Path;
use std::process::Command;

/// Opens the file manager on `path`: selected in its folder on Windows, the
/// folder itself (or a file's folder) elsewhere.
pub fn reveal(path: &Path, is_dir: bool) {
    #[cfg(windows)]
    {
        let _ = is_dir;
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path.as_os_str());
        let _ = Command::new("explorer").arg(arg).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = is_dir;
        let _ = Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if is_dir { path } else { path.parent().unwrap_or(path) };
        let _ = Command::new("xdg-open").arg(target).spawn();
    }
}
