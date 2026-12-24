//! A scan on a background thread, and what the result screen needs from it.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use fatshame_scan::{scan, Engine, Entry, Progress, Scan, ScanOptions, Tree, flags};

use crate::category;

/// A finished scan with the category of every node.
pub struct Loaded {
    pub scan: Scan,
    pub cats: Vec<u8>,
}

pub enum Outcome {
    Done(Box<Loaded>),
    Failed(String),
    /// Cancelled, and its thread has ended.
    Cancelled,
}

pub struct Job {
    pub path: PathBuf,
    pub progress: Arc<Progress>,
    pub started: Instant,
    /// Bytes in use on the volume when the scan covers a whole drive: what
    /// the walk's bytes add up to, for a progress estimate.
    pub expected: Option<u64>,
    /// The scan thread; taken once it ended.
    thread: Option<JoinHandle<Outcome>>,
}

/// Wakes the UI when the scan thread ends, by return or by panic.
struct Wake(egui::Context);

impl Drop for Wake {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}

impl Job {
    pub fn start(path: PathBuf, ctx: egui::Context) -> Job {
        let root = path.clone();
        Job::spawn(path, ctx, move |p| {
            let options = ScanOptions { engine: Engine::Auto, threads: 0 };
            match scan(&root, &options, p) {
                Ok(scan) => prepare(scan, p),
                Err(e) => Outcome::Failed(e.to_string()),
            }
        })
    }

    /// A synthetic tree of `nodes` nodes, built on the background thread like
    /// a scan: for memory and frame-time measurements without a big disk.
    pub fn demo(nodes: usize, ctx: egui::Context) -> Job {
        let path = PathBuf::from("/demo");
        let root = path.clone();
        Job::spawn(path, ctx, move |p| {
            let clock = Instant::now();
            let mut tree = demo_tree(root, nodes, p);
            tree.finish();
            let scan = Scan { tree, engine: Engine::Walk, elapsed: clock.elapsed(), denied: 0 };
            prepare(scan, p)
        })
    }

    /// A made-up drive read from a file, for captures.
    #[cfg(feature = "shot")]
    pub fn listing(file: PathBuf, ctx: egui::Context) -> Job {
        Job::spawn(file.clone(), ctx, move |p| match crate::shot::listing(&file) {
            Ok(scan) => prepare(scan, p),
            // A capture of the error page would pass for a good one.
            Err(e) => {
                eprintln!("fatshame: --tree: {e}");
                std::process::exit(2);
            }
        })
    }

    /// Runs `work` on the scan thread.
    pub fn spawn(path: PathBuf, ctx: egui::Context, work: impl FnOnce(&Progress) -> Outcome + Send + 'static) -> Job {
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let thread = thread::Builder::new()
            .name("scan".into())
            .spawn(move || {
                let _wake = Wake(ctx);
                let outcome = work(&p);
                if p.cancelled() { Outcome::Cancelled } else { outcome }
            })
            .expect("spawn the scan thread");
        Job { path, progress, started: Instant::now(), expected: None, thread: Some(thread) }
    }

    pub fn cancel(&self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }

    /// The outcome, once the scan thread has ended (returned or panicked).
    pub fn take(&mut self) -> Option<Outcome> {
        if !self.thread.as_ref()?.is_finished() {
            return None;
        }
        let joined = self.thread.take()?.join();
        // A cancel asked at any time before this wins over how it ended.
        if self.progress.cancelled() {
            return Some(Outcome::Cancelled);
        }
        let outcome = match joined {
            Ok(outcome) => outcome,
            Err(panic) => {
                let why = panic
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                Outcome::Failed(format!("internal error: {why}"))
            }
        };
        Some(outcome)
    }

    /// How far the scan is, in 0..=1: the engine's own count when it has one
    /// (the MFT engine knows its record count), else the bytes found over the
    /// bytes in use, held under 1 since sizes on disk and file sizes differ.
    pub fn fraction(&self) -> Option<f32> {
        if let Some(f) = self.progress.fraction() {
            return Some(f as f32);
        }
        let expected = self.expected.filter(|&e| e > 0)?;
        let found = self.progress.bytes.load(Ordering::Relaxed);
        Some((found as f64 / expected as f64).min(0.97) as f32)
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
}

fn prepare(scan: Scan, progress: &Progress) -> Outcome {
    match category::categorize(&scan.tree, &|| progress.cancelled()) {
        Some(cats) => Outcome::Done(Box::new(Loaded { scan, cats })),
        None => Outcome::Cancelled,
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn the_fraction_prefers_the_engine_count_and_falls_back_to_bytes() {
        let mut job = Job::spawn("/x".into(), egui::Context::default(), |_| Outcome::Cancelled);
        assert_eq!(job.fraction(), None, "a folder scan with no engine total");
        job.expected = Some(1000);
        job.progress.bytes.store(250, Ordering::Relaxed);
        assert_eq!(job.fraction(), Some(0.25));
        job.progress.bytes.store(5000, Ordering::Relaxed);
        assert_eq!(job.fraction(), Some(0.97), "an estimate never claims the end");
        job.progress.total.store(10, Ordering::Relaxed);
        job.progress.done.store(4, Ordering::Relaxed);
        assert_eq!(job.fraction(), Some(0.4));
    }

    /// Polls `take` for up to 5 s.
    fn wait(job: &mut Job) -> Option<Outcome> {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Some(outcome) = job.take() {
                return Some(outcome);
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    }

    #[test]
    fn a_panicking_scan_ends_as_failed() {
        let mut job = Job::spawn("/x".into(), egui::Context::default(), |_| panic!("boom"));
        match wait(&mut job) {
            Some(Outcome::Failed(message)) => assert!(message.contains("boom"), "{message}"),
            Some(Outcome::Done(_)) => panic!("a panic ended as a result"),
            Some(_) => panic!("a panic ended as something else"),
            None => panic!("no outcome 5 s after the scan thread panicked"),
        }
    }

    #[test]
    fn a_cancel_that_lands_as_the_scan_fails_wins() {
        let mut job = Job::spawn("/x".into(), egui::Context::default(), |_| Outcome::Failed("read failed".into()));
        while !job.thread.as_ref().is_some_and(|t| t.is_finished()) {
            thread::sleep(Duration::from_millis(1));
        }
        job.cancel();
        match job.take() {
            Some(Outcome::Cancelled) => {}
            Some(Outcome::Failed(m)) => panic!("late cancel: Failed({m})"),
            Some(Outcome::Done(_)) => panic!("late cancel: Done"),
            None => panic!("no outcome"),
        }
    }

    #[test]
    fn a_cancelled_scan_reports_once_its_thread_ended() {
        let ended = Arc::new(AtomicBool::new(false));
        let e = ended.clone();
        let mut job = Job::spawn("/x".into(), egui::Context::default(), move |p| {
            while !p.cancelled() {
                thread::sleep(Duration::from_millis(1));
            }
            // Unwinding after the cancel takes a while.
            thread::sleep(Duration::from_millis(150));
            e.store(true, Ordering::SeqCst);
            Outcome::Failed("scan cancelled".into())
        });
        job.cancel();
        let outcome = wait(&mut job);
        assert!(ended.load(Ordering::SeqCst), "outcome before the thread ended");
        assert!(outcome.is_some(), "no outcome");
        assert!(
            !matches!(outcome, Some(Outcome::Done(_)) | Some(Outcome::Failed(_))),
            "a cancel must not end as a result or an error"
        );
    }
}
