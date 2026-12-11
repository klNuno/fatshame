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
/// `/Applications`, `/private`) show up under `/` through the firmlinks
/// that `/usr/share/firmlinks` lists. A scan of `/` enters both volumes and
/// the data mount too, for what only it holds (the Spotlight index, the
/// FSEvents log), but not the firmlinks' targets in it: nothing counts
/// twice.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Joined {
    devs: [u64; 2],
    /// The firmlinks' targets under the data mount.
    targets: HashSet<PathBuf>,
}

impl Joined {
    /// Where the data volume is mounted under `/`.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    const MOUNT: &'static str = "/System/Volumes/Data";

    /// The pair for a scan of `root`: only `/`, on a system with a data
    /// mount. Both volumes can report the same device (seen on a GitHub
    /// macOS runner), so the pruning cannot wait for a device change.
    #[cfg(target_os = "macos")]
    fn of(root: &Path, root_dev: u64) -> Option<Self> {
        if root != Path::new("/") {
            return None;
        }
        let data = std::fs::metadata(Self::MOUNT).ok()?.dev();
        let list = std::fs::read_to_string("/usr/share/firmlinks").unwrap_or_default();
        Some(Self { devs: [root_dev, data], targets: Self::targets(&list) })
    }

    /// The targets of `/usr/share/firmlinks` lines (`/Users<TAB>Users`), as
    /// paths under the data mount: the first column's path, which the
    /// second repeats.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn targets(list: &str) -> HashSet<PathBuf> {
        list.lines()
            .filter_map(|line| line.split_whitespace().next())
            .map(|link| Path::new(Self::MOUNT).join(link.trim_start_matches('/')))
            .collect()
    }

    /// True when the folder at `path`, on device `to`, is entered from a
    /// folder on device `from`.
    fn enters(&self, from: u64, to: u64, path: &Path) -> bool {
        let joined = from == to || (self.devs.contains(&from) && self.devs.contains(&to));
        joined && !self.targets.contains(path)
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
            let enters = match &ctx.joined {
                Some(joined) => joined.enters(job.dev, dev, &path),
                None => dev == job.dev,
            };
            if !enters {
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
    fn the_two_halves_of_a_mac_boot_disk_join_and_firmlinks_count_once() {
        let joined = Joined {
            devs: [1, 2],
            targets: Joined::targets("/Users\tUsers\n/usr/local\tusr/local\n/System/Library/Caches  System/Library/Caches\n"),
        };
        // `/Users` is a firmlink onto the data volume.
        assert!(joined.enters(1, 2, Path::new("/Users")));
        assert!(joined.enters(2, 1, Path::new("/Users/me/back")));
        // The data mount holds what no firmlink reaches, the Spotlight index.
        assert!(joined.enters(1, 2, Path::new("/System/Volumes/Data")));
        assert!(joined.enters(2, 2, Path::new("/System/Volumes/Data/.Spotlight-V100")));
        assert!(joined.enters(2, 2, Path::new("/System/Volumes/Data/usr")));
        // The firmlinks' targets there were counted under `/`.
        assert!(!joined.enters(2, 2, Path::new("/System/Volumes/Data/Users")));
        assert!(!joined.enters(2, 2, Path::new("/System/Volumes/Data/usr/local")));
        assert!(!joined.enters(2, 2, Path::new("/System/Volumes/Data/System/Library/Caches")));
        // Volumes that report one device still prune the targets.
        let same = Joined { devs: [1, 1], ..joined };
        assert!(same.enters(1, 1, Path::new("/System/Volumes/Data")));
        assert!(!same.enters(1, 1, Path::new("/System/Volumes/Data/Users")));
        let joined = Joined { devs: [1, 2], targets: same.targets };
        // Any other volume stays a mount point; inside it, folders are entered.
        assert!(!joined.enters(1, 3, Path::new("/Volumes/Backup")));
        assert!(joined.enters(3, 3, Path::new("/Volumes/Backup/x")));
    }
}
