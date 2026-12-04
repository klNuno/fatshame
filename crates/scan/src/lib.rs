//! fatshame-scan: turns a drive or a folder into a [`Tree`] of sizes.
//!
//! Two engines fill the same tree:
//! - `ntfs` (Windows, admin): reads the volume's file layout in bulk with
//!   `FSCTL_QUERY_FILE_LAYOUT`, names, parents and sizes in one pass, without
//!   opening a single folder;
//! - `walk`: a directory walk, the fallback for FAT, exFAT, network shares,
//!   a subfolder, no admin, and every other OS.

pub mod tree;
mod walk;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub use tree::{flags, Entry, ExtStat, Node, NodeId, Tree, NONE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    /// `ntfs` for the root of a local NTFS volume when the process may open
    /// it, `walk` otherwise.
    #[default]
    Auto,
    Ntfs,
    Walk,
}

#[derive(Clone, Debug, Default)]
pub struct ScanOptions {
    pub engine: Engine,
    /// Worker threads for the walk; 0 picks from the CPU count.
    pub threads: usize,
}

/// Live counters a UI reads while a scan runs, and the cancel switch.
#[derive(Debug, Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub struct Scan {
    pub tree: Tree,
    /// The engine that ran: never `Auto`.
    pub engine: Engine,
    pub elapsed: Duration,
    /// Folders that could not be read (flagged `DENIED` in the tree).
    pub denied: u64,
}

#[derive(Debug)]
pub enum ScanError {
    Cancelled,
    /// The NTFS engine was asked for and cannot run here, with why.
    NtfsUnavailable(String),
    Io(PathBuf, std::io::Error),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::Cancelled => write!(f, "scan cancelled"),
            ScanError::NtfsUnavailable(why) => write!(f, "NTFS engine unavailable: {why}"),
            ScanError::Io(path, e) => write!(f, "{}: {e}", path.display()),
        }
    }
}

impl std::error::Error for ScanError {}

pub fn scan(root: &Path, options: &ScanOptions, progress: &Progress) -> Result<Scan, ScanError> {
    let clock = Instant::now();
    let (mut tree, engine, denied) = match options.engine {
        Engine::Ntfs => return Err(ScanError::NtfsUnavailable("not built yet".into())),
        Engine::Auto | Engine::Walk => {
            let (tree, denied) = walk::scan(root, options, progress)?;
            (tree, Engine::Walk, denied)
        }
    };
    tree.finish();
    Ok(Scan { tree, engine, elapsed: clock.elapsed(), denied })
}
