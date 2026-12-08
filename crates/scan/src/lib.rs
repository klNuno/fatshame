//! fatshame-scan: turns a drive or a folder into a [`Tree`] of sizes.
//!
//! Three engines fill the same tree:
//! - `ntfs` (Windows, admin): reads the volume's file layout in bulk with
//!   `FSCTL_QUERY_FILE_LAYOUT`, names, parents and sizes in one pass, without
//!   opening a single folder;
//! - `mft` (Windows, admin): reads `$MFT` off the volume and parses its
//!   records itself, same tree rules as `ntfs`;
//! - `walk`: a directory walk, the fallback for FAT, exFAT, network shares,
//!   a subfolder, no admin, and every other OS.

mod ntfs;
pub mod tree;
mod walk;
#[cfg(windows)]
mod win;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub use tree::{flags, Entry, ExtStat, Node, NodeId, Tree, NONE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    /// For the root of a local NTFS volume the process may open: `mft`, or
    /// `ntfs` if it fails; `walk` otherwise.
    #[default]
    Auto,
    Ntfs,
    Walk,
    /// Raw `$MFT` reader, `Auto`'s first choice.
    Mft,
}

#[derive(Clone, Debug, Default)]
pub struct ScanOptions {
    pub engine: Engine,
    /// Worker threads for the walk and readers for the NTFS engine; 0 picks
    /// from the CPU count, never more than 8.
    pub threads: usize,
}

/// Live counters a UI reads while a scan runs, and the cancel switch.
#[derive(Debug, Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    /// Work units the scan will go through, 0 while unknown: the MFT engine
    /// sets its record count before the first read. The walk cannot know.
    pub total: AtomicU64,
    /// Work units done so far, out of `total`.
    pub done: AtomicU64,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// `done / total` in 0..=1, `None` while the total is unknown.
    pub fn fraction(&self) -> Option<f64> {
        let total = self.total.load(Ordering::Relaxed);
        (total > 0).then(|| (self.done.load(Ordering::Relaxed) as f64 / total as f64).min(1.0))
    }

    /// Back to zero, for the next engine after one failed.
    fn reset(&self) {
        for counter in [&self.files, &self.dirs, &self.bytes, &self.total, &self.done] {
            counter.store(0, Ordering::Relaxed);
        }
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
        Engine::Ntfs => {
            let (tree, denied) = scan_ntfs(root, options, progress)?;
            (tree, Engine::Ntfs, denied)
        }
        // Fastest first: raw `$MFT`, then the file layout, then the walk.
        // Any failure but a cancel falls through to the next engine.
        Engine::Auto => {
            let mut attempt = None;
            for (engine, run) in [(Engine::Mft, scan_mft as EngineFn), (Engine::Ntfs, scan_ntfs as EngineFn)] {
                match run(root, options, progress) {
                    Ok((tree, denied)) => {
                        attempt = Some((tree, engine, denied));
                        break;
                    }
                    Err(ScanError::Cancelled) => return Err(ScanError::Cancelled),
                    Err(_) => progress.reset(),
                }
            }
            match attempt {
                Some(done) => done,
                None => {
                    let (tree, denied) = walk::scan(root, options, progress)?;
                    (tree, Engine::Walk, denied)
                }
            }
        }
        Engine::Walk => {
            let (tree, denied) = walk::scan(root, options, progress)?;
            (tree, Engine::Walk, denied)
        }
        Engine::Mft => {
            let (tree, denied) = scan_mft(root, options, progress)?;
            (tree, Engine::Mft, denied)
        }
    };
    tree.finish();
    Ok(Scan { tree, engine, elapsed: clock.elapsed(), denied })
}

type EngineFn = fn(&Path, &ScanOptions, &Progress) -> Result<(Tree, u64), ScanError>;

fn scan_ntfs(root: &Path, options: &ScanOptions, progress: &Progress) -> Result<(Tree, u64), ScanError> {
    let Some(letter) = ntfs::volume_root(root) else {
        return Err(ScanError::NtfsUnavailable(format!("{} is not a volume root", root.display())));
    };
    #[cfg(windows)]
    {
        // The layout readers wait on the kernel more than on a CPU: 0 takes
        // the cap, measured faster than the core count on a 4-core guest.
        let readers = if options.threads == 0 { walk::MAX_THREADS } else { walk::threads(options.threads) };
        ntfs::scan(root, letter, readers, progress)
    }
    #[cfg(not(windows))]
    {
        let _ = (letter, options, progress);
        Err(ScanError::NtfsUnavailable("the NTFS engine runs on Windows only".into()))
    }
}

fn scan_mft(root: &Path, options: &ScanOptions, progress: &Progress) -> Result<(Tree, u64), ScanError> {
    let Some(letter) = ntfs::volume_root(root) else {
        return Err(ScanError::NtfsUnavailable(format!("{} is not a volume root", root.display())));
    };
    #[cfg(windows)]
    {
        let readers = if options.threads == 0 { walk::MAX_THREADS } else { walk::threads(options.threads) };
        ntfs::scan_mft(root, letter, readers, progress)
    }
    #[cfg(not(windows))]
    {
        let _ = (letter, options, progress);
        Err(ScanError::NtfsUnavailable("the MFT engine runs on Windows only".into()))
    }
}

/// Worker threads a walk with `threads` asked would use: 0 picks the CPU
/// count; never more than 8.
pub fn walk_threads(threads: usize) -> usize {
    walk::threads(threads)
}

/// This process's peak memory in bytes: the peak working set on Windows,
/// the max RSS (`VmHWM`) on Linux, 0 elsewhere.
pub fn peak_memory_bytes() -> u64 {
    #[cfg(windows)]
    return win::peak_working_set();
    #[cfg(target_os = "linux")]
    return std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            let line = s.lines().find(|l| l.starts_with("VmHWM:"))?;
            line.split_whitespace().nth(1)?.parse::<u64>().ok()
        })
        .map_or(0, |kib| kib * 1024);
    #[cfg(not(any(windows, target_os = "linux")))]
    0
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn the_fraction_is_unknown_until_an_engine_sets_a_total() {
        let p = Progress::default();
        assert_eq!(p.fraction(), None);
        p.total.store(200, Ordering::Relaxed);
        p.done.store(50, Ordering::Relaxed);
        assert_eq!(p.fraction(), Some(0.25));
        p.done.store(300, Ordering::Relaxed);
        assert_eq!(p.fraction(), Some(1.0), "never past the end");
        p.files.store(7, Ordering::Relaxed);
        p.reset();
        assert_eq!((p.fraction(), p.files.load(Ordering::Relaxed)), (None, 0));
    }
}
