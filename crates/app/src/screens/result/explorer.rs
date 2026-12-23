//! The folders beside the map: the scanned tree to open, biggest first. It
//! follows the map: the focus folder opens and scrolls into view, a row under
//! the pointer lights its tile, a click on a folder zooms the map there.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

use egui::{Align2, CursorIcon, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::{NONE, NodeId, Tree, flags};

use super::Event;
use super::map::View;
use crate::category::Weight;
use crate::i18n::{counted, t};
use crate::theme::{icons, og, pal, text};
use crate::widgets::{Ruler, font, swatch};
use crate::{fmt, skin};

const ROW_H: f32 = 26.0;
/// How far each level moves right, and the most all levels may.
const INDENT: f32 = 11.0;
const INDENT_MAX: f32 = 0.4;
/// Children shown per folder before a "more" row, and per click on it.
const PAGE: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Node { id: NodeId, depth: u16, w: u64, parent_w: u64 },
    /// A run of `parent`'s children not shown yet: from which rank, how many.
    More { parent: NodeId, depth: u16, from: usize, n: usize },
}

/// Which of a folder's children show, by rank (biggest first): ranges in
/// order, apart. The first page, ranks brought into view by a reveal, and
/// the pages loaded from the "more" rows between them.
#[derive(Clone, Debug, PartialEq)]
struct Page(Vec<Range<usize>>);

impl Default for Page {
    fn default() -> Page {
        Page(vec![Range { start: 0, end: PAGE }])
    }
}

impl Page {
    fn add(&mut self, r: Range<usize>) {
        if r.is_empty() {
            return;
        }
        self.0.push(r);
        self.0.sort_unstable_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(self.0.len());
        for r in self.0.drain(..) {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        self.0 = merged;
    }

    fn has(&self, i: usize) -> bool {
        self.0.iter().any(|r| r.contains(&i))
    }
}

#[derive(Default)]
pub struct Explorer {
    open: HashSet<NodeId>,
    pages: HashMap<NodeId, Page>,
    rows: Vec<Row>,
    dirty: bool,
    /// The focus and selection last followed: a change opens the way to
    /// them and scrolls them into view.
    followed: (Option<NodeId>, Option<NodeId>),
    reveal: Option<NodeId>,
    /// The scroll offset and the height in view, last frame.
    view: (f32, f32),
    menu_target: Option<NodeId>,
}

impl Explorer {
    /// Opens `id` and every folder above it, and pages far enough in each to
    /// show the next.
    fn open_to(&mut self, tree: &Tree, id: NodeId, open_self: bool) {
        let mut at = id;
        if open_self && tree.node(at).is_dir() {
            self.open.insert(at);
            self.dirty = true;
        }
        loop {
            let parent = tree.node(at).parent;
            if parent == NONE {
                break;
            }
            self.open.insert(parent);
            // A child past the first page shows on its own, not with every
            // sibling before it.
            if let Some(i) = tree.children(parent).iter().position(|&k| k == at) {
                let page = self.pages.entry(parent).or_default();
                if !page.has(i) {
                    page.add(i..i + 1);
                }
            }
            at = parent;
        }
        self.dirty = true;
    }

    /// Opens the folders in `top` that hold a quarter of it or more, while
    /// the rows of all of them fit in `room`.
    fn unfold(&mut self, tree: &Tree, weight: Weight, top: NodeId, room: usize) {
        let least = (weight.get(tree, top) / 4).max(1);
        let mut rows = 1 + tree.children(top).len();
        let mut to_do = VecDeque::from([top]);
        while let Some(id) = to_do.pop_front() {
            // Biggest first: past the first light one, all are.
            for &k in tree.children(id).iter().take_while(|&&k| weight.get(tree, k) >= least) {
                let n = tree.children(k).len();
                if n > 0 && rows + n <= room {
                    rows += n;
                    self.open.insert(k);
                    to_do.push_back(k);
                }
            }
        }
        self.dirty = true;
    }

    /// Shows the next page of the run of `n` children from rank `from`.
    fn load(&mut self, parent: NodeId, from: usize, n: usize) {
        self.pages.entry(parent).or_default().add(from..from + n.min(PAGE));
        self.dirty = true;
    }

    fn toggle(&mut self, id: NodeId) {
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
        self.dirty = true;
    }

    fn rebuild(&mut self, tree: &Tree, weight: Weight) {
        self.rows.clear();
        let root = tree.root();
        let w = weight.get(tree, root);
        self.rows.push(Row::Node { id: root, depth: 0, w, parent_w: w });
        flatten(tree, weight, &self.open, &self.pages, &mut self.rows, root, w, 1);
        self.dirty = false;
    }

    /// Forgets every row: the tree changed.
    pub fn refresh(&mut self) {
        self.rows.clear();
    }

    /// Lists the tree in `body`: what was asked, and the row under the
    /// pointer.
    pub fn show(&mut self, ui: &mut Ui, body: Rect, tree: &Tree, cats: &[u8], v: View) -> (Option<Event>, Option<NodeId>) {
        let weight = Weight::of(tree);
        if self.rows.is_empty() {
            self.dirty = true;
        }
        if self.followed.0.is_none() {
            self.unfold(tree, weight, v.focus, (body.height() / ROW_H) as usize);
        }
        if self.followed.0 != Some(v.focus) {
            self.open_to(tree, v.focus, true);
            self.reveal = Some(v.focus);
            self.followed.0 = Some(v.focus);
        }
        if self.followed.1 != v.selected {
            if let Some(s) = v.selected {
                self.open_to(tree, s, false);
                self.reveal = Some(s);
            }
            self.followed.1 = v.selected;
        }
        if self.dirty {
            self.rebuild(tree, weight);
        }

        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical().id_salt("explorer").auto_shrink([false, false]);
        if let Some(r) = self.reveal.take()
            && let Some(i) = self.rows.iter().position(|row| matches!(*row, Row::Node { id, .. } if id == r))
        {
            let y = i as f32 * ROW_H;
            let (off, h) = self.view;
            if y < off || y + ROW_H > off + h || h <= 0.0 {
                // A third of the way down, on a whole row.
                let lead = (h.max(ROW_H * 4.0) * 0.3 / ROW_H).floor() * ROW_H;
                area = area.vertical_scroll_offset((y - lead).max(0.0));
            }
        }
        let mut event = None;
        let mut hovered = None;
        let mut toggled = None;
        let mut more = None;
        let rows = &self.rows;
        let open = &self.open;
        let menu_target = &mut self.menu_target;
        let mut names = Ruler::new(ui.ctx(), font(text::BODY - 0.5));
        let t = pal();
        let out = area.show_rows(&mut child, ROW_H, rows.len(), |ui, range| {
            for &row in &rows[range] {
                let (rr, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let depth = match row {
                    Row::Node { depth, .. } | Row::More { depth, .. } => depth,
                };
                let x0 = rr.min.x + 10.0 + (depth as f32 * INDENT).min(rr.width() * INDENT_MAX);
                let cy = rr.center().y;
                match row {
                    Row::More { parent, from, n, .. } => {
                        ground(ui, rr, false, resp.hovered());
                        let s = t_more(n);
                        ui.painter().text(pos2(x0 + 15.0, cy), Align2::LEFT_CENTER, s, font(text::LIST), t.muted);
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            more = Some((parent, from, n));
                        }
                    }
                    Row::Node { id, w, parent_w, .. } => {
                        let node = tree.node(id);
                        let is_dir = node.is_dir();
                        ground(ui, rr, id == v.focus, v.selected == Some(id) || resp.hovered() || v.hot == Some(id));
                        let mut x = x0 + 15.0;
                        if is_dir && !tree.children(id).is_empty() {
                            let chev = Rect::from_center_size(pos2(x0 + 4.5, cy), vec2(18.0, ROW_H));
                            let c = ui.interact(chev, ui.scope_id().with(("chev", id)), Sense::click());
                            let color = if c.hovered() { t.fg } else { t.subtle };
                            icons::chevron(ui.painter(), chev.center(), 8.5, if open.contains(&id) { 1.0 } else { 0.0 }, color);
                            if c.clicked() {
                                toggled = Some(id);
                            }
                        } else if !is_dir {
                            swatch(ui.painter(), pos2(x0 + 4.5, cy), 9.0, t.category[cats[id as usize] as usize]);
                        }
                        let p = ui.painter();
                        if node.flags & flags::DENIED != 0 {
                            icons::lock(p, Rect::from_center_size(pos2(x + 5.0, cy), vec2(11.0, 11.0)), t.warning);
                            x += 16.0;
                        }
                        let cols = Columns::of(rr);
                        p.text(pos2(cols.size, cy), Align2::RIGHT_CENTER, fmt::bytes(w), font(text::LIST), t.muted);
                        // Its share of the folder holding it.
                        if let Some(gauge) = cols.gauge {
                            skin::gauge(p, gauge, (w as f64 / parent_w.max(1) as f64) as f32, t.gauge);
                        }
                        let name = names.fit(&super::name_of(tree, id), cols.name - x);
                        p.text(pos2(x, cy), Align2::LEFT_CENTER, name, font(text::BODY - 0.5), t.fg);
                        if resp.hovered() {
                            hovered = Some(id);
                        }
                        if resp.clicked() {
                            if !is_dir {
                                event = Some(Event::Select(id));
                            } else if id == v.focus {
                                toggled = Some(id);
                            } else {
                                event = Some(Event::Zoom(id));
                            }
                        }
                        if resp.secondary_clicked() {
                            *menu_target = Some(id);
                            event = Some(Event::Select(id));
                        }
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        if *menu_target == Some(id) {
                            resp.context_menu(|ui| {
                                if let Some(e) = super::menu(ui, tree, id, id, v.focus) {
                                    event = Some(e);
                                }
                            });
                        }
                    }
                }
            }
        });
        self.view = (out.state.clamped_offset().y, out.inner_rect.height());
        if let Some(id) = toggled {
            self.toggle(id);
        }
        if let Some((parent, from, n)) = more {
            self.load(parent, from, n);
        }
        // A folder zoomed into from here opens too.
        if let Some(Event::Zoom(id)) = event {
            self.open.insert(id);
            self.dirty = true;
        }
        (event, hovered)
    }
}

fn t_more(n: usize) -> String {
    counted(t().more_items, n as u64)
}

/// Under this width a row has no gauge: its name needs the room.
const WITH_GAUGE: f32 = 280.0;

/// A row's columns: the right end of its name, the gauge, and the right end
/// of the size.
pub struct Columns {
    pub name: f32,
    pub gauge: Option<Rect>,
    pub size: f32,
}

impl Columns {
    pub fn of(row: Rect) -> Columns {
        let size = row.max.x - 10.0;
        let h = if og() { 8.0 } else { 6.0 };
        let max = size - 66.0;
        let gauge = Rect::from_min_max(pos2(max - 54.0, row.center().y - h * 0.5), pos2(max, row.center().y + h * 0.5));
        if row.width() < WITH_GAUGE {
            return Columns { name: max, gauge: None, size };
        }
        Columns { name: gauge.min.x - 8.0, gauge: Some(gauge), size }
    }
}

/// A row's ground: the folder in view, or a row pointed at or selected.
pub fn ground(ui: &Ui, row: Rect, on: bool, hot: bool) {
    let row = row.shrink2(vec2(2.0, 0.0));
    if on && og() {
        skin::lit(ui.painter(), row.shrink(1.0), 4.0, 1.0);
        ui.painter().rect_filled(row.shrink(1.0), 4.0, skin::alpha(pal().row_on, 0.6));
    } else if on || hot {
        ui.painter().rect_filled(row, 4.0, if on { pal().row_on } else { pal().hover });
    }
}

/// Pushes the rows under the open folder `root`, depth first: the ranges of
/// children its page shows, a "more" row for each run left out. A loop
/// over a stack, not a recursion: a tree may nest thousands deep.
#[allow(clippy::too_many_arguments)]
fn flatten(
    tree: &Tree,
    weight: Weight,
    open: &HashSet<NodeId>,
    pages: &HashMap<NodeId, Page>,
    rows: &mut Vec<Row>,
    root: NodeId,
    w: u64,
    depth: u16,
) {
    /// An open folder whose rows are being pushed.
    struct Level {
        id: NodeId,
        w: u64,
        depth: u16,
        picks: Vec<(usize, NodeId)>,
        at: usize,
        /// The rank after the last child pushed.
        next: usize,
        len: usize,
    }
    let level = |id: NodeId, w: u64, depth: u16| -> Option<Level> {
        if !open.contains(&id) {
            return None;
        }
        // Biggest first under either weight: the tree sorts by bytes on
        // disk, then by size, and a tree without the first has none at all.
        let kids = tree.children(id);
        let len = kids.len();
        let default = Page::default();
        let page = pages.get(&id).unwrap_or(&default);
        let picks = page.0.iter().flat_map(|r| r.start.min(len)..r.end.min(len)).map(|i| (i, kids[i])).collect();
        Some(Level { id, w, depth, picks, at: 0, next: 0, len })
    };
    let mut stack: Vec<Level> = level(root, w, depth).into_iter().collect();
    while let Some(l) = stack.last_mut() {
        let Some(&(i, k)) = l.picks.get(l.at) else {
            if l.len > l.next {
                rows.push(Row::More { parent: l.id, depth: l.depth, from: l.next, n: l.len - l.next });
            }
            stack.pop();
            continue;
        };
        l.at += 1;
        if i > l.next {
            rows.push(Row::More { parent: l.id, depth: l.depth, from: l.next, n: i - l.next });
        }
        l.next = i + 1;
        let kw = weight.get(tree, k);
        rows.push(Row::Node { id: k, depth: l.depth, w: kw, parent_w: l.w });
        let d = l.depth.saturating_add(1);
        if let Some(child) = level(k, kw, d) {
            stack.push(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fatshame_scan::Entry;

    fn sample() -> (Tree, NodeId, NodeId) {
        let mut t = Tree::new("/r");
        let a = t.push(0, "a", Entry { flags: flags::DIR, ..Default::default() });
        let b = t.push(a, "b", Entry { flags: flags::DIR, ..Default::default() });
        for f in 0..(PAGE + 5) {
            let size = 4096 * (f as u64 + 1);
            t.push(b, &format!("f{f}"), Entry { size, alloc: size, ..Default::default() });
        }
        t.push(0, "z.bin", Entry { size: 1 << 20, alloc: 1 << 20, ..Default::default() });
        t.finish();
        (t, a, b)
    }

    fn ids(e: &Explorer) -> Vec<NodeId> {
        e.rows.iter().filter_map(|r| if let Row::Node { id, .. } = *r { Some(id) } else { None }).collect()
    }

    #[test]
    fn the_way_to_the_focus_opens_and_the_rest_stays_shut() {
        let (tree, a, b) = sample();
        let weight = Weight::of(&tree);
        let mut e = Explorer::default();
        e.open_to(&tree, b, true);
        e.rebuild(&tree, weight);
        let shown = ids(&e);
        assert_eq!(&shown[..3], &[tree.root(), a, b], "root, a, b in order");
        assert_eq!(shown.len(), 3 + PAGE + 1, "b's first page and z.bin");
        // Biggest first, then the rest of b on demand.
        let first = shown[3];
        assert_eq!(tree.name(first), format!("f{}", PAGE + 4));
        assert!(matches!(e.rows[3 + PAGE], Row::More { parent, n: 5, .. } if parent == b));
        e.toggle(a);
        e.rebuild(&tree, weight);
        assert_eq!(ids(&e).len(), 3, "root, a shut, z.bin");
    }

    #[test]
    fn the_heaviest_folders_open_at_first_while_they_fit() {
        let mut tree = Tree::new("/r");
        let dir = Entry { flags: flags::DIR, ..Default::default() };
        let mut folder = |parent, name: &str, files: usize, each: u64| {
            let id = tree.push(parent, name, dir);
            (0..files).for_each(|f| _ = tree.push(id, &format!("{name}{f}"), Entry { size: each, alloc: each, ..Default::default() }));
            id
        };
        let users = folder(0, "users", 0, 0);
        let me = folder(users, "me", 6, 50);
        let many = folder(0, "many", 400, 1);
        let light = folder(0, "light", 2, 10);
        tree.finish();
        let weight = Weight::of(&tree);
        let mut e = Explorer::default();
        e.unfold(&tree, weight, tree.root(), 30);
        assert!(e.open.contains(&users) && e.open.contains(&me), "a chain of heavy folders opens");
        assert!(!e.open.contains(&many), "400 rows push the rest out of view");
        assert!(!e.open.contains(&light));
        let mut e = Explorer::default();
        e.unfold(&tree, weight, tree.root(), 6);
        assert_eq!(e.open, HashSet::from([users]), "no more rows than the list shows");
    }

    #[test]
    fn a_selection_far_past_the_first_page_shows_alone() {
        let mut tree = Tree::new("/r");
        let big = tree.push(0, "big", Entry { flags: flags::DIR, ..Default::default() });
        for f in 0..(PAGE * 50) {
            let size = 4096 * (f as u64 + 1);
            tree.push(big, &format!("f{f}"), Entry { size, alloc: size, ..Default::default() });
        }
        tree.finish();
        let weight = Weight::of(&tree);
        let mut e = Explorer::default();
        let smallest = *tree.children(big).last().unwrap();
        e.open_to(&tree, smallest, false);
        e.rebuild(&tree, weight);
        assert!(ids(&e).contains(&smallest));
        assert!(e.rows.len() <= PAGE + 4, "{} rows for one file revealed", e.rows.len());
        // root, big, its first page, a "more" row for the run skipped, the file.
        assert!(matches!(e.rows[2 + PAGE], Row::More { n, .. } if n == PAGE * 49 - 1));
        assert!(matches!(e.rows[3 + PAGE], Row::Node { id, .. } if id == smallest));
        // Paging on fills the run before it.
        e.load(big, PAGE, PAGE * 49 - 1);
        e.rebuild(&tree, weight);
        assert_eq!(e.rows.len(), 2 + 2 * PAGE + 2);
    }

    #[test]
    fn more_loads_the_run_it_stands_for() {
        let mut tree = Tree::new("/r");
        let big = tree.push(0, "big", Entry { flags: flags::DIR, ..Default::default() });
        for f in 0..(PAGE * 50) {
            let size = 4096 * (f as u64 + 1);
            tree.push(big, &format!("f{f}"), Entry { size, alloc: size, ..Default::default() });
        }
        tree.finish();
        let weight = Weight::of(&tree);
        let mut e = Explorer::default();
        let middle = tree.children(big)[5000];
        e.open_to(&tree, middle, false);
        e.rebuild(&tree, weight);
        // The run after the revealed file: a click there loads its first page
        // below the file, not more of the first page above it.
        let after = e.rows.iter().position(|r| matches!(r, Row::Node { id, .. } if *id == middle)).unwrap() + 1;
        let Row::More { parent, from, n, .. } = e.rows[after] else { panic!("no run after the file") };
        assert_eq!((parent, from, n), (big, 5001, PAGE * 50 - 5001));
        e.load(parent, from, n);
        e.rebuild(&tree, weight);
        assert!(matches!(e.rows[after], Row::Node { id, .. } if id == tree.children(big)[5001]));
        assert_eq!(e.pages[&big], Page(vec![0..PAGE, 5000..5001 + PAGE]));
    }

    #[test]
    fn a_tree_without_bytes_on_disk_lists_by_size() {
        let mut tree = Tree::new("/r");
        for (name, size) in [("small", 10u64), ("big", 3000), ("mid", 200)] {
            tree.push(0, name, Entry { size, alloc: 0, ..Default::default() });
        }
        tree.finish();
        let weight = Weight::of(&tree);
        let mut e = Explorer::default();
        e.open_to(&tree, tree.root(), true);
        e.rebuild(&tree, weight);
        let names: Vec<&str> = ids(&e)[1..].iter().map(|&k| tree.name(k)).collect();
        assert_eq!(names, ["big", "mid", "small"]);
    }

    #[test]
    fn a_tree_thousands_deep_opens_without_overflow() {
        let mut tree = Tree::new("/r");
        let mut at = tree.root();
        for d in 0..20_000 {
            at = tree.push(at, &format!("d{d}"), Entry { flags: flags::DIR, ..Default::default() });
        }
        tree.push(at, "f", Entry { size: 1, alloc: 4096, ..Default::default() });
        tree.finish();
        let weight = Weight::of(&tree);
        let mut e = Explorer::default();
        e.open_to(&tree, at, true);
        e.rebuild(&tree, weight);
        assert_eq!(e.rows.len(), 20_002);
    }
}
