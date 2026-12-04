//! The size tree: one flat array of nodes and one string buffer for names.
//!
//! An engine builds it in any order with [`Tree::push`] (a parent may arrive
//! after its children, as NTFS records do), then calls [`Tree::finish`], which
//! sums every folder, counts its files and lays out each folder's children
//! sorted by size on disk, biggest first. Readers only see finished trees.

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
    first_child: u32,
    child_count: u32,
    name: u32,
    name_len: u16,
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
    /// Children of every folder, contiguous per folder; filled by `finish`.
    kids: Vec<NodeId>,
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
            name_len: name.len() as u16,
            flags: entry.flags,
            size: entry.size,
            alloc: entry.alloc,
            files: u32::from(entry.flags & flags::DIR == 0),
            modified: entry.modified,
            ..Default::default()
        });
        self.finished = false;
        id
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
        let mut start = vec![0u32; n + 1];
        for node in &self.nodes[1..] {
            if (node.parent as usize) < n {
                start[node.parent as usize + 1] += 1;
            }
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut kids = vec![NONE; start[n] as usize];
        let mut fill = start.clone();
        for (id, node) in self.nodes.iter().enumerate().skip(1) {
            let p = node.parent as usize;
            if p < n {
                kids[fill[p] as usize] = id as NodeId;
                fill[p] += 1;
            }
        }
        for (id, node) in self.nodes.iter_mut().enumerate() {
            node.first_child = start[id];
            node.child_count = start[id + 1] - start[id];
            // A folder keeps its own bytes (an NTFS index takes clusters) and
            // gets its subtree's added below.
            if node.is_dir() {
                node.files = 0;
                node.dirs = 0;
            }
        }
        // Breadth-first order from the root, then sums in reverse: every
        // child is summed before its parent. A node met twice is a cycle.
        let mut order = Vec::with_capacity(n);
        let mut seen = vec![false; n];
        order.push(0 as NodeId);
        seen[0] = true;
        let mut i = 0;
        while i < order.len() {
            let id = order[i] as usize;
            i += 1;
            let range = start[id] as usize..start[id + 1] as usize;
            for &kid in &kids[range] {
                if !std::mem::replace(&mut seen[kid as usize], true) {
                    order.push(kid);
                }
            }
        }
        for &id in order.iter().rev() {
            let node = self.nodes[id as usize];
            if node.parent == NONE || id == 0 {
                continue;
            }
            let parent = &mut self.nodes[node.parent as usize];
            parent.size += node.size;
            parent.alloc += node.alloc;
            parent.files += node.files;
            parent.dirs += node.dirs + u32::from(node.is_dir());
            parent.modified = parent.modified.max(node.modified);
        }
        for id in 0..n {
            let range = start[id] as usize..start[id + 1] as usize;
            let nodes = &self.nodes;
            kids[range].sort_unstable_by(|&a, &b| {
                let (a, b) = (&nodes[a as usize], &nodes[b as usize]);
                b.alloc.cmp(&a.alloc).then(b.size.cmp(&a.size))
            });
        }
        self.kids = kids;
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
        let node = &self.nodes[id as usize];
        &self.names[node.name as usize..node.name as usize + node.name_len as usize]
    }

    /// Children sorted by size on disk, biggest first. Empty before `finish`.
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        if !self.finished {
            return &[];
        }
        let node = &self.nodes[id as usize];
        &self.kids[node.first_child as usize..(node.first_child + node.child_count) as usize]
    }

    /// The full path of a node: the root path joined with every name below it.
    pub fn path(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut at = id;
        while at != 0 && at != NONE {
            parts.push(self.name(at));
            at = self.nodes[at as usize].parent;
        }
        let mut path = self.root_path.clone();
        path.extend(parts.iter().rev());
        path
    }

    /// Bytes on disk and file count per extension (lowercase, without the
    /// dot; "" for none), biggest first.
    pub fn extensions(&self) -> Vec<ExtStat> {
        let mut map: std::collections::HashMap<String, ExtStat> = std::collections::HashMap::new();
        for id in 1..self.nodes.len() as NodeId {
            let node = &self.nodes[id as usize];
            if node.is_dir() || node.flags & flags::SYNTHETIC != 0 {
                continue;
            }
            let name = self.name(id);
            let ext = match name.rfind('.') {
                Some(dot) if dot > 0 && dot + 1 < name.len() && name.len() - dot <= 16 => &name[dot + 1..],
                _ => "",
            };
            let key = ext.to_ascii_lowercase();
            let stat = map.entry(key).or_insert_with_key(|k| ExtStat { ext: k.clone(), ..Default::default() });
            stat.size += node.size;
            stat.alloc += node.alloc;
            stat.files += 1;
        }
        let mut stats: Vec<_> = map.into_values().collect();
        stats.sort_unstable_by(|a, b| b.alloc.cmp(&a.alloc));
        stats
    }

    /// Bytes this tree holds in memory, for the RAM budget.
    pub fn heap_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>() + self.names.capacity() + self.kids.capacity() * 4
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExtStat {
    pub ext: String,
    pub size: u64,
    pub alloc: u64,
    pub files: u64,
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
        let exts = t.extensions();
        assert_eq!(exts[0].ext, "bin");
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
}
