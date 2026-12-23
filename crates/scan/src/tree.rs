//! The size tree: one flat array of nodes and one string buffer for names.
//!
//! An engine builds it in any order with [`Tree::push`] (a parent may arrive
//! after its children, as NTFS records do), then calls [`Tree::finish`], which
//! sums every folder, counts its files and lays out each folder's children
//! sorted by size on disk, biggest first. Readers only see finished trees.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

pub type NodeId = u32;

/// No node: the root's parent, a node not linked yet.
pub const NONE: NodeId = u32::MAX;

pub mod flags {
    pub const DIR: u16 = 1;
    pub const HIDDEN: u16 = 1 << 1;
    pub const SYSTEM: u16 = 1 << 2;
    /// A junction or symlink: listed, never followed.
    pub const REPARSE: u16 = 1 << 3;
    /// A second name of a hard-linked file: listed with size 0 so the bytes
    /// count once.
    pub const LINK: u16 = 1 << 4;
    /// A folder that could not be read: its size is a lower bound.
    pub const DENIED: u16 = 1 << 5;
    /// Space with no file name: NTFS metadata, free-space bookkeeping, files
    /// whose parent was not found.
    pub const SYNTHETIC: u16 = 1 << 6;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Node {
    pub parent: NodeId,
    /// Start of the name in `Tree::names`; it ends where the next node's starts.
    name: u32,
    pub flags: u16,
    /// Logical bytes: the file's length, or the sum of a folder's subtree.
    pub size: u64,
    /// Bytes on disk: allocated clusters, or the sum of a folder's subtree.
    pub alloc: u64,
    /// Files in the subtree, 1 for a file.
    pub files: u32,
    /// Folders in the subtree, the folder itself excluded.
    pub dirs: u32,
    /// Last write time in Unix seconds; for a folder, the newest in its subtree.
    pub modified: u32,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        self.flags & flags::DIR != 0
    }
}

/// What an engine knows about one entry when it pushes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Entry {
    pub flags: u16,
    pub size: u64,
    pub alloc: u64,
    pub modified: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Tree {
    nodes: Vec<Node>,
    names: String,
    /// Names that are not valid Unicode, as the file system holds them,
    /// sorted by node id; `names` keeps their lossy form for display.
    raw: Vec<(NodeId, OsString)>,
    /// Children of every folder, contiguous per folder; filled by `finish`.
    kids: Vec<NodeId>,
    /// Where each node's children start in `kids`, one more entry than nodes:
    /// node `i` owns `kids[start[i]..start[i + 1]]`.
    start: Vec<u32>,
    /// The scanned path the root node stands for (`C:\`, `/home`).
    root_path: PathBuf,
    finished: bool,
}

impl Tree {
    /// A tree holding only its root folder, node 0.
    pub fn new(root_path: impl Into<PathBuf>) -> Self {
        let root_path = root_path.into();
        let mut tree = Tree { root_path, ..Default::default() };
        let name = tree.root_path.to_string_lossy().into_owned();
        tree.push(NONE, &name, Entry { flags: flags::DIR, ..Default::default() });
        tree
    }

    pub fn with_capacity(root_path: impl Into<PathBuf>, nodes: usize, name_bytes: usize) -> Self {
        let mut tree = Tree::new(root_path);
        tree.nodes.reserve(nodes);
        tree.names.reserve(name_bytes);
        tree
    }

    /// Adds a node. `parent` may be `NONE` and set later with
    /// [`Tree::set_parent`], or name a node pushed after this one.
    pub fn push(&mut self, parent: NodeId, name: &str, entry: Entry) -> NodeId {
        let id = self.nodes.len() as NodeId;
        let start = self.names.len() as u32;
        // Names past 65535 bytes do not exist on NTFS, ext4 or APFS.
        let name = truncate(name, u16::MAX as usize);
        self.names.push_str(name);
        self.nodes.push(Node {
            parent,
            name: start,
            flags: entry.flags,
            size: entry.size,
            alloc: entry.alloc,
            files: u32::from(entry.flags & flags::DIR == 0),
            dirs: 0,
            modified: entry.modified,
        });
        self.finished = false;
        id
    }

    /// Records the file system's own form of a name that is not valid
    /// Unicode, for [`Tree::path`]; the node's name stays the lossy one.
    pub fn set_raw_name(&mut self, id: NodeId, raw: OsString) {
        match self.raw.binary_search_by_key(&id, |r| r.0) {
            Ok(i) => self.raw[i].1 = raw,
            Err(i) => self.raw.insert(i, (id, raw)),
        }
    }

    /// The file system's own form of the name, when it is not valid Unicode.
    pub fn raw_name(&self, id: NodeId) -> Option<&OsStr> {
        self.raw.binary_search_by_key(&id, |r| r.0).ok().map(|i| self.raw[i].1.as_os_str())
    }

    pub fn set_parent(&mut self, id: NodeId, parent: NodeId) {
        self.nodes[id as usize].parent = parent;
        self.finished = false;
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.finished = false;
        &mut self.nodes[id as usize]
    }

    /// Sums folders and sorts children; call it once, after the last push.
    /// Nodes not reachable from the root
    /// (parent `NONE` or a cycle) keep their own values and are not listed.
    pub fn finish(&mut self) {
        let n = self.nodes.len();
        // Children grouped per parent: a counting sort on the parent id.
        // `start[p]` counts p's children, then holds where p's range ends,
        // then, filled from the last node back, where it starts.
        self.kids = Vec::new();
        self.start = Vec::new();
        let mut start = vec![0u32; n + 1];
        for node in &self.nodes[1..] {
            if (node.parent as usize) < n {
                start[node.parent as usize] += 1;
            }
        }
        let mut total = 0;
        for slot in &mut start[..n] {
            total += *slot;
            *slot = total;
        }
        start[n] = total;
        let mut kids = vec![NONE; total as usize];
        for id in (1..n).rev() {
            let p = self.nodes[id].parent as usize;
            if p < n {
                start[p] -= 1;
                kids[start[p] as usize] = id as NodeId;
            }
        }
        for node in self.nodes.iter_mut() {
            // A folder keeps its own bytes (an NTFS index takes clusters) and
            // gets its subtree's added below.
            if node.is_dir() {
                node.files = 0;
                node.dirs = 0;
            }
        }
        // Depth-first from the root, a folder summed into its parent once
        // all its children are: the stack is as deep as the tree, no
        // per-node scratch. Every node sits under one parent only, so none
        // is met twice; nodes on a parent cycle are not reached from the
        // root and stay out of the sums.
        let mut stack: Vec<(NodeId, u32)> = vec![(0, start[0])];
        while let Some(top) = stack.last_mut() {
            let id = top.0 as usize;
            if top.1 < start[id + 1] {
                let kid = kids[top.1 as usize];
                top.1 += 1;
                stack.push((kid, start[kid as usize]));
                continue;
            }
            stack.pop();
            if id == 0 {
                continue;
            }
            let node = self.nodes[id];
            let parent = &mut self.nodes[node.parent as usize];
            parent.size += node.size;
            parent.alloc += node.alloc;
            parent.files += node.files;
            parent.dirs += node.dirs + u32::from(node.is_dir());
            parent.modified = parent.modified.max(node.modified);
        }
        sort_children(&self.nodes, &start, &mut kids);
        self.kids = kids;
        self.start = start;
        // Growth slack of the build phase: up to half of each buffer.
        self.nodes.shrink_to_fit();
        self.names.shrink_to_fit();
        self.finished = true;
    }

    pub fn root(&self) -> NodeId {
        0
    }

    pub fn root_path(&self) -> &std::path::Path {
        &self.root_path
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn name(&self, id: NodeId) -> &str {
        let from = self.nodes[id as usize].name as usize;
        let to = self.nodes.get(id as usize + 1).map_or(self.names.len(), |next| next.name as usize);
        &self.names[from..to]
    }

    /// Children sorted by size on disk, biggest first. Empty before `finish`.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        if !self.finished {
            return &[];
        }
        &self.kids[self.start[id as usize] as usize..self.start[id as usize + 1] as usize]
    }

    /// The full path of a node: the root path joined with every name below it.
    pub fn path(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut at = id;
        while at != 0 && at != NONE {
            parts.push(self.raw_name(at).unwrap_or_else(|| OsStr::new(self.name(at))));
            at = self.nodes[at as usize].parent;
        }
        let mut path = self.root_path.clone();
        path.extend(parts.iter().rev());
        path
    }

    /// Takes a node and all it holds out of the tree, once the disk no longer
    /// has them: the folders above lose its bytes and counts and keep their
    /// place by size. Node ids stay as they were; the ones removed are no
    /// longer reached from the root. False for the root, or a node already out.
    pub fn remove(&mut self, id: NodeId) -> bool {
        let gone = self.nodes[id as usize];
        if !self.finished || id == self.root() || gone.parent == NONE {
            return false;
        }
        let Some(at) = self.place(gone.parent, id) else { return false };
        self.kids.remove(at);
        // Ranges lie in id order: every one past the parent's starts one earlier.
        for start in &mut self.start[gone.parent as usize + 1..] {
            *start -= 1;
        }
        self.nodes[id as usize].parent = NONE;
        let mut up = gone.parent;
        while up != NONE {
            let node = &mut self.nodes[up as usize];
            node.size = node.size.saturating_sub(gone.size);
            node.alloc = node.alloc.saturating_sub(gone.alloc);
            node.files = node.files.saturating_sub(gone.files);
            node.dirs = node.dirs.saturating_sub(gone.dirs + u32::from(gone.is_dir()));
            let parent = node.parent;
            if parent != NONE {
                self.sink(parent, up);
            }
            up = parent;
        }
        true
    }

    /// Where `kid` sits in `kids`, among its parent's children.
    fn place(&self, parent: NodeId, kid: NodeId) -> Option<usize> {
        let first = self.start[parent as usize] as usize;
        self.children(parent).iter().position(|&k| k == kid).map(|i| first + i)
    }

    /// Moves `kid`, which got smaller, past the siblings now bigger.
    fn sink(&mut self, parent: NodeId, kid: NodeId) {
        let Some(mut at) = self.place(parent, kid) else { return };
        let end = self.start[parent as usize + 1] as usize;
        while at + 1 < end && biggest_first(&self.nodes, self.kids[at], self.kids[at + 1]).is_gt() {
            self.kids.swap(at, at + 1);
            at += 1;
        }
    }

    /// Bytes this tree holds in memory, for the RAM budget.
    pub fn heap_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>() + self.names.capacity() + (self.kids.capacity() + self.start.capacity()) * 4
    }
}

/// The order of a folder's children: bytes on disk, then bytes.
fn biggest_first(nodes: &[Node], a: NodeId, b: NodeId) -> std::cmp::Ordering {
    let (a, b) = (&nodes[a as usize], &nodes[b as usize]);
    b.alloc.cmp(&a.alloc).then(b.size.cmp(&a.size))
}

/// Sorts every folder's range of `kids`, on a few threads for a big tree:
/// ranges lie in id order, so a run of ids owns a run of `kids`.
fn sort_children(nodes: &[Node], start: &[u32], kids: &mut [NodeId]) {
    let n = nodes.len();
    let threads = if n < 100_000 { 1 } else { std::thread::available_parallelism().map_or(1, |t| t.get().min(8)) };
    let sort = |ids: std::ops::Range<usize>, run: &mut [NodeId]| {
        let base = start[ids.start] as usize;
        for id in ids {
            let range = start[id] as usize - base..start[id + 1] as usize - base;
            if range.len() > 1 {
                run[range].sort_unstable_by(|&a, &b| biggest_first(nodes, a, b));
            }
        }
    };
    std::thread::scope(|scope| {
        let sort = &sort;
        let (mut from, mut rest) = (0, kids);
        for t in 1..=threads {
            // Cut where the children split evenly, not the ids.
            let to = if t == threads { n } else { start.partition_point(|&s| (s as usize) < start[n] as usize * t / threads).clamp(from, n) };
            let (run, after) = std::mem::take(&mut rest).split_at_mut((start[to] - start[from]) as usize);
            rest = after;
            let ids = from..to;
            from = to;
            if t == threads {
                sort(ids, run);
            } else if !run.is_empty() {
                scope.spawn(move || sort(ids, run));
            }
        }
    });
}

fn truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A UTF-16 name holding a lone surrogate as the platform's own string
/// (WTF-8 bytes off Windows); `None` for a valid name.
pub(crate) fn raw_utf16(units: &[u16]) -> Option<OsString> {
    if char::decode_utf16(units.iter().copied()).all(|c| c.is_ok()) {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        Some(OsString::from_wide(units))
    }
    #[cfg(not(windows))]
    {
        let mut bytes = Vec::with_capacity(units.len() * 3);
        for c in char::decode_utf16(units.iter().copied()) {
            match c {
                Ok(c) => bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
                Err(e) => {
                    let s = e.unpaired_surrogate();
                    bytes.extend_from_slice(&[0xe0 | (s >> 12) as u8, 0x80 | ((s >> 6) & 0x3f) as u8, 0x80 | (s & 0x3f) as u8]);
                }
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            Some(OsString::from_vec(bytes))
        }
        #[cfg(not(unix))]
        Some(OsString::from(String::from_utf8_lossy(&bytes).into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(size: u64) -> Entry {
        Entry { size, alloc: size.div_ceil(4096) * 4096, ..Default::default() }
    }
    fn dir() -> Entry {
        Entry { flags: flags::DIR, ..Default::default() }
    }

    #[test]
    fn sums_and_sorts_whatever_the_push_order() {
        let mut t = Tree::new("/r");
        // A child pushed before its parent, as NTFS records come.
        let small = t.push(NONE, "small.txt", file(10));
        let a = t.push(0, "a", dir());
        t.set_parent(small, a);
        let big = t.push(a, "big.bin", file(10_000));
        let b = t.push(0, "b", dir());
        t.push(b, "mid.iso", file(5_000));
        t.finish();
        let root = t.node(0);
        assert_eq!(root.size, 15_010);
        assert_eq!(root.files, 3);
        assert_eq!(root.dirs, 2);
        assert_eq!(t.children(0), &[a, b]);
        assert_eq!(t.children(a), &[big, small]);
        assert_eq!(t.path(big), PathBuf::from("/r/a/big.bin"));
    }

    #[test]
    fn a_node_takes_40_bytes() {
        assert_eq!(size_of::<Node>(), 40);
    }

    #[test]
    fn a_cycle_or_orphan_does_not_hang() {
        let mut t = Tree::new("/r");
        let a = t.push(NONE, "a", dir());
        let b = t.push(a, "b", dir());
        t.set_parent(a, b);
        let lost = t.push(NONE, "lost", file(1));
        t.finish();
        assert_eq!(t.node(0).size, 0);
        assert_eq!(t.node(lost).size, 1);
    }

    /// A tree big enough for the threads, sizes from a small generator.
    fn wide(nodes: u32) -> Tree {
        let mut t = Tree::new("/r");
        let mut dirs = vec![0];
        let mut x = 7u64;
        for i in 0..nodes {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let parent = dirs[(x >> 33) as usize % dirs.len()];
            if i % 9 == 0 {
                dirs.push(t.push(parent, "d", dir()));
            } else {
                t.push(parent, "f", file((x >> 40) % 50_000));
            }
        }
        t.finish();
        t
    }

    /// Every folder sums what it lists, biggest first.
    fn check(t: &Tree) {
        let mut stack = vec![t.root()];
        let mut met = 0;
        while let Some(id) = stack.pop() {
            let kids = t.children(id);
            assert!(kids.is_sorted_by(|&a, &b| biggest_first(&t.nodes, a, b).is_le()), "children of {id} out of order");
            let (mut size, mut alloc, mut files, mut dirs) = (0, 0, 0, 0);
            for &k in kids {
                let n = t.node(k);
                assert_eq!(n.parent, id);
                size += n.size;
                alloc += n.alloc;
                files += n.files;
                dirs += n.dirs + u32::from(n.is_dir());
                if n.is_dir() {
                    stack.push(k);
                }
            }
            let n = t.node(id);
            assert_eq!((n.size, n.alloc, n.files, n.dirs), (size, alloc, files, dirs), "sums of {id}");
            met += kids.len();
        }
        assert_eq!(met, (t.node(0).files + t.node(0).dirs) as usize);
    }

    #[test]
    fn a_big_tree_sorts_the_same_on_threads() {
        check(&wide(150_000));
    }

    #[test]
    fn a_removed_folder_leaves_the_sums_and_the_order_right() {
        let mut t = wide(5_000);
        // The biggest folder, a file deep down, then a small folder.
        let big = *t.children(0).iter().find(|&&k| t.node(k).is_dir()).unwrap();
        let file = (0..t.len() as u32).rev().find(|&i| !t.node(i).is_dir() && !t.path(i).starts_with(t.path(big))).unwrap();
        let before = *t.node(0);
        let taken = *t.node(big);
        assert!(t.remove(big));
        check(&t);
        assert_eq!(before.files - t.node(0).files, taken.files);
        assert_eq!(before.dirs - t.node(0).dirs, taken.dirs + 1);
        assert!(t.remove(file));
        check(&t);
        let last = *t.children(0).iter().rfind(|&&k| t.node(k).is_dir()).unwrap();
        assert!(t.remove(last));
        check(&t);
        assert!(!t.remove(last), "removed twice");
        assert!(!t.remove(0), "the root is not to remove");
        check(&t);
    }

    #[test]
    fn a_folder_made_small_moves_down() {
        let mut t = Tree::new("/r");
        let a = t.push(0, "a", dir());
        let big = t.push(a, "big", file(1 << 20));
        t.push(a, "small", file(10));
        let b = t.push(0, "b", dir());
        t.push(b, "mid", file(1 << 16));
        t.finish();
        assert_eq!(t.children(0), &[a, b]);
        assert!(t.remove(big));
        assert_eq!(t.children(0), &[b, a]);
        check(&t);
    }
}
