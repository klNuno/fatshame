//! Moves a file or a folder to the system's trash: the Recycle Bin on
//! Windows, the Trash on macOS, the freedesktop.org one elsewhere. Never
//! deletes anything itself, and leaves alone what the system lives on.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

/// How a move ended.
#[derive(Debug, PartialEq)]
pub enum Moved {
    Done,
    /// The user said no to a question the system asked.
    #[cfg_attr(not(windows), allow(dead_code))]
    Cancelled,
    /// The disk no longer holds what the scan saw there.
    Changed,
    /// Links lead there to something the system needs.
    Kept,
    /// The system's trash cannot be handed this name.
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    BadName,
    /// The system's own words; empty when it gave none.
    Failed(String),
}

/// A move on its way, on a thread of its own: another disk can be slow.
pub struct Move(Option<JoinHandle<Moved>>);

impl Move {
    pub fn start(path: PathBuf, is_dir: bool) -> Move {
        let owner = owner();
        Move(Some(std::thread::spawn(move || run(&path, is_dir, owner))))
    }

    /// How it ended, once it has.
    pub fn take(&mut self) -> Option<Moved> {
        if !self.0.as_ref()?.is_finished() {
            return None;
        }
        Some(self.0.take()?.join().unwrap_or_else(|_| Moved::Failed("internal error".into())))
    }
}

/// The window the system's own questions belong to: only Windows asks any.
fn owner() -> usize {
    #[cfg(windows)]
    return system::owner();
    #[cfg(not(windows))]
    0
}

fn run(path: &Path, is_dir: bool, owner: usize) -> Moved {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() == is_dir => {}
        _ => return Moved::Changed,
    }
    if leads_to_kept(path) {
        return Moved::Kept;
    }
    let moved = system::to_trash(path, is_dir, owner);
    // What counts is what the disk holds now, whatever was answered: not
    // the item, but still the folder it was in, or the disk itself left.
    let gone = std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && path.parent().is_some_and(|p| std::fs::symlink_metadata(p).is_ok());
    match moved {
        _ if gone => Moved::Done,
        Moved::Done => Moved::Failed(String::new()),
        other => other,
    }
}

/// The paths the system lives on.
struct Guard {
    /// These, all they hold, and the folders above them.
    whole: Vec<PathBuf>,
    /// These and the folders above them; what they hold may go.
    alone: Vec<PathBuf>,
}

impl Guard {
    fn covers(&self, path: &Path) -> bool {
        self.whole.iter().any(|g| within(path, g)) || self.whole.iter().chain(&self.alone).any(|g| within(g, path))
    }

    /// With the places its paths lead to once links are followed.
    fn followed(mut self) -> Guard {
        for paths in [&mut self.whole, &mut self.alone] {
            let real: Vec<PathBuf> = paths.iter().filter_map(|p| p.canonicalize().ok()).collect();
            paths.extend(real);
        }
        self
    }
}

/// `path` is `dir` or lies in it, in any case where the system ignores it.
fn within(path: &Path, dir: &Path) -> bool {
    let mut parts = path.components();
    dir.components().all(|d| {
        parts.next().is_some_and(|p| {
            if cfg!(any(windows, target_os = "macos")) {
                p.as_os_str().to_string_lossy().to_lowercase() == d.as_os_str().to_string_lossy().to_lowercase()
            } else {
                p == d
            }
        })
    })
}

/// The system or this user's session needs `path`: it is not to be moved.
/// Goes by the path alone and never waits for a disk.
pub fn protected(path: &Path) -> bool {
    // A root, or a path the rules below could not judge.
    path.parent().is_none() || !path.is_absolute() || system::guard(path).covers(path)
}

/// `path` with the links above it followed. Not `path` itself when it is
/// one: only the link moves.
fn real(path: &Path) -> std::io::Result<PathBuf> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return Err(std::io::ErrorKind::InvalidInput.into()) };
    Ok(parent.canonicalize()?.join(name))
}

/// `protected`, for where `path` really is.
fn leads_to_kept(path: &Path) -> bool {
    // Some disks cannot tell: `protected` had its say on them.
    real(path).is_ok_and(|p| system::guard(&p).followed().covers(&p))
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    pub fn owner() -> usize {
        // SAFETY: no arguments; a null window is a valid owner.
        unsafe { GetForegroundWindow() as usize }
    }

    pub fn guard(path: &Path) -> Guard {
        let mut whole: Vec<PathBuf> = var("WINDIR").into_iter().collect();
        let mut alone: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "PUBLIC", "USERPROFILE", "APPDATA", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(var)
            .collect();
        // Any drive may hold a system: the one looked at has no variables.
        if let Some(root) = path.ancestors().last() {
            let system = ["Windows", "$Recycle.Bin", "System Volume Information", "Recovery", "Boot", "EFI", "$WinREAgent"];
            let files = ["pagefile.sys", "hiberfil.sys", "swapfile.sys", "bootmgr", "BOOTNXT"];
            whole.extend(system.into_iter().chain(files).map(|n| root.join(n)));
            whole.extend(["ProgramData\\Microsoft", "Users\\Default"].map(|n| root.join(n)));
            let users = root.join("Users");
            alone.extend(["Program Files", "Program Files (x86)", "ProgramData"].map(|n| root.join(n)));
            // An administrator reaches everybody's folder.
            for home in path.ancestors().filter(|a| a.parent().is_some_and(|p| within(p, &users) && within(&users, p))) {
                alone.extend(["", "NTUSER.DAT", "AppData\\Local", "AppData\\Roaming"].map(|n| home.join(n)));
            }
            alone.push(users);
        }
        Guard { whole, alone }
    }

    pub fn to_trash(path: &Path, _: bool, owner: usize) -> Moved {
        // The shell reads "a. " as "a" and stops at 260 characters: such a
        // name would reach another file, or none.
        let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
        if from.len() >= 260 || from.contains(&0) || !std::path::absolute(path).is_ok_and(|p| p.as_os_str() == path.as_os_str()) {
            return Moved::BadName;
        }
        // A list of one path, ended by an empty one.
        from.extend([0, 0]);
        // It warns by itself before it destroys what no bin can hold.
        let mut op = SHFILEOPSTRUCTW {
            hwnd: owner as _,
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            pTo: std::ptr::null(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING) as u16,
            fAnyOperationsAborted: 0,
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: std::ptr::null(),
        };
        // SAFETY: `op` and the list it points to outlive the call; COM is
        // set up on this thread and torn down once per success.
        let code = unsafe {
            let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            let code = SHFileOperationW(&mut op);
            if com >= 0 {
                CoUninitialize();
            }
            code
        };
        match code {
            _ if op.fAnyOperationsAborted != 0 => Moved::Cancelled,
            0 => Moved::Done,
            // Under this, the codes are Windows' own.
            code if code < 0x70 => Moved::Failed(std::io::Error::from_raw_os_error(code).to_string()),
            code => Moved::Failed(format!("SHFileOperation 0x{code:X}")),
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    pub fn guard(_: &Path) -> Guard {
        let mut whole: Vec<PathBuf> = ["/System", "/usr", "/bin", "/sbin", "/dev", "/private/etc", "/private/var/db", "/private/var/vm", "/Library/Apple"].map(Into::into).into();
        let mut alone: Vec<PathBuf> = ["/Applications", "/Library", "/Users", "/Volumes", "/opt", "/private/var", "/private/tmp"].map(Into::into).into();
        if let Some(home) = var("HOME") {
            whole.push(home.join(".Trash"));
            alone.push(home.join("Library"));
        }
        Guard { whole, alone }
    }

    pub fn to_trash(path: &Path, is_dir: bool, _: usize) -> Moved {
        let Some(name) = path.to_str() else { return Moved::BadName };
        let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(name), is_dir);
        match NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None) {
            Ok(()) => Moved::Done,
            Err(e) => Moved::Failed(e.localizedDescription().to_string()),
        }
    }
}

/// The freedesktop.org Trash specification, 1.0.
#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use super::*;
    use std::ffi::{OsStr, OsString};
    use std::fs::{self, DirBuilder, OpenOptions};
    use std::io::{self, ErrorKind, Write};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    fn data_home() -> Option<PathBuf> {
        var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))
    }

    pub fn guard(path: &Path) -> Guard {
        let mut whole: Vec<PathBuf> =
            ["/bin", "/sbin", "/lib", "/lib32", "/lib64", "/usr", "/boot", "/etc", "/dev", "/proc", "/sys", "/run", "/var/lib", "/snap", "/nix"].map(Into::into).into();
        let mut alone: Vec<PathBuf> = ["/home", "/root", "/opt", "/srv", "/mnt", "/media", "/tmp"].map(Into::into).into();
        // Removable drives mount there.
        whole.retain(|w| w != Path::new("/run") || !path.starts_with("/run/media"));
        if let Some(home) = var("HOME") {
            alone.extend([".config", ".local/share", ".local/bin", ".ssh"].map(|n| home.join(n)));
        }
        whole.extend(data_home().map(|d| d.join("Trash")));
        // The trash of another disk, at its top.
        let bin = |a: &&Path| a.file_name().is_some_and(|n| n == ".Trash" || n.as_bytes().starts_with(b".Trash-"));
        whole.extend(path.ancestors().filter(bin).map(Path::to_path_buf));
        Guard { whole, alone }
    }

    pub fn to_trash(path: &Path, _: bool, _: usize) -> Moved {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        match move_to(path, data_home().map(|d| d.join("Trash")), uid) {
            Ok(()) => Moved::Done,
            Err(e) => Moved::Failed(e.to_string()),
        }
    }

    /// Into `home`, the user's trash, when it is on the same file system,
    /// else into the one at the top of the disk holding `path`.
    pub fn move_to(path: &Path, home: Option<PathBuf>, uid: u32) -> io::Result<()> {
        // The disk and its top are those the item is on, past any link.
        let path = real(path)?;
        let dev = fs::symlink_metadata(&path)?.dev();
        if let Some(home) = home {
            folder(&home)?;
            if fs::metadata(&home)?.dev() == dev {
                match put(&home, &path, &path) {
                    // One device mounted twice: no rename from one to the other.
                    Err(e) if e.kind() == ErrorKind::CrossesDevices => {}
                    done => return done,
                }
            }
        }
        let top = path.ancestors().skip(1).take_while(|a| fs::symlink_metadata(a).is_ok_and(|m| m.dev() == dev)).last();
        let top = top.ok_or(ErrorKind::CrossesDevices)?;
        let from = path.strip_prefix(top).unwrap_or(&path);
        // A shared one the administrator made, a sticky folder and no link.
        let shared = top.join(".Trash");
        if fs::symlink_metadata(&shared).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0) {
            let own = shared.join(uid.to_string());
            if folder(&own).is_ok() && put(&own, &path, from).is_ok() {
                return Ok(());
            }
        }
        let own = top.join(format!(".Trash-{uid}"));
        folder(&own)?;
        // Another user must not have planted it.
        let m = fs::symlink_metadata(&own)?;
        if !m.is_dir() || m.uid() != uid {
            return Err(ErrorKind::PermissionDenied.into());
        }
        put(&own, &path, from)
    }

    fn folder(dir: &Path) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }

    /// Notes where `path` came from (`from`), then renames it into `trash`.
    fn put(trash: &Path, path: &Path, from: &Path) -> io::Result<()> {
        let (info, held) = (trash.join("info"), trash.join("files"));
        folder(&info)?;
        folder(&held)?;
        let name = path.file_name().ok_or(ErrorKind::InvalidInput)?.as_bytes();
        // Room for a number and ".trashinfo" in the 255 bytes of a name.
        let name = &name[..name.len().min(230)];
        for n in 1u32.. {
            let mut name: OsString = OsStr::from_bytes(name).to_owned();
            if n > 1 {
                name.push(format!(".{n}"));
            }
            let mut note = info.join(&name).into_os_string();
            note.push(".trashinfo");
            // Creating the note takes the name: two programs never share one.
            let mut file = match OpenOptions::new().write(true).create_new(true).open(&note) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                file => file?,
            };
            let target = held.join(&name);
            let taken = fs::symlink_metadata(&target).is_ok();
            let moved = if taken {
                Err(ErrorKind::AlreadyExists.into())
            } else {
                file.write_all(&note_text(from)).and_then(|()| fs::rename(path, &target))
            };
            if moved.is_err() {
                let _ = fs::remove_file(&note);
            }
            if !taken {
                return moved;
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    fn note_text(from: &Path) -> Vec<u8> {
        let mut out = b"[Trash Info]\nPath=".to_vec();
        for &b in from.as_os_str().to_owned().into_vec().iter() {
            if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
                out.push(b);
            } else {
                out.extend(format!("%{b:02X}").bytes());
            }
        }
        // SAFETY: both calls only write to the buffers they are handed.
        let t = unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut t: libc::tm = std::mem::zeroed();
            libc::localtime_r(&now, &mut t);
            t
        };
        let date = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec);
        out.extend(format!("\nDeletionDate={date}\n").bytes());
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn what_goes_to_the_trash_can_come_back() {
            let base = std::env::temp_dir().join(format!("fatshame-bin-{}", std::process::id()));
            let trash = base.join("data/Trash");
            let work = base.join("work");
            for round in ["first", "second"] {
                fs::create_dir_all(work.join("a dir é/inner")).unwrap();
                fs::write(work.join("a dir é/inner/f"), round).unwrap();
                move_to(&work.join("a dir é"), Some(trash.clone()), 1000).unwrap();
                assert!(!work.join("a dir é").exists());
            }
            // Both are there, whole, under names of their own.
            assert_eq!(fs::read_to_string(trash.join("files/a dir é/inner/f")).unwrap(), "first");
            assert_eq!(fs::read_to_string(trash.join("files/a dir é.2/inner/f")).unwrap(), "second");
            let note = fs::read_to_string(trash.join("info/a dir é.2.trashinfo")).unwrap();
            let path = note.lines().find_map(|l| l.strip_prefix("Path=")).unwrap();
            assert!(note.starts_with("[Trash Info]\n") && path.ends_with("/work/a%20dir%20%C3%A9"), "{note}");
            let date = note.lines().find_map(|l| l.strip_prefix("DeletionDate=")).unwrap();
            assert!(date.len() == 19 && date.as_bytes()[10] == b'T', "{date}");
            // A name too long for its note, and one already in `files` alone.
            let long = "x".repeat(250);
            fs::write(work.join(&long), "").unwrap();
            move_to(&work.join(&long), Some(trash.clone()), 1000).unwrap();
            fs::write(trash.join("files/f"), "kept").unwrap();
            fs::write(work.join("f"), "new").unwrap();
            move_to(&work.join("f"), Some(trash.clone()), 1000).unwrap();
            assert_eq!(fs::read_to_string(trash.join("files/f")).unwrap(), "kept");
            assert_eq!(fs::read_to_string(trash.join("files/f.2")).unwrap(), "new");
            assert!(!trash.join("info/f.trashinfo").exists(), "a note for a file it does not hold");
            fs::remove_dir_all(&base).unwrap();
        }

        /// Through a link to another disk: the trash at the top of that disk.
        #[test]
        fn a_link_to_another_disk_leads_to_the_trash_of_that_disk() {
            let name = format!("fatshame-disk-{}", std::process::id());
            let (base, disk) = (std::env::temp_dir().join(&name), Path::new("/dev/shm"));
            fs::create_dir_all(&base).unwrap();
            if !fs::metadata(disk).is_ok_and(|m| m.dev() != fs::metadata(&base).unwrap().dev()) {
                return fs::remove_dir_all(&base).unwrap();
            }
            let there = disk.join(&name);
            fs::create_dir_all(there.join("sub")).unwrap();
            let (near, deep) = (format!("{name}-near"), format!("{name}-deep"));
            fs::write(there.join(&near), "near").unwrap();
            fs::write(there.join("sub").join(&deep), "deep").unwrap();
            std::os::unix::fs::symlink(&there, base.join("way")).unwrap();
            // SAFETY: getuid has no preconditions.
            let uid = unsafe { libc::getuid() };
            let moved = [base.join("way").join(&near), base.join("way/sub").join(&deep)].map(|p| move_to(&p, Some(base.join("Trash")), uid).map_err(|e| e.to_string()));
            let bin = disk.join(format!(".Trash-{uid}"));
            let notes = [&near, &deep].map(|n| fs::read_to_string(bin.join(format!("info/{n}.trashinfo"))).unwrap_or_default());
            for n in [&near, &deep] {
                let _ = fs::remove_file(bin.join("files").join(n));
                let _ = fs::remove_file(bin.join(format!("info/{n}.trashinfo")));
            }
            // Only if nothing else is in it.
            let _ = ["files", "info", ""].map(|d| fs::remove_dir(bin.join(d)));
            fs::remove_dir_all(&there).unwrap();
            fs::remove_dir_all(&base).unwrap();
            assert_eq!(moved, [Ok(()), Ok(())]);
            assert!(notes[0].contains(&format!("Path={name}/{near}\n")) && notes[1].contains(&format!("Path={name}/sub/{deep}\n")), "{notes:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_and_the_home_folder_stay() {
        let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).expect("a home folder");
        assert!(protected(&home) && protected(home.parent().unwrap()));
        assert!(!protected(&home.join("Downloads/old.iso")));
        let (kept, free): (&[&str], &[&str]) = if cfg!(windows) {
            (
                &["C:\\", "c:\\windows", "C:\\Windows\\System32\\drivers", "D:\\Windows\\x", "C:\\Users", "D:\\Program Files", "C:\\pagefile.sys", "E:\\$RECYCLE.BIN\\x", "docs",
                  "C:\\Users\\Default\\x", "c:\\users\\Somebody", "D:\\Users\\Somebody\\AppData\\Local", "C:\\ProgramData\\Microsoft\\x"],
                &["C:\\Program Files\\Old game", "D:\\Games", "C:\\windows.old.zip", "C:\\Users\\Public\\Videos\\a.mp4", "C:\\Users\\Somebody\\Videos", "C:\\ProgramData\\Old app"],
            )
        } else if cfg!(target_os = "macos") {
            (&["/", "/System/Library/x", "/system", "/Library", "/Applications", "/Volumes", "docs"], &["/Applications/Old.app", "/Library/Caches/x", "/Volumes/usb/a.mp4"])
        } else {
            (
                &["/", "/usr/bin/env", "/etc", "/var", "/home", "/mnt", "/mnt/disk/.Trash-1000/files/x", "docs"],
                &["/opt/game", "/mnt/disk/film.mkv", "/var/log/old.log", "/run/media/me/usb/x", "/usrlocal"],
            )
        };
        kept.iter().for_each(|p| assert!(protected(Path::new(p)), "{p} may go"));
        free.iter().for_each(|p| assert!(!protected(Path::new(p)), "{p} is held back"));
    }

    /// A path through a link names a kept folder in other words.
    #[test]
    #[cfg(unix)]
    fn a_link_does_not_lead_around_the_guard() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().canonicalize().unwrap().join(format!("fatshame-link-{}", std::process::id()));
        let home = base.join("home");
        std::fs::create_dir_all(home.join("me")).unwrap();
        symlink("/usr", base.join("way")).unwrap();
        symlink(&home, base.join("people")).unwrap();
        assert!(leads_to_kept(&base.join("way/bin")), "/usr/bin may go");
        // The link itself goes alone.
        assert!(!leads_to_kept(&base.join("way")));
        assert!(!leads_to_kept(&home.join("me")));
        // The kept folder is the one named through a link: home on another disk.
        let guard = Guard { whole: Vec::new(), alone: vec![base.join("people/me")] }.followed();
        assert!(guard.covers(&home.join("me")) && guard.covers(&base.join("people/me")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// The same, down to the move: nothing leaves.
    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn what_a_link_leads_to_is_not_moved() {
        let base = std::env::temp_dir().join(format!("fatshame-led-{}", std::process::id()));
        let kept = base.join(".Trash-1/files");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("x"), "x").unwrap();
        std::os::unix::fs::symlink(&kept, base.join("way")).unwrap();
        let moved = run(&base.join("way/x"), false, 0);
        assert!(kept.join("x").exists(), "moved: {moved:?}");
        assert_eq!(moved, Moved::Kept);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn what_is_no_longer_there_or_changed_kind_is_not_touched() {
        let file = std::env::temp_dir().join(format!("fatshame-kind-{}", std::process::id()));
        assert_eq!(run(&file, false, owner()), Moved::Changed);
        std::fs::write(&file, "x").unwrap();
        assert_eq!(run(&file, true, owner()), Moved::Changed);
        assert!(file.exists());
        std::fs::remove_file(&file).unwrap();
    }

    /// Puts a file in the trash of the machine it runs on, for real.
    #[test]
    #[ignore = "fills the real trash"]
    fn the_systems_own_trash_takes_a_file_and_a_folder() {
        let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).expect("a home folder");
        let dir = home.join(format!("fatshame-trash-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::write(dir.join("folder/inside.txt"), "x").unwrap();
        std::fs::write(dir.join("a file.txt"), "x").unwrap();
        for (name, is_dir) in [("a file.txt", false), ("folder", true)] {
            assert_eq!(run(&dir.join(name), is_dir, owner()), Moved::Done, "{name}");
            assert!(!dir.join(name).exists());
        }
        std::fs::remove_dir(&dir).unwrap();
    }
}
