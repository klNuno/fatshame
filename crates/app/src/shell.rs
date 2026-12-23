//! Hands a path to the OS file manager or the clipboard.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

/// Opens the file manager on `path`: selected in its folder on Windows, the
/// folder itself (or a file's folder) elsewhere.
pub fn reveal(path: &Path, is_dir: bool) {
    #[cfg(windows)]
    {
        let _ = is_dir;
        // By its full path: a bare name is searched in this exe's folder
        // first, where anyone could drop an explorer.exe.
        let Some(exe) = windows_dir().map(|dir| explorer_exe(&dir)) else { return };
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path.as_os_str());
        let _ = Command::new(exe).arg(arg).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = is_dir;
        let _ = Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // The file manager's D-Bus interface selects the item in its
        // folder (Nautilus, Dolphin, Nemo, Thunar and others answer it);
        // without one, the folder opens. On a thread: the call waits for
        // the bus. A URI needs an absolute path (`--scan docs`).
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        std::thread::spawn(move || {
            let shown = Command::new("dbus-send")
                .args([
                    "--session",
                    "--print-reply",
                    "--dest=org.freedesktop.FileManager1",
                    "--type=method_call",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowItems",
                ])
                .arg(format!("array:string:{}", file_uri(&path)))
                .arg("string:")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !shown {
                let target = if is_dir { path.as_path() } else { path.parent().unwrap_or(&path) };
                let _ = Command::new("xdg-open").arg(target).spawn();
            }
        });
    }
}

/// A `file://` URI for an absolute path, its bytes percent-encoded except
/// the unreserved ones and `/`. A comma would split dbus-send's array.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn file_uri(path: &Path) -> String {
    #[cfg(unix)]
    let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(not(unix))]
    let bytes = path.to_string_lossy().into_owned().into_bytes();
    let mut out = String::from("file://");
    for b in bytes {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Opens System Settings on Privacy & Security > Full Disk Access.
#[cfg(target_os = "macos")]
pub fn open_full_disk_access() {
    let _ = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        .spawn();
}

#[cfg(not(target_os = "macos"))]
pub fn open_full_disk_access() {}

/// Puts a path on the clipboard: on Windows as its own UTF-16, so a name
/// that is not valid Unicode pastes as the file system holds it; as text
/// elsewhere, or when the clipboard is busy.
pub fn copy_path(ctx: &egui::Context, path: &Path) {
    #[cfg(windows)]
    if copy_wide(path) {
        return;
    }
    ctx.copy_text(path.display().to_string());
}

/// `CF_UNICODETEXT` straight from the path's code units. False when the
/// clipboard could not be opened or filled.
#[cfg(windows)]
fn copy_wide(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    const CF_UNICODETEXT: u32 = 13;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: a fresh movable block of the text's size, written while
    // locked; the clipboard owns it once SetClipboardData succeeds, and it
    // is freed here on every other way out.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if mem.is_null() {
            return false;
        }
        let dst = GlobalLock(mem);
        if dst.is_null() {
            GlobalFree(mem);
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst.cast::<u16>(), wide.len());
        GlobalUnlock(mem);
        // Owned by our window (the one just clicked): with a null owner,
        // EmptyClipboard makes SetClipboardData fail, as documented.
        if OpenClipboard(GetActiveWindow()) == 0 {
            GlobalFree(mem);
            return false;
        }
        let done = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, mem).is_null();
        CloseClipboard();
        if !done {
            GlobalFree(mem);
        }
        done
    }
}

/// The system Windows folder (`C:\Windows`), from the API, not from a
/// variable the caller could set.
#[cfg(windows)]
fn windows_dir() -> Option<String> {
    use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
    let mut buf = [0u16; 260];
    // SAFETY: the buffer and its length match.
    let n = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    String::from_utf16(&buf[..n]).ok()
}

/// `explorer.exe` in the Windows folder `dir`.
#[cfg_attr(not(windows), allow(dead_code))]
fn explorer_exe(dir: &str) -> String {
    format!("{}\\explorer.exe", dir.trim_end_matches('\\'))
}

/// Starts this exe again elevated, on a scan of `scan`, through the UAC
/// prompt. False when it did not start (refused at the prompt, or no UAC).
#[cfg(windows)]
pub fn relaunch_elevated(scan: Option<&Path>) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let Ok(exe) = std::env::current_exe() else { return false };
    let args = relaunch_args(std::env::args_os().skip(1), scan);
    // UTF-16 end to end: an argument may hold unpaired surrogates.
    let mut params = command_line(args.into_iter().map(|a| a.encode_wide().collect()));
    params.push(0);
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let verb = wide("runas".as_ref());
    let file = wide(exe.as_os_str());
    let dir = std::env::current_dir().map(|d| wide(d.as_os_str())).unwrap_or_else(|_| vec![0]);
    // SAFETY: every string is NUL-terminated and lives across the call.
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), dir.as_ptr(), SW_SHOWNORMAL)
    };
    // Above 32 is success; ERROR_CANCELLED (the prompt refused) is below.
    code as usize > 32
}

#[cfg(not(windows))]
pub fn relaunch_elevated(_scan: Option<&Path>) -> bool {
    false
}

/// The arguments of the elevated run: this one's, its scan replaced by
/// `scan` when a folder is in view.
#[cfg_attr(not(windows), allow(dead_code))]
fn relaunch_args(args: impl Iterator<Item = OsString>, scan: Option<&Path>) -> Vec<OsString> {
    let mut out: Vec<OsString> = args.collect();
    if let Some(scan) = scan {
        if let Some(i) = out.iter().position(|a| a == "--scan") {
            out.drain(i..(i + 2).min(out.len()));
        }
        out.extend(["--scan".into(), scan.into()]);
    }
    out
}

const BACKSLASH: u16 = b'\\' as u16;
const QUOTE: u16 = b'"' as u16;
const SPACE: u16 = b' ' as u16;
const TAB: u16 = b'\t' as u16;

/// Arguments joined into one Windows command line, without the final NUL.
#[cfg_attr(not(windows), allow(dead_code))]
fn command_line(args: impl Iterator<Item = Vec<u16>>) -> Vec<u16> {
    let mut out = Vec::new();
    for (i, arg) in args.enumerate() {
        if i > 0 {
            out.push(SPACE);
        }
        out.extend(quote(&arg));
    }
    out
}

/// One argument quoted for a Windows command line (`CommandLineToArgvW`
/// rules: backslashes double only before a quote), on UTF-16 code units so
/// any argument Windows gave us goes back unchanged.
#[cfg_attr(not(windows), allow(dead_code))]
fn quote(arg: &[u16]) -> Vec<u16> {
    if !arg.is_empty() && !arg.iter().any(|&c| c == SPACE || c == TAB || c == QUOTE) {
        return arg.to_vec();
    }
    let mut out = vec![QUOTE];
    let mut slashes = 0;
    for &c in arg {
        if c == BACKSLASH {
            slashes += 1;
            continue;
        }
        let n = if c == QUOTE { slashes * 2 + 1 } else { slashes };
        out.extend(std::iter::repeat_n(BACKSLASH, n));
        slashes = 0;
        out.push(c);
    }
    out.extend(std::iter::repeat_n(BACKSLASH, slashes * 2));
    out.push(QUOTE);
    out
}

#[cfg(test)]
mod tests {
    use super::{command_line, explorer_exe, file_uri, quote, relaunch_args};
    use std::path::Path;

    #[test]
    fn the_elevated_run_scans_the_folder_in_view() {
        let run = |args: &[&str], scan: Option<&str>| {
            let out = relaunch_args(args.iter().map(|a| a.into()), scan.map(Path::new));
            out.into_iter().map(|a| a.into_string().unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(run(&[], Some("C:\\")), ["--scan", "C:\\"]);
        assert_eq!(run(&["--scan", "D:\\", "--lang", "fr"], Some("C:\\")), ["--lang", "fr", "--scan", "C:\\"]);
        assert_eq!(run(&["--scan"], None), ["--scan"]);
    }

    #[test]
    fn file_uris_escape_what_a_uri_or_dbus_send_would_split() {
        let uri = file_uri(Path::new("/home/me/My Files,v2/été.txt"));
        assert_eq!(uri, "file:///home/me/My%20Files%2Cv2/%C3%A9t%C3%A9.txt");
    }

    fn q(s: &str) -> String {
        String::from_utf16(&quote(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }

    #[test]
    fn unpaired_surrogates_survive_the_relaunch() {
        // "D\u{D800} E", invalid UTF-16 a Windows path can hold.
        let odd = vec![0x44, 0xD800, 0x20, 0x45];
        let line = command_line([vec![0x2D, 0x2D, 0x73], odd].into_iter());
        assert_eq!(line, vec![0x2D, 0x2D, 0x73, 0x20, 0x22, 0x44, 0xD800, 0x20, 0x45, 0x22]);
    }

    #[test]
    fn explorer_is_launched_by_its_absolute_system_path() {
        assert_eq!(explorer_exe("C:\\Windows"), "C:\\Windows\\explorer.exe");
        assert_eq!(explorer_exe("C:\\Windows\\"), "C:\\Windows\\explorer.exe");
    }

    #[test]
    fn quotes_like_command_line_to_argv() {
        assert_eq!(q("--scan"), "--scan");
        assert_eq!(q("C:\\"), "C:\\");
        assert_eq!(q("C:\\My Files\\"), "\"C:\\My Files\\\\\"");
        assert_eq!(q("a \"b\""), "\"a \\\"b\\\"\"");
        assert_eq!(q(""), "\"\"");
    }
}
