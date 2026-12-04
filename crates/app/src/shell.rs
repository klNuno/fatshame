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

/// Starts this exe again elevated, with the same arguments, through the UAC
/// prompt. False when it did not start (refused at the prompt, or no UAC).
#[cfg(windows)]
pub fn relaunch_elevated() -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let Ok(exe) = std::env::current_exe() else { return false };
    let params = std::env::args_os().skip(1).map(|a| quote(&a.to_string_lossy())).collect::<Vec<_>>().join(" ");
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let verb = wide("runas".as_ref());
    let file = wide(exe.as_os_str());
    let params = wide(params.as_ref());
    let dir = std::env::current_dir().map(|d| wide(d.as_os_str())).unwrap_or_else(|_| vec![0]);
    // SAFETY: every string is NUL-terminated and lives across the call.
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), dir.as_ptr(), SW_SHOWNORMAL)
    };
    // Above 32 is success; ERROR_CANCELLED (the prompt refused) is below.
    code as usize > 32
}

#[cfg(not(windows))]
pub fn relaunch_elevated() -> bool {
    false
}

/// One argument quoted for a Windows command line (`CommandLineToArgvW`
/// rules: backslashes double only before a quote).
#[cfg_attr(not(windows), allow(dead_code))]
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                out.push('"');
                slashes = 0;
                continue;
            }
            _ => {}
        }
        if c != '\\' {
            out.extend(std::iter::repeat_n('\\', slashes));
            slashes = 0;
            out.push(c);
        }
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn quotes_like_command_line_to_argv() {
        assert_eq!(quote("--scan"), "--scan");
        assert_eq!(quote("C:\\"), "C:\\");
        assert_eq!(quote("C:\\My Files\\"), "\"C:\\My Files\\\\\"");
        assert_eq!(quote("a \"b\""), "\"a \\\"b\\\"\"");
        assert_eq!(quote(""), "\"\"");
    }
}
