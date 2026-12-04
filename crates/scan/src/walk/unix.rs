//! Unix listing: `read_dir` plus one `statx` per entry relative to the open
//! folder. Allocation is `st_blocks * 512`; a file with several names counts
//! once by (device, inode).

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
    let ctx = Context { links: Mutex::new(HashSet::new()) };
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
            if meta.dev() != job.dev {
                // A mount point: another file system, listed and not entered.
                entry.flags |= flags::REPARSE;
                local.push_os(job.node, &os_name, entry);
                continue;
            }
            let node = local.push_os(job.node, &os_name, entry);
            found.push(Job { path: job.path.join(&os_name), node, dev: job.dev });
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
