//! Unix listing: `read_dir` plus one `statx` per entry relative to the open
//! folder. Allocation is `st_blocks * 512`; a file with several names counts
//! once by (device, inode). A child folder on another device is a mount
//! point, listed and not entered, except across the two halves of a macOS
//! boot disk (see `Joined`).

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use super::{Job, Local, ROOT};
use crate::{flags, Entry, ScanError};

pub type DirPath = PathBuf;

pub struct Context {
    /// (device, inode) of every multi-name file seen.
    links: Mutex<HashSet<(u64, u64)>>,
    joined: Option<Joined>,
}

/// macOS splits the boot disk in two volumes: the read-only system one at
/// `/` and the data one at `/System/Volumes/Data`, whose folders (`/Users`,
/// `/Applications`, `/private/var`) show up under `/` through firmlinks. A
/// scan of `/` enters both and skips the data volume's own mount point, so
/// nothing counts twice.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Joined {
    devs: [u64; 2],
    mount: PathBuf,
}

impl Joined {
    /// Where the data volume is mounted under `/`.
    #[cfg(target_os = "macos")]
    const MOUNT: &'static str = "/System/Volumes/Data";

    /// The pair for a scan of `root`: only `/`, and only when the data
    /// volume is a separate device.
    #[cfg(target_os = "macos")]
    fn of(root: &Path, root_dev: u64) -> Option<Self> {
        if root != Path::new("/") {
            return None;
        }
        let data = std::fs::metadata(Self::MOUNT).ok()?.dev();
        (data != root_dev).then(|| Self { devs: [root_dev, data], mount: PathBuf::from(Self::MOUNT) })
    }

    /// True when the folder at `path`, on device `to`, is entered from a
    /// folder on device `from`.
    fn enters(&self, from: u64, to: u64, path: &Path) -> bool {
        self.devs.contains(&from) && self.devs.contains(&to) && path != self.mount
    }
}

impl Context {
    /// True for the first name of this file met.
    fn first_name(&self, dev: u64, ino: u64) -> bool {
        self.links.lock().unwrap_or_else(|e| e.into_inner()).insert((dev, ino))
    }
}

fn modified(meta: &std::fs::Metadata) -> u32 {
    meta.mtime().clamp(0, i64::from(u32::MAX)) as u32
}

pub fn open(root: &Path) -> Result<(Context, Job, Entry), ScanError> {
    let meta = std::fs::metadata(root).map_err(|e| ScanError::Io(root.to_path_buf(), e))?;
    let entry = Entry { flags: 0, size: 0, alloc: meta.blocks() * 512, modified: modified(&meta) };
    #[cfg(target_os = "macos")]
    let joined = Joined::of(root, meta.dev());
    #[cfg(not(target_os = "macos"))]
    let joined = None;
    let ctx = Context { links: Mutex::new(HashSet::new()), joined };
    Ok((ctx, Job { path: root.to_path_buf(), node: ROOT, dev: meta.dev() }, entry))
}

/// Stops at once when `cancel` is set: the scan's result is dropped anyway,
/// and a slow share stats each entry over the network.
pub fn read_dir(ctx: &Context, job: &Job, local: &mut Local, found: &mut Vec<Job>, cancel: &AtomicBool) {
    let Ok(read) = std::fs::read_dir(&job.path) else {
        local.deny(job.node);
        return;
    };
    for item in read {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(item) = item else {
            // A listing that fails part way: the folder is partial.
            local.deny(job.node);
            break;
        };
        // lstat relative to the open folder: links are not followed.
        let Ok(meta) = item.metadata() else { continue };
        let os_name = item.file_name();
        let name = os_name.to_string_lossy();
        let mut entry = Entry { flags: 0, size: 0, alloc: meta.blocks() * 512, modified: modified(&meta) };
        if name.starts_with('.') {
            entry.flags |= flags::HIDDEN;
        }
        let kind = meta.file_type();
        if kind.is_dir() {
            entry.flags |= flags::DIR;
            let path = job.path.join(&os_name);
            let dev = meta.dev();
            if dev != job.dev && !ctx.joined.as_ref().is_some_and(|j| j.enters(job.dev, dev, &path)) {
                // A mount point: another file system, listed and not entered.
                entry.flags |= flags::REPARSE;
                local.push_os(job.node, &os_name, entry);
                continue;
            }
            let node = local.push_os(job.node, &os_name, entry);
            found.push(Job { path, node, dev });
            continue;
        }
        if kind.is_symlink() {
            entry.flags |= flags::REPARSE;
        }
        entry.size = meta.len();
        if meta.nlink() > 1 && !ctx.first_name(meta.dev(), meta.ino()) {
            entry.flags |= flags::LINK;
            entry.size = 0;
            entry.alloc = 0;
        }
        local.push_os(job.node, &os_name, entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_halves_of_a_mac_boot_disk_join_but_not_through_the_data_mount() {
        let joined = Joined { devs: [1, 2], mount: PathBuf::from("/System/Volumes/Data") };
        // `/Users` is a firmlink onto the data volume.
        assert!(joined.enters(1, 2, Path::new("/Users")));
        assert!(joined.enters(2, 1, Path::new("/Users/me/back")));
        // The data volume's own mount would count it twice.
        assert!(!joined.enters(1, 2, Path::new("/System/Volumes/Data")));
        // Any other volume stays a mount point.
        assert!(!joined.enters(1, 3, Path::new("/Volumes/Backup")));
        assert!(!joined.enters(3, 1, Path::new("/Volumes/Backup/x")));
    }
}
