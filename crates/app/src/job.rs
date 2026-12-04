//! A scan on a background thread, and what the result screen needs from it.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use fatshame_scan::{scan, Engine, Entry, ExtStat, Progress, Scan, ScanOptions, Tree, flags};

use crate::category;

/// A finished scan with the per-node categories and the extension table.
pub struct Loaded {
    pub scan: Scan,
    pub cats: Vec<u8>,
    pub exts: Vec<ExtStat>,
}

pub enum Outcome {
    Done(Box<Loaded>),
    Failed(String),
}

pub struct Job {
    pub path: PathBuf,
    pub progress: Arc<Progress>,
    pub started: Instant,
    result: Arc<Mutex<Option<Outcome>>>,
}

impl Job {
    pub fn start(path: PathBuf, ctx: egui::Context) -> Job {
        let progress = Arc::new(Progress::default());
        let result = Arc::new(Mutex::new(None));
        let (p, r, root) = (progress.clone(), result.clone(), path.clone());
        thread::Builder::new()
            .name("scan".into())
            .spawn(move || {
                let options = ScanOptions { engine: Engine::Auto, threads: 0 };
                let outcome = match scan(&root, &options, &p) {
                    Ok(scan) => Outcome::Done(Box::new(prepare(scan))),
                    Err(e) => Outcome::Failed(e.to_string()),
                };
                if let Ok(mut slot) = r.lock() {
                    *slot = Some(outcome);
                }
                ctx.request_repaint();
            })
            .expect("spawn the scan thread");
        Job { path, progress, started: Instant::now(), result }
    }

    /// A synthetic tree of `nodes` nodes, built on the background thread like
    /// a scan: for memory and frame-time measurements without a big disk.
    pub fn demo(nodes: usize, ctx: egui::Context) -> Job {
        let progress = Arc::new(Progress::default());
        let result = Arc::new(Mutex::new(None));
        let (p, r) = (progress.clone(), result.clone());
        let path = PathBuf::from("/demo");
        let root = path.clone();
        thread::spawn(move || {
            let clock = Instant::now();
            let mut tree = demo_tree(root, nodes, &p);
            tree.finish();
            let scan = Scan { tree, engine: Engine::Walk, elapsed: clock.elapsed(), denied: 0 };
            if let Ok(mut slot) = r.lock() {
                *slot = Some(Outcome::Done(Box::new(prepare(scan))));
            }
            ctx.request_repaint();
        });
        Job { path, progress, started: Instant::now(), result }
    }

    pub fn cancel(&self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }

    pub fn take(&self) -> Option<Outcome> {
        self.result.lock().ok()?.take()
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
}

fn prepare(scan: Scan) -> Loaded {
    let cats = category::categorize(&scan.tree);
    let exts = scan.tree.extensions();
    Loaded { scan, cats, exts }
}

/// Folders of 4 to 40 entries, 6 levels deep, files with a spread of sizes
/// and common extensions.
fn demo_tree(root: PathBuf, nodes: usize, progress: &Progress) -> Tree {
    const EXTS: &[&str] = &[
        "mp4", "jpg", "png", "mp3", "zip", "rs", "dll", "pdf", "dat", "txt", "json", "exe", "mkv",
        "pak", "log", "",
    ];
    let mut tree = Tree::with_capacity(root, nodes, nodes * 14);
    let mut rng = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut dirs: Vec<u32> = vec![0];
    let mut name = String::new();
    let mut i = 0usize;
    while tree.len() < nodes {
        let parent = dirs[(next() % dirs.len() as u64) as usize];
        name.clear();
        use std::fmt::Write;
        if next() % 12 == 0 {
            let _ = write!(name, "folder_{i}");
            let id = tree.push(parent, &name, Entry { flags: flags::DIR, ..Default::default() });
            dirs.push(id);
            progress.dirs.fetch_add(1, Ordering::Relaxed);
        } else {
            let ext = EXTS[(next() % EXTS.len() as u64) as usize];
            let _ = write!(name, "file_{i}.{ext}");
            let r = next();
            let size = match r % 100 {
                0 => r % 4_000_000_000,
                1..=10 => r % 50_000_000,
                _ => r % 200_000,
            };
            let modified = 1_600_000_000 + (r % 140_000_000) as u32;
            tree.push(parent, &name, Entry { flags: 0, size, alloc: size.div_ceil(4096) * 4096, modified });
            progress.files.fetch_add(1, Ordering::Relaxed);
            progress.bytes.fetch_add(size, Ordering::Relaxed);
        }
        i += 1;
    }
    tree
}
