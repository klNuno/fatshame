//! The drives the home screen offers, and which engine a scan of each will use.

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Drive {
    /// What a scan starts from: `C:\`, `/home`.
    pub path: PathBuf,
    /// The big name on the card: `C:`, `/home`.
    pub name: String,
    /// The volume label or the device.
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
}

/// Why a scan runs the fast engine or the walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineGuess {
    Fast,
    /// NTFS, but the process is not elevated.
    WalkNotAdmin,
    /// Not NTFS.
    WalkFileSystem,
    /// Not Windows.
    WalkOs,
}

impl Drive {
    pub fn engine(&self, admin: bool) -> EngineGuess {
        if !cfg!(windows) {
            EngineGuess::WalkOs
        } else if !self.fs.eq_ignore_ascii_case("ntfs") {
            EngineGuess::WalkFileSystem
        } else if admin {
            EngineGuess::Fast
        } else {
            EngineGuess::WalkNotAdmin
        }
    }
}

/// A full scan needs more than this process has, and the interface offers
/// it: elevation on Windows, Full Disk Access on macOS. Nothing on Linux,
/// where a GUI does not run as root.
pub fn needs_access(admin: bool) -> bool {
    #[cfg(windows)]
    return !admin;
    #[cfg(target_os = "macos")]
    return !admin && !full_disk_access();
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = admin;
        false
    }
}

/// The user's privacy database opens only with Full Disk Access.
#[cfg(target_os = "macos")]
fn full_disk_access() -> bool {
    let Some(home) = std::env::var_os("HOME") else { return true };
    std::fs::File::open(std::path::Path::new(&home).join("Library/Application Support/com.apple.TCC/TCC.db")).is_ok()
}

#[cfg(windows)]
pub fn is_admin() -> bool {
    // SAFETY: no arguments; returns a BOOL.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

#[cfg(not(windows))]
pub fn is_admin() -> bool {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(windows)]
pub fn list() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_REMOTE: u32 = 4;

    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let from_wide = |b: &[u16]| {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf16_lossy(&b[..end])
    };
    // SAFETY: plain query.
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let root_w = wide(&root);
        // SAFETY: root_w is NUL-terminated.
        let kind = unsafe { GetDriveTypeW(root_w.as_ptr()) };
        if !matches!(kind, DRIVE_REMOVABLE | DRIVE_FIXED | DRIVE_REMOTE) {
            continue;
        }
        let mut label = [0u16; 261];
        let mut fs = [0u16; 261];
        // SAFETY: buffers sized as passed; null optional outputs.
        let ok = unsafe {
            GetVolumeInformationW(
                root_w.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        if ok == 0 {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        // SAFETY: out pointers to locals.
        unsafe {
            GetDiskFreeSpaceExW(root_w.as_ptr(), std::ptr::null_mut(), &mut total, &mut free);
        }
        out.push(Drive {
            path: PathBuf::from(&root),
            name: format!("{letter}:"),
            label: from_wide(&label),
            fs: from_wide(&fs),
            total,
            free,
        });
    }
    out
}

/// The mounted volumes a person browses: the boot volume as `/` under its
/// name ("Macintosh HD"), disks and shares under `/Volumes`. The system's
/// own volumes (`/System/Volumes/*`) are flagged not to browse; the data
/// volume among them is scanned through `/`.
#[cfg(target_os = "macos")]
pub fn list() -> Vec<Drive> {
    const REAL: &[&str] = &["apfs", "hfs", "msdos", "exfat", "ntfs", "lifs", "ufs", "smbfs", "nfs", "afpfs", "webdav"];
    // SAFETY: a null buffer asks for the count only.
    let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if n <= 0 {
        return Vec::new();
    }
    // Room for a mount appearing between the two calls.
    // SAFETY: statfs is plain data; zeroed is a valid value.
    let mut stats: Vec<libc::statfs> = vec![unsafe { std::mem::zeroed() }; n as usize + 4];
    let bytes = (stats.len() * std::mem::size_of::<libc::statfs>()) as libc::c_int;
    // SAFETY: the buffer holds `bytes` bytes of statfs.
    let n = unsafe { libc::getfsstat(stats.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    if n <= 0 {
        return Vec::new();
    }
    stats.truncate(n as usize);
    let text = |chars: &[libc::c_char]| {
        let bytes: Vec<u8> = chars.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let mut out = Vec::new();
    for st in &stats {
        let fs = text(&st.f_fstypename);
        if st.f_flags & libc::MNT_DONTBROWSE as u32 != 0 || !REAL.contains(&fs.as_str()) {
            continue;
        }
        let mnt = text(&st.f_mntonname);
        let unit = u64::from(st.f_bsize);
        let (total, free) = (st.f_blocks * unit, st.f_bavail * unit);
        if total == 0 {
            continue;
        }
        let name = if mnt == "/" {
            boot_volume_name().unwrap_or_else(|| "/".to_owned())
        } else {
            mnt.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(&mnt).to_owned()
        };
        out.push(Drive { path: PathBuf::from(&mnt), name, label: mnt, fs, total, free });
    }
    // The boot volume first, then by name.
    out.sort_by(|a, b| (a.path != std::path::Path::new("/"), &a.name).cmp(&(b.path != std::path::Path::new("/"), &b.name)));
    out
}

/// The boot volume's name: the entry of `/Volumes` that links to `/`.
#[cfg(target_os = "macos")]
fn boot_volume_name() -> Option<String> {
    std::fs::read_dir("/Volumes").ok()?.flatten().find_map(|e| {
        let target = std::fs::read_link(e.path()).ok()?;
        (target == std::path::Path::new("/")).then(|| e.file_name().to_string_lossy().into_owned())
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn list() -> Vec<Drive> {
    let Ok(mounts) = std::fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    let mut out: Vec<Drive> = Vec::new();
    let mut seen_dev: Vec<String> = Vec::new();
    for line in mounts.lines() {
        let mut f = line.split_whitespace();
        let (Some(dev), Some(mnt), Some(fs)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        if !is_real_fs(fs, dev) {
            continue;
        }
        let mnt = unescape(mnt);
        if mnt.starts_with("/snap/") {
            continue;
        }
        // btrfs subvolumes and bind mounts: the shortest mount point of a device.
        if seen_dev.iter().any(|d| d == dev) {
            continue;
        }
        let Some((total, free)) = statvfs(&mnt) else {
            continue;
        };
        if total == 0 {
            continue;
        }
        seen_dev.push(dev.to_owned());
        let label = dev.rsplit('/').next().unwrap_or(dev).to_owned();
        out.push(Drive { path: PathBuf::from(&mnt), name: mnt.clone(), label, fs: fs.to_owned(), total, free });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

#[cfg(all(unix, not(target_os = "macos")))]
fn is_real_fs(fs: &str, dev: &str) -> bool {
    const REAL: &[&str] = &[
        "ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3",
        "fuseblk", "hfsplus", "apfs", "jfs", "reiserfs", "bcachefs", "nfs", "nfs4", "cifs", "smb3",
        "9p", "virtiofs",
    ];
    REAL.contains(&fs) && !dev.starts_with("/dev/loop")
}

/// `/proc/mounts` writes spaces and tabs as octal escapes.
#[cfg(all(unix, not(target_os = "macos")))]
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn statvfs(path: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    // SAFETY: a zeroed statvfs is a valid out buffer; c is NUL-terminated.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let unit = st.f_frsize as u64;
    Some((st.f_blocks as u64 * unit, st.f_bavail as u64 * unit))
}
