//! Walks over millions of nodes, cut in pieces for a few threads. A walk can
//! be called off, and never recurses: a tree may nest thousands deep.

use std::sync::atomic::{AtomicUsize, Ordering};

use fatshame_scan::{NodeId, Tree};

/// Subtrees up to this many nodes are walked in one go.
const PIECE: u64 = 4096;

/// Threads for a walk: the scan's own count, never more than 8.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
}

fn count(tree: &Tree, id: NodeId) -> u64 {
    let n = tree.node(id);
    1 + if n.is_dir() { u64::from(n.files) + u64::from(n.dirs) } else { 0 }
}

/// The subtree of a folder in pieces: the folders cut open, each before the
/// ones cut inside it, and runs of siblings to walk whole, with the index
/// of the cut folder holding them.
pub struct Pieces<'t> {
    pub cut: Vec<(NodeId, Option<usize>)>,
    pub runs: Vec<(usize, &'t [NodeId])>,
}

pub fn pieces(tree: &Tree, root: NodeId) -> Pieces<'_> {
    let most = (count(tree, root) / (threads() as u64 * 16)).max(PIECE);
    let mut out = Pieces { cut: vec![(root, None)], runs: Vec::new() };
    let mut next = 0;
    while next < out.cut.len() {
        let kids = tree.children(out.cut[next].0);
        let (mut from, mut held) = (0, 0);
        for (i, &kid) in kids.iter().enumerate() {
            let n = count(tree, kid);
            if n > most {
                if from < i {
                    out.runs.push((next, &kids[from..i]));
                }
                (from, held) = (i + 1, 0);
                out.cut.push((kid, Some(next)));
            } else {
                held += n;
                if held >= most {
                    out.runs.push((next, &kids[from..=i]));
                    (from, held) = (i + 1, 0);
                }
            }
        }
        if from < kids.len() {
            out.runs.push((next, &kids[from..]));
        }
        next += 1;
    }
    out
}

/// Runs `work` on every index under `n` on a few threads; the results in
/// index order, or `None` once `stop` said so.
pub fn spread<T: Send>(n: usize, stop: &(dyn Fn() -> bool + Sync), work: &(dyn Fn(usize) -> T + Sync)) -> Option<Vec<T>> {
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();
        while !stop() {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break;
            }
            done.push((i, work(i)));
        }
        done
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..threads().min(n)).map(|_| s.spawn(run)).collect();
        let mut all = run();
        for t in others {
            all.extend(t.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        }
        all
    });
    if stop() || all.len() < n {
        return None;
    }
    all.sort_unstable_by_key(|(i, _)| *i);
    Some(all.into_iter().map(|(_, t)| t).collect())
}

/// Every node below `root`, each met once, folded into one value per piece:
/// the values, in no telling order.
pub fn fold<T: Send>(
    tree: &Tree,
    root: NodeId,
    stop: &(dyn Fn() -> bool + Sync),
    new: impl Fn() -> T + Sync,
    meet: impl Fn(&mut T, NodeId) + Sync,
) -> Option<Vec<T>> {
    let pieces = pieces(tree, root);
    let mut all = spread(pieces.runs.len(), stop, &|i| {
        let mut acc = new();
        let mut stack: Vec<NodeId> = pieces.runs[i].1.to_vec();
        while let Some(id) = stack.pop() {
            meet(&mut acc, id);
            stack.extend_from_slice(tree.children(id));
        }
        acc
    })?;
    let mut own = new();
    for &(id, _) in &pieces.cut[1..] {
        meet(&mut own, id);
    }
    all.push(own);
    Some(all)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use fatshame_scan::{Entry, NONE, flags};

    /// Thousands of folders and files, one folder with many files, a chain
    /// of folders, and nodes the root does not reach.
    pub fn sample() -> Tree {
        const EXTS: &[&str] = &["mp4", "JPG", "rs", "dll", "pdf", "so.1.2", "zip", "", "Été", "sys", "sqlite", "wav"];
        let mut t = Tree::new("/r");
        let mut dirs = vec![0u32];
        let mut x = 11u64;
        for i in 0..40_000u32 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let parent = dirs[(x >> 33) as usize % dirs.len()];
            if i % 11 == 0 {
                dirs.push(t.push(parent, &format!("dossier é{i}"), Entry { flags: flags::DIR, alloc: (x >> 50) & 4096, ..Default::default() }));
            } else {
                let size = (x >> 40) % 90_000;
                let ext = EXTS[(x >> 20) as usize % EXTS.len()];
                t.push(parent, &format!("f{i}.{ext}"), Entry { size, alloc: size.div_ceil(4096) * 4096, ..Default::default() });
            }
        }
        let flat = t.push(0, "flat", Entry { flags: flags::DIR, ..Default::default() });
        for i in 0..30_000 {
            t.push(flat, &format!("{i}.tmp"), Entry { size: 10, alloc: 4096, ..Default::default() });
        }
        let mut deep = t.push(0, "deep", Entry { flags: flags::DIR, ..Default::default() });
        for _ in 0..20_000 {
            deep = t.push(deep, "d", Entry { flags: flags::DIR, ..Default::default() });
        }
        t.push(deep, "end.mkv", Entry { size: 1 << 30, alloc: 1 << 30, ..Default::default() });
        let meta = t.push(0, "[meta]", Entry { flags: flags::DIR | flags::SYNTHETIC, ..Default::default() });
        t.push(meta, "$MFT", Entry { size: 1 << 28, alloc: 1 << 28, flags: flags::SYNTHETIC, ..Default::default() });
        t.push(NONE, "lost.mp4", Entry { size: 1 << 40, alloc: 1 << 40, ..Default::default() });
        t.finish();
        t
    }

    #[test]
    fn a_walk_meets_every_node_once() {
        let t = sample();
        for root in [0, *t.children(0).iter().find(|&&k| t.name(k) == "deep").unwrap()] {
            let lists = fold(&t, root, &|| false, Vec::new, |v: &mut Vec<NodeId>, id| v.push(id)).unwrap();
            let mut met: Vec<NodeId> = lists.into_iter().flatten().collect();
            met.sort_unstable();
            let mut want = Vec::new();
            let mut stack = vec![root];
            while let Some(id) = stack.pop() {
                want.extend_from_slice(t.children(id));
                stack.extend_from_slice(t.children(id));
            }
            want.sort_unstable();
            assert_eq!(met, want);
        }
    }

    #[test]
    fn a_walk_called_off_gives_nothing() {
        let t = sample();
        assert!(fold(&t, 0, &|| true, || 0, |n, _| *n += 1).is_none());
    }
}
