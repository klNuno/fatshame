//! Searches a folder off the UI thread: the biggest files under it, what
//! carries a name, the files of one type and their extensions.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::JoinHandle;

use fatshame_scan::{NodeId, Tree};

use crate::category::{Weight, ext_of};
use crate::subtree;

/// The most results listed.
pub const TOP: usize = 500;

/// What to look for below `focus`. With no text, files only.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub focus: NodeId,
    /// Lowercase; "" for any name.
    pub text: String,
    pub cat: Option<u8>,
    pub ext: Option<String>,
}

/// The files of one extension, "" for none.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtSum {
    pub ext: String,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// The biggest, biggest first, `TOP` at most.
    pub top: Vec<(NodeId, u64)>,
    /// How many there are in all, and what they weigh.
    pub count: u64,
    pub bytes: u64,
    /// With a category: every extension in it, biggest first, whatever
    /// extension was asked.
    pub exts: Vec<ExtSum>,
}

/// The extension files are counted under: `libfoo.so.1.2` is a `so`.
pub fn ext_key<'a>(name: &str, buf: &'a mut String) -> &'a str {
    if name.contains(".so.") {
        buf.clear();
        buf.push_str("so");
        return buf;
    }
    ext_of(name, buf)
}

/// Looks through everything below the folder asked; `None` once `stop`
/// said so.
pub fn find(tree: &Tree, cats: &[u8], q: &Query, stop: &(dyn Fn() -> bool + Sync)) -> Option<Found> {
    #[derive(Default)]
    struct Part {
        top: BinaryHeap<Reverse<(u64, Reverse<NodeId>)>>,
        count: u64,
        bytes: u64,
        exts: HashMap<String, (u64, u64)>,
        buf: String,
    }
    let weight = Weight::of(tree);
    let keep = |top: &mut BinaryHeap<_>, item| {
        top.push(Reverse(item));
        if top.len() > TOP {
            top.pop();
        }
    };
    let parts = subtree::fold(tree, q.focus, stop, Part::default, |part: &mut Part, id| {
        if tree.node(id).is_dir() {
            if q.text.is_empty() || q.cat.is_some() {
                return;
            }
        } else if q.cat.is_some_and(|c| c != cats[id as usize]) {
            return;
        }
        let name = tree.name(id);
        if !has(name, &q.text) {
            return;
        }
        let w = weight.get(tree, id);
        if q.cat.is_some() {
            let ext = ext_key(name, &mut part.buf);
            let sum = match part.exts.get_mut(ext) {
                Some(sum) => sum,
                None => part.exts.entry(ext.to_owned()).or_default(),
            };
            sum.0 += w;
            sum.1 += 1;
            if q.ext.as_deref().is_some_and(|e| e != part.buf) {
                return;
            }
        }
        part.count += 1;
        part.bytes += w;
        keep(&mut part.top, (w, Reverse(id)));
    })?;
    let mut all = Part::default();
    for part in parts {
        all.count += part.count;
        all.bytes += part.bytes;
        part.top.into_iter().for_each(|Reverse(item)| keep(&mut all.top, item));
        for (ext, (bytes, files)) in part.exts {
            let sum = all.exts.entry(ext).or_default();
            sum.0 += bytes;
            sum.1 += files;
        }
    }
    let mut exts: Vec<ExtSum> = all.exts.into_iter().map(|(ext, (bytes, files))| ExtSum { ext, bytes, files }).collect();
    exts.sort_unstable_by(|a, b| (b.bytes, b.files, &a.ext).cmp(&(a.bytes, a.files, &b.ext)));
    // Sorted by `Reverse`: the biggest come first.
    let top = all.top.into_sorted_vec().into_iter().map(|Reverse((w, Reverse(id)))| (id, w)).collect();
    Some(Found { top, count: all.count, bytes: all.bytes, exts })
}

/// `name` holds `text`, which is lowercase, in any case.
fn has(name: &str, text: &str) -> bool {
    let (n, t) = (name.as_bytes(), text.as_bytes());
    let Some(&first) = t.first() else { return true };
    if !text.is_ascii() {
        return name.to_lowercase().contains(text);
    }
    n.len() >= t.len() && (0..=n.len() - t.len()).any(|i| n[i].to_ascii_lowercase() == first && n[i..i + t.len()].eq_ignore_ascii_case(t))
}

struct Desk<Q> {
    /// The next question, and whether the worker is to end.
    next: Mutex<(Option<Q>, bool)>,
    bell: Condvar,
    /// Counts the questions: an answer in the making stops when it moves.
    turn: AtomicU64,
}

/// One background thread that answers the last question asked and drops the
/// ones before it. Dropping it stops the thread and waits for its end.
pub struct Worker<Q, R> {
    desk: Arc<Desk<Q>>,
    got: mpsc::Receiver<(Q, R)>,
    asked: Option<Q>,
    answer: Option<(Q, R)>,
    thread: Option<JoinHandle<()>>,
}

impl<Q: Clone + PartialEq + Send + 'static, R: Send + 'static> Worker<Q, R> {
    /// `work` gives up with `None` once the closure it is handed says so.
    pub fn new(ctx: egui::Context, work: impl Fn(&Q, &(dyn Fn() -> bool + Sync)) -> Option<R> + Send + 'static) -> Self {
        let desk = Arc::new(Desk { next: Mutex::new((None, false)), bell: Condvar::new(), turn: AtomicU64::new(0) });
        let (give, got) = mpsc::channel();
        let d = desk.clone();
        let thread = std::thread::spawn(move || {
            loop {
                let mut next = d.next.lock().unwrap_or_else(|e| e.into_inner());
                let q = loop {
                    if next.1 {
                        return;
                    }
                    match next.0.take() {
                        Some(q) => break q,
                        None => next = d.bell.wait(next).unwrap_or_else(|e| e.into_inner()),
                    }
                };
                let turn = d.turn.load(Ordering::Relaxed);
                drop(next);
                if let Some(r) = work(&q, &|| d.turn.load(Ordering::Relaxed) != turn) {
                    if give.send((q, r)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        Worker { desk, got, asked: None, answer: None, thread: Some(thread) }
    }

    fn tell(&self, change: impl FnOnce(&mut (Option<Q>, bool))) {
        let mut next = self.desk.next.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut next);
        self.desk.turn.fetch_add(1, Ordering::Relaxed);
        self.desk.bell.notify_one();
    }

    /// The answer to `q` once there is one, asking for it the first time.
    pub fn get(&mut self, q: &Q) -> Option<&R> {
        if self.asked.as_ref() != Some(q) {
            self.asked = Some(q.clone());
            if self.answer.as_ref().is_none_or(|(a, _)| a != q) {
                self.tell(|next| next.0 = Some(q.clone()));
            }
        }
        // A late answer to a question since dropped must not take the place
        // of the one asked last.
        for a in self.got.try_iter().filter(|(q, _)| self.asked.as_ref() == Some(q)) {
            self.answer = Some(a);
        }
        self.answer.as_ref().filter(|(a, _)| a == q).map(|(_, r)| r)
    }

    /// The last answer, whatever it answered.
    pub fn last(&self) -> Option<&R> {
        self.answer.as_ref().map(|(_, r)| r)
    }
}

impl<Q, R> Drop for Worker<Q, R> {
    fn drop(&mut self) {
        {
            let mut next = self.desk.next.lock().unwrap_or_else(|e| e.into_inner());
            next.1 = true;
            self.desk.turn.fetch_add(1, Ordering::Relaxed);
            self.desk.bell.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::categorize;
    use fatshame_scan::{Entry, NONE};
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    fn query(focus: NodeId, text: &str, cat: Option<u8>, ext: Option<&str>) -> Query {
        Query { focus, text: text.into(), cat, ext: ext.map(Into::into) }
    }

    fn below(tree: &Tree, id: NodeId, root: NodeId) -> bool {
        let mut at = tree.node(id).parent;
        while at != NONE && at != root {
            at = tree.node(at).parent;
        }
        at == root
    }

    #[test]
    fn it_finds_what_a_plain_look_at_every_node_finds() {
        let tree = subtree::tests::sample();
        let cats = categorize(&tree, &|| false).unwrap();
        let weight = Weight::of(&tree);
        let folder = *tree.children(tree.root()).iter().find(|&&k| tree.node(k).is_dir()).unwrap();
        for q in [
            query(0, "", None, None),
            query(folder, "", None, None),
            query(0, "7", None, None),
            query(0, "été", None, None),
            query(0, "", Some(cats[tree.children(0)[0] as usize]), None),
            query(0, "1", Some(crate::category::Category::Image as u8), Some("jpg")),
        ] {
            let mut all: Vec<(NodeId, u64)> = (1..tree.len() as NodeId)
                .filter(|&id| {
                    let dir = tree.node(id).is_dir();
                    below(&tree, id, q.focus)
                        && (!dir || (!q.text.is_empty() && q.cat.is_none()))
                        && q.cat.is_none_or(|c| c == cats[id as usize])
                        && tree.name(id).to_lowercase().contains(&q.text)
                        && q.ext.as_ref().is_none_or(|e| tree.name(id).to_lowercase().ends_with(&format!(".{e}")))
                })
                .map(|id| (id, weight.get(&tree, id)))
                .collect();
            all.sort_by_key(|&(id, w)| (Reverse(w), id));
            let found = find(&tree, &cats, &q, &|| false).unwrap();
            assert_eq!(found.count, all.len() as u64, "{q:?}");
            assert_eq!(found.bytes, all.iter().map(|a| a.1).sum::<u64>());
            all.truncate(TOP);
            assert!(found.top == all, "{q:?}");
            assert_eq!(found.exts.is_empty(), q.cat.is_none());
        }
    }

    #[test]
    fn extensions_weigh_what_the_map_shows_even_without_bytes_on_disk() {
        let mut tree = Tree::new("/r");
        for (name, size) in [("a.JPG", 30), ("b.jpg", 20), ("c.png", 70), ("lib.so.1.2", 5), ("Makefile", 9)] {
            tree.push(0, name, Entry { size, alloc: 0, ..Default::default() });
        }
        tree.finish();
        let cats = categorize(&tree, &|| false).unwrap();
        let of = |cat, ext| find(&tree, &cats, &query(0, "", Some(cat as u8), ext), &|| false).unwrap();
        use crate::category::Category;
        let images = of(Category::Image, Some("jpg"));
        let exts: Vec<_> = images.exts.iter().map(|e| (e.ext.as_str(), e.bytes, e.files)).collect();
        assert_eq!(exts, [("png", 70, 1), ("jpg", 50, 2)], "a share of nothing: every type at 0 %");
        assert_eq!((images.count, images.bytes), (2, 50), "the other extensions stay listed, not counted");
        assert_eq!(of(Category::Executable, None).exts[0].ext, "so");
        assert_eq!(of(Category::System, None).exts[0].ext, "");
    }

    #[test]
    fn the_last_question_wins_and_the_end_waits_for_no_answer() {
        let ctx = egui::Context::default();
        let stopped = Arc::new(AtomicBool::new(false));
        let s = stopped.clone();
        let mut w: Worker<u32, u32> = Worker::new(ctx, move |&q, stop| {
            // The first question never ends by itself.
            if q == 1 {
                while !stop() {
                    std::thread::yield_now();
                }
                s.store(true, Ordering::Relaxed);
                return None;
            }
            Some(q * 10)
        });
        assert_eq!(w.get(&1), None);
        std::thread::sleep(Duration::from_millis(20));
        let since = Instant::now();
        while w.get(&2).is_none() {
            assert!(since.elapsed() < Duration::from_secs(5), "stuck on the first question");
            std::thread::yield_now();
        }
        assert_eq!(w.get(&2), Some(&20));
        assert_eq!(w.last(), Some(&20));
        assert!(stopped.load(Ordering::Relaxed));
        assert_eq!(w.get(&1), None);
        drop(w);
    }

    #[test]
    fn going_back_to_an_answered_question_keeps_its_answer() {
        let done = Arc::new(AtomicU64::new(0));
        let d = done.clone();
        let mut w: Worker<u32, u32> = Worker::new(egui::Context::default(), move |&q, _| {
            d.fetch_add(1, Ordering::Relaxed);
            Some(q * 10)
        });
        let since = Instant::now();
        while w.get(&2).is_none() {
            assert!(since.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        // Another question, then the first again before the second's answer.
        w.get(&3);
        w.get(&2);
        while done.load(Ordering::Relaxed) < 2 {
            assert!(since.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(w.get(&2), Some(&20), "the late answer to 3 took its place for good");
    }
}
