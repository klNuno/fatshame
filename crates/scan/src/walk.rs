//! The directory walk. Placeholder: one thread, std::fs.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::UNIX_EPOCH;

use crate::{flags, Entry, NodeId, Progress, ScanError, ScanOptions, Tree};

pub(crate) fn scan(root: &Path, _options: &ScanOptions, progress: &Progress) -> Result<(Tree, u64), ScanError> {
    std::fs::metadata(root).map_err(|e| ScanError::Io(root.to_path_buf(), e))?;
    let mut tree = Tree::new(root);
    let mut denied = 0;
    let mut stack: Vec<(NodeId, std::path::PathBuf)> = vec![(0, root.to_path_buf())];
    while let Some((id, dir)) = stack.pop() {
        if progress.cancelled() {
            return Err(ScanError::Cancelled);
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            tree.node_mut(id).flags |= flags::DENIED;
            denied += 1;
            continue;
        };
        for item in read.flatten() {
            let Ok(meta) = item.metadata() else { continue };
            let name = item.file_name();
            let name = name.to_string_lossy();
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32);
            if meta.is_dir() {
                let child = tree.push(id, &name, Entry { flags: flags::DIR, modified, ..Default::default() });
                progress.dirs.fetch_add(1, Ordering::Relaxed);
                stack.push((child, item.path()));
            } else {
                let mut entry = Entry { size: meta.len(), alloc: meta.len(), modified, ..Default::default() };
                if meta.file_type().is_symlink() {
                    entry.flags |= flags::REPARSE;
                    entry.size = 0;
                    entry.alloc = 0;
                }
                tree.push(id, &name, entry);
                progress.files.fetch_add(1, Ordering::Relaxed);
                progress.bytes.fetch_add(entry.size, Ordering::Relaxed);
            }
        }
    }
    Ok((tree, denied))
}
