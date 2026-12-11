//! The directory walk: a pool of workers, each with its own stack of folders
//! and its own node list; a worker with more than one folder waiting gives
//! half of them to idle workers through a shared queue. The node lists are
//! merged into one [`Tree`] at the end.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use crate::tree::raw_utf16;
use crate::{flags, Entry, Progress, ScanError, ScanOptions, Tree};

/// Workers never exceed this.
pub const MAX_THREADS: usize = 8;

/// A node of one worker: worker index in the high 32 bits, its index in that
/// worker's list in the low ones. `ROOT` is the scanned folder.
type Ref = u64;
const ROOT: Ref = u64::MAX;

pub(crate) struct Job {
    pub path: os::DirPath,
    pub node: Ref,
    /// The device of this folder (Unix): a child on another one is a mount
    /// point, listed and not entered.
    #[cfg_attr(windows, allow(dead_code))]
    pub dev: u64,
}

struct LocalNode {
    parent: Ref,
    name: u32,
    name_len: u32,
    entry: Entry,
}

/// What one worker found.
pub(crate) struct Local {
    me: u64,
    nodes: Vec<LocalNode>,
    names: String,
    /// Names that are not valid Unicode, as listed.
    raw: Vec<(Ref, OsString)>,
    denied: Vec<Ref>,
    /// (file id, node) of every file with bytes, when the listing gives
    /// ids (Windows): `merge` keeps the bytes of one name per id.
    ids: Vec<(u64, Ref)>,
    /// The listing buffer, reused from folder to folder.
    #[cfg(windows)]
    scratch: Vec<u64>,
    files: u64,
    dirs: u64,
    bytes: u64,
}

impl Local {
    fn new(me: usize) -> Self {
        Local {
            me: me as u64,
            nodes: Vec::new(),
            names: String::new(),
            raw: Vec::new(),
            denied: Vec::new(),
            ids: Vec::new(),
            #[cfg(windows)]
            scratch: Vec::new(),
            files: 0,
            dirs: 0,
            bytes: 0,
        }
    }

    /// Adds a node whose name was appended to `names` from `start`.
    fn push_named(&mut self, parent: Ref, start: usize, entry: Entry) -> Ref {
        let len = self.names.len() - start;
        let idx = self.nodes.len() as u64;
        self.nodes.push(LocalNode { parent, name: start as u32, name_len: len as u32, entry });
        if entry.flags & flags::DIR != 0 {
            self.dirs += 1;
        } else {
            self.files += 1;
            self.bytes += entry.size;
        }
        (self.me << 32) | idx
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub fn push(&mut self, parent: Ref, name: &str, entry: Entry) -> Ref {
        let start = self.names.len();
        self.names.push_str(name);
        self.push_named(parent, start, entry)
    }

    /// A name as listed: the lossy form shown, the listed one kept for
    /// the path when it is not valid Unicode.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn push_os(&mut self, parent: Ref, name: &OsStr, entry: Entry) -> Ref {
        match name.to_str() {
            Some(name) => self.push(parent, name, entry),
            None => {
                let node = self.push(parent, &name.to_string_lossy(), entry);
                self.raw.push((node, name.to_owned()));
                node
            }
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn push_utf16(&mut self, parent: Ref, name: &[u16], entry: Entry) -> Ref {
        let start = self.names.len();
        let mut lossy = false;
        self.names.extend(char::decode_utf16(name.iter().copied()).map(|c| {
            c.unwrap_or_else(|_| {
                lossy = true;
                char::REPLACEMENT_CHARACTER
            })
        }));
        let node = self.push_named(parent, start, entry);
        if let Some(raw) = lossy.then(|| raw_utf16(name)).flatten() {
            self.raw.push((node, raw));
        }
        node
    }

    /// Flags a folder not read, or read only in part; counted once.
    pub fn deny(&mut self, node: Ref) {
        if self.denied.last() != Some(&node) {
            self.denied.push(node);
        }
    }
}

/// An absolute Windows path, as UTF-16 code units, in its `\\?\` form,
/// which lifts the 260-character limit and wants backslashes only.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn long_path_units(mut path: Vec<u16>) -> Vec<u16> {
    const SLASH: u16 = b'/' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    for c in &mut path {
        if *c == SLASH {
            *c = BACKSLASH;
        }
    }
    if path.starts_with(&units(r"\\?\")) {
        return path;
    }
    let (mut out, rest) = match path.strip_prefix(&units(r"\\")[..]) {
        Some(unc) => (units(r"\\?\UNC\"), unc),
        None => (units(r"\\?\"), &path[..]),
    };
    out.extend_from_slice(rest);
    out
}

/// What a folder listing call that failed with Win32 `error` means.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListEnd {
    /// The listing is complete.
    Done,
    /// The first call is not served: list the folder another way.
    FallBack,
    /// The folder is unread or partial: flagged denied.
    Unread,
}

/// `first`: no entry came yet. `can_fall_back`: another listing call is left.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn list_end(first: bool, error: u32, can_fall_back: bool) -> ListEnd {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const ERROR_NO_MORE_FILES: u32 = 18;
    match error {
        ERROR_NO_MORE_FILES => ListEnd::Done,
        // A volume root lists no `.`: empty is not denied.
        ERROR_FILE_NOT_FOUND if first => ListEnd::Done,
        ERROR_ACCESS_DENIED if first => ListEnd::Unread,
        _ if first && can_fall_back => ListEnd::FallBack,
        _ => ListEnd::Unread,
    }
}

struct Shared {
    queue: Mutex<Vec<Job>>,
    wake: Condvar,
    /// Folders queued or being read; 0 ends the walk.
    pending: AtomicUsize,
    waiting: AtomicUsize,
    stop: AtomicBool,
}

impl Shared {
    fn take(&self) -> Option<Job> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(job) = queue.pop() {
                return Some(job);
            }
            if self.pending.load(Ordering::Acquire) == 0 {
                return None;
            }
            self.waiting.fetch_add(1, Ordering::Relaxed);
            queue = self.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
            self.waiting.fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn give(&self, jobs: impl Iterator<Item = Job>) {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.extend(jobs);
        self.wake.notify_all();
    }

    fn wake_all(&self) {
        let _queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        self.wake.notify_all();
    }
}

/// Counters go to `Progress` once this many entries piled up, not per entry.
const PROGRESS_BATCH: u64 = 512;

fn flush(local: &Local, sent: &mut (u64, u64, u64), progress: &Progress) {
    progress.files.fetch_add(local.files - sent.0, Ordering::Relaxed);
    progress.dirs.fetch_add(local.dirs - sent.1, Ordering::Relaxed);
    progress.bytes.fetch_add(local.bytes - sent.2, Ordering::Relaxed);
    *sent = (local.files, local.dirs, local.bytes);
}

fn worker(me: usize, shared: &Shared, ctx: &os::Context, progress: &Progress) -> Local {
    let mut local = Local::new(me);
    let mut stack: Vec<Job> = Vec::new();
    let mut found: Vec<Job> = Vec::new();
    let mut sent = (0, 0, 0);
    while let Some(job) = stack.pop().or_else(|| {
        flush(&local, &mut sent, progress);
        shared.take()
    }) {
        if progress.cancelled() {
            shared.stop.store(true, Ordering::Relaxed);
            shared.wake_all();
            break;
        }
        os::read_dir(ctx, &job, &mut local, &mut found, &progress.cancel);
        let n = found.len();
        stack.append(&mut found);
        shared.pending.fetch_add(n, Ordering::AcqRel);
        if shared.pending.fetch_sub(1, Ordering::AcqRel) == 1 {
            shared.wake_all();
        }
        if stack.len() > 1 && shared.waiting.load(Ordering::Relaxed) > 0 {
            // The oldest folders sit nearest the root: the biggest share.
            let half = stack.len() / 2;
            shared.give(stack.drain(..half));
        }
        if (local.files + local.dirs) - (sent.0 + sent.1) >= PROGRESS_BATCH {
            flush(&local, &mut sent, progress);
        }
    }
    flush(&local, &mut sent, progress);
    local
}

pub fn threads(asked: usize) -> usize {
    let n = if asked == 0 { std::thread::available_parallelism().map_or(4, |n| n.get()) } else { asked };
    n.clamp(1, MAX_THREADS)
}

pub(crate) fn scan(root: &Path, options: &ScanOptions, progress: &Progress) -> Result<(Tree, u64), ScanError> {
    let (ctx, first, root_entry) = os::open(root)?;
    let threads = threads(options.threads);
    let shared = Shared {
        queue: Mutex::new(vec![first]),
        wake: Condvar::new(),
        pending: AtomicUsize::new(1),
        waiting: AtomicUsize::new(0),
        stop: AtomicBool::new(false),
    };
    let locals: Vec<Local> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|me| {
                let (shared, ctx) = (&shared, &ctx);
                std::thread::Builder::new()
                    .name(format!("walk-{me}"))
                    .spawn_scoped(s, move || worker(me, shared, ctx, progress))
                    .expect("spawn a walk worker")
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("walk worker panicked")).collect()
    });
    if progress.cancelled() {
        return Err(ScanError::Cancelled);
    }
    Ok(merge(root, root_entry, locals))
}

/// One tree from every worker's nodes; node ids follow worker order.
fn merge(root: &Path, root_entry: Entry, locals: Vec<Local>) -> (Tree, u64) {
    let mut offsets = Vec::with_capacity(locals.len());
    let mut total = 1usize;
    let mut name_bytes = 0;
    for local in &locals {
        offsets.push(total as u64);
        total += local.nodes.len();
        name_bytes += local.names.len();
    }
    let global = |r: Ref| if r == ROOT { 0 } else { (offsets[(r >> 32) as usize] + (r & 0xffff_ffff)) as u32 };
    let mut tree = Tree::with_capacity(root, total, name_bytes);
    {
        let node = tree.node_mut(0);
        node.alloc = root_entry.alloc;
        node.modified = root_entry.modified;
        node.flags |= root_entry.flags;
    }
    let denied: Vec<u32> = locals.iter().flat_map(|l| l.denied.iter().map(|&r| global(r))).collect();
    let ids: Vec<(u64, u32)> = locals.iter().flat_map(|l| l.ids.iter().map(|&(id, r)| (id, global(r)))).collect();
    // Each worker's lists are freed once copied: the peak holds the tree
    // and what is left to copy, not both whole.
    for local in locals {
        for node in &local.nodes {
            let name = &local.names[node.name as usize..(node.name + node.name_len) as usize];
            tree.push(global(node.parent), name, node.entry);
        }
        for (node, raw) in local.raw {
            tree.set_raw_name(global(node), raw);
        }
    }
    for &id in &denied {
        tree.node_mut(id).flags |= flags::DENIED;
    }
    mark_links(&mut tree, ids);
    (tree, denied.len() as u64)
}

/// Names sharing a file id are hard links of one file: the first node
/// keeps the bytes, the others become `LINK` with none, as the NTFS
/// engine does.
fn mark_links(tree: &mut Tree, mut ids: Vec<(u64, u32)>) {
    ids.sort_unstable();
    for pair in ids.windows(2) {
        if pair[0].0 == pair[1].0 {
            let node = tree.node_mut(pair[1].1);
            node.flags |= flags::LINK;
            node.size = 0;
            node.alloc = 0;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use crate::{scan, Engine, NodeId, Progress, ScanError, ScanOptions, Tree};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!("fatshame-walk-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            // Give back the rights a test removed so the folder can go.
            let _ = std::fs::set_permissions(self.0.join("locked"), std::fs::Permissions::from_mode(0o755));
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn find(t: &Tree, parent: NodeId, name: &str) -> NodeId {
        *t.children(parent).iter().find(|&&k| t.name(k) == name).unwrap_or_else(|| panic!("{name} missing"))
    }

    fn walk(root: &Path, threads: usize) -> crate::Scan {
        let options = ScanOptions { engine: Engine::Walk, threads };
        scan(root, &options, &Progress::default()).unwrap()
    }

    #[test]
    fn names_sharing_a_file_id_count_once() {
        let mut t = Tree::with_capacity(Path::new("/x"), 4, 16);
        let file = |size| Entry { size, alloc: size, ..Default::default() };
        let a = t.push(0, "a", file(100));
        let b = t.push(0, "b", file(100));
        let c = t.push(0, "c", file(7));
        let d = t.push(0, "d", file(100));
        mark_links(&mut t, vec![(9, d), (5, c), (9, a), (9, b)]);
        t.finish();
        assert_eq!((t.node(0).size, t.node(0).alloc, t.node(0).files), (107, 107, 4));
        assert_eq!(t.node(a).flags & flags::LINK, 0);
        assert!([b, d].iter().all(|&n| t.node(n).flags & flags::LINK != 0 && t.node(n).size == 0));
    }

    #[test]
    fn hard_links_count_once_symlinks_are_not_followed() {
        let dir = TempDir::new("links");
        let root = &dir.0;
        std::fs::create_dir_all(root.join("a/deep")).unwrap();
        std::fs::create_dir(root.join("b")).unwrap();
        std::fs::write(root.join("a/deep/big.bin"), vec![7u8; 100_000]).unwrap();
        std::fs::hard_link(root.join("a/deep/big.bin"), root.join("b/same.bin")).unwrap();
        std::fs::write(root.join(".hidden"), b"x").unwrap();
        std::os::unix::fs::symlink(root.join("a"), root.join("b/to-a")).unwrap();
        std::os::unix::fs::symlink("/", root.join("b/to-root")).unwrap();

        let result = walk(root, 4);
        let t = &result.tree;
        let total = t.node(0);
        // big.bin, same.bin, .hidden, to-a, to-root.
        assert_eq!(total.files, 5);
        assert_eq!(total.dirs, 3);
        let a = find(t, 0, "a");
        let b = find(t, 0, "b");
        let big = t.node(find(t, find(t, a, "deep"), "big.bin"));
        let same = t.node(find(t, b, "same.bin"));
        // Whichever name came first holds the bytes, the other is a link.
        let (holder, link) = if big.flags & flags::LINK == 0 { (big, same) } else { (same, big) };
        assert_eq!(holder.size, 100_000);
        assert!(holder.alloc >= 100_000);
        assert_eq!((link.size, link.alloc, link.flags & flags::LINK), (0, 0, flags::LINK));
        let to_a = t.node(find(t, b, "to-a"));
        assert_eq!(to_a.flags & (flags::REPARSE | flags::DIR), flags::REPARSE);
        assert!(t.children(find(t, b, "to-a")).is_empty());
        assert_ne!(t.node(find(t, 0, ".hidden")).flags & flags::HIDDEN, 0);
        let link_bytes = to_a.size + t.node(find(t, b, "to-root")).size;
        assert_eq!(total.size, 100_000 + 1 + link_bytes);
        assert_eq!(result.denied, 0);
    }

    #[test]
    fn an_unreadable_folder_is_denied_and_the_rest_is_read() {
        let dir = TempDir::new("denied");
        let root = &dir.0;
        std::fs::create_dir_all(root.join("locked/inner")).unwrap();
        std::fs::write(root.join("locked/inner/f"), b"abc").unwrap();
        std::fs::write(root.join("open.txt"), b"hello").unwrap();
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_dir(root.join("locked")).is_ok() {
            eprintln!("running with rights that read a mode 000 folder: skipped");
            return;
        }
        let result = walk(root, 2);
        let t = &result.tree;
        assert_eq!(result.denied, 1);
        let locked = find(t, 0, "locked");
        assert_ne!(t.node(locked).flags & flags::DENIED, 0);
        assert!(t.children(locked).is_empty());
        assert_eq!(t.node(find(t, 0, "open.txt")).size, 5);
    }

    #[test]
    fn every_thread_count_finds_the_same_tree() {
        let dir = TempDir::new("threads");
        let root = &dir.0;
        for i in 0..40 {
            for j in 0..(i % 7) {
                let d = root.join(format!("d{i}/e{j}"));
                std::fs::create_dir_all(&d).unwrap();
                std::fs::write(d.join("f"), vec![0u8; i * 100 + j]).unwrap();
            }
            std::fs::create_dir_all(root.join(format!("d{i}"))).unwrap();
        }
        let one = walk(root, 1);
        for threads in [2, 8, 0, 64] {
            let many = walk(root, threads);
            let (a, b) = (one.tree.node(0), many.tree.node(0));
            assert_eq!((a.files, a.dirs, a.size, a.alloc), (b.files, b.dirs, b.size, b.alloc), "{threads} threads");
            assert_eq!(one.tree.len(), many.tree.len());
        }
        assert_eq!(one.tree.node(0).dirs, 40 + (0..40).map(|i| i % 7).sum::<u32>());
    }

    #[test]
    fn progress_counts_and_cancel_stops() {
        let dir = TempDir::new("progress");
        std::fs::create_dir(dir.0.join("x")).unwrap();
        std::fs::write(dir.0.join("x/f"), b"12345").unwrap();
        let progress = Progress::default();
        let options = ScanOptions { engine: Engine::Walk, threads: 3 };
        scan(&dir.0, &options, &progress).unwrap();
        assert_eq!(progress.files.load(Ordering::Relaxed), 1);
        assert_eq!(progress.dirs.load(Ordering::Relaxed), 1);
        assert_eq!(progress.bytes.load(Ordering::Relaxed), 5);
        progress.cancel.store(true, Ordering::Relaxed);
        assert!(matches!(scan(&dir.0, &options, &progress), Err(ScanError::Cancelled)));
    }

    #[test]
    fn threads_are_capped() {
        assert_eq!(threads(64), MAX_THREADS);
        assert_eq!(threads(3), 3);
        assert!((1..=MAX_THREADS).contains(&threads(0)));
    }

    #[test]
    fn auto_walks_a_folder_and_forced_ntfs_says_why_not() {
        let dir = TempDir::new("auto");
        let auto = scan(&dir.0, &ScanOptions::default(), &Progress::default()).unwrap();
        assert_eq!(auto.engine, Engine::Walk);
        for engine in [Engine::Ntfs, Engine::Mft] {
            let forced = ScanOptions { engine, threads: 0 };
            assert!(matches!(scan(&dir.0, &forced, &Progress::default()), Err(ScanError::NtfsUnavailable(_))));
        }
    }

    #[test]
    fn a_listing_cut_short_leaves_its_folder_denied() {
        const NOT_FOUND: u32 = 2;
        const DENIED: u32 = 5;
        const NO_MORE: u32 = 18;
        const DEVICE: u32 = 1117;
        assert_eq!(list_end(true, NO_MORE, true), ListEnd::Done);
        assert_eq!(list_end(true, NOT_FOUND, false), ListEnd::Done);
        assert_eq!(list_end(true, DENIED, true), ListEnd::Unread);
        assert_eq!(list_end(true, DEVICE, true), ListEnd::FallBack);
        assert_eq!(list_end(true, DEVICE, false), ListEnd::Unread);
        // After the first batch, only the end of the list is complete.
        assert_eq!(list_end(false, NO_MORE, true), ListEnd::Done);
        assert_eq!(list_end(false, DEVICE, true), ListEnd::Unread);
        assert_eq!(list_end(false, NOT_FOUND, false), ListEnd::Unread);
        assert_eq!(list_end(false, DENIED, false), ListEnd::Unread);

        let mut local = Local::new(0);
        local.deny(3);
        local.deny(3);
        assert_eq!(local.denied, vec![3]);
    }

    #[test]
    fn names_that_are_not_unicode_keep_a_path_that_opens() {
        use std::os::unix::ffi::OsStrExt;
        // APFS refuses a name that is not UTF-8: macOS never lists one.
        #[cfg(not(target_os = "macos"))]
        {
            let dir = TempDir::new("raw");
            let bad = std::ffi::OsStr::from_bytes(b"bad\xff name");
            std::fs::create_dir(dir.0.join(bad)).unwrap();
            std::fs::write(dir.0.join(bad).join("in.txt"), b"abc").unwrap();
            let result = walk(&dir.0, 2);
            let t = &result.tree;
            let folder = find(t, 0, "bad\u{fffd} name");
            assert_eq!(t.path(folder), dir.0.join(bad));
            assert_eq!(std::fs::read(t.path(find(t, folder, "in.txt"))).unwrap(), b"abc");
        }

        // A UTF-16 listing (Windows) with a lone surrogate, as merged.
        let mut local = Local::new(0);
        let units = [u16::from(b'a'), 0xd800, u16::from(b'b')];
        local.push_utf16(ROOT, &units, Entry::default());
        local.push_utf16(ROOT, &[u16::from(b'o'), u16::from(b'k')], Entry::default());
        let (t, _) = merge(Path::new("/v"), Entry::default(), vec![local]);
        assert_eq!(t.name(1), "a\u{fffd}b");
        assert_eq!(t.path(1).as_os_str().as_bytes(), b"/v/a\xed\xa0\x80b");
        assert_eq!(t.path(2), Path::new("/v/ok"));
    }

    #[test]
    fn long_paths_keep_every_utf16_unit() {
        let units = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let mut odd = units("C:/data/x");
        odd.push(0xd800);
        let mut want = units(r"\\?\C:\data\x");
        want.push(0xd800);
        assert_eq!(long_path_units(odd), want);
        assert_eq!(long_path_units(units(r"\\srv\share\a")), units(r"\\?\UNC\srv\share\a"));
        assert_eq!(long_path_units(units(r"\\?\D:\")), units(r"\\?\D:\"));
    }
}
