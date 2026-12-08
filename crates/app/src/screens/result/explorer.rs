//! The explorer beside the bubbles: the scanned tree as folders to open,
//! biggest first. It follows the map: the focus folder opens and scrolls into
//! view, a row under the pointer lights its bubble, a click on a folder zooms
//! the map there.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::{NONE, NodeId, Tree};

use super::bubbles::{self, MapEvent};
use crate::category::Weight;
use crate::fmt;
use crate::gloss;
use crate::i18n::t;
use crate::theme::{CATEGORY, PALETTE as P, icons, text};
use crate::widgets::{self, font, semi};

const ROW_H: f32 = 32.0;
const HEAD_H: f32 = 44.0;
/// How far each level moves right, and the most all levels may.
const INDENT: f32 = 14.0;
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

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        tree: &Tree,
        cats: &[u8],
        focus: NodeId,
        selected: Option<NodeId>,
        hot: Option<NodeId>,
    ) -> (Option<MapEvent>, Option<NodeId>) {
        let weight = Weight::of(tree);
        if self.rows.is_empty() {
            self.dirty = true;
        }
        if self.followed.0 != Some(focus) {
            self.open_to(tree, focus, true);
            self.reveal = Some(focus);
            self.followed.0 = Some(focus);
        }
        if self.followed.1 != selected {
            if let Some(s) = selected {
                self.open_to(tree, s, false);
                self.reveal = Some(s);
            }
            self.followed.1 = selected;
        }
        if self.dirty {
            self.rebuild(tree, weight);
        }

        let p = ui.painter().clone();
        gloss::glass(&p, rect, widgets::CARD_RADIUS, P.glass, P.glass_edge);
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
        widgets::section(&p, pos2(head.min.x + 16.0, head.center().y + 2.0), t().explorer);

        let body = Rect::from_min_max(pos2(rect.min.x + 6.0, head.max.y), pos2(rect.max.x - 6.0, rect.max.y - 6.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body);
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
        let out = area.show_rows(&mut child, ROW_H, rows.len(), |ui, range| {
            for &row in &rows[range] {
                let (rr, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let depth = match row {
                    Row::Node { depth, .. } | Row::More { depth, .. } => depth,
                };
                let x0 = rr.min.x + 4.0 + (depth as f32 * INDENT).min(rr.width() * INDENT_MAX);
                let cy = rr.center().y - 2.0;
                let p = ui.painter();
                match row {
                    Row::More { parent, from, n, .. } => {
                        if resp.hovered() {
                            p.rect_filled(rr, CornerRadius::same(9), P.glass_hover);
                        }
                        let s = t().more_items.replace("{n}", &fmt::count(n as u64));
                        p.text(pos2(x0 + 34.0, rr.center().y), Align2::LEFT_CENTER, s, font(text::SMALL), P.fg_muted);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            more = Some((parent, from, n));
                        }
                    }
                    Row::Node { id, w, parent_w, .. } => {
                        let node = tree.node(id);
                        let cat = cats[id as usize] as usize;
                        let is_dir = node.is_dir();
                        if id == focus {
                            p.rect_filled(rr, CornerRadius::same(9), gloss::alpha(P.accent, 0.34));
                        } else if selected == Some(id) || resp.hovered() || hot == Some(id) {
                            p.rect_filled(rr, CornerRadius::same(9), P.glass_hover);
                        }
                        if is_dir && !tree.children(id).is_empty() {
                            let chev = Rect::from_center_size(pos2(x0 + 8.0, rr.center().y), vec2(18.0, ROW_H));
                            let c = ui.interact(chev, ui.scope_id().with(("chev", id)), Sense::click());
                            let color = if c.hovered() { P.fg } else { P.fg_subtle };
                            let open = if open.contains(&id) { 1.0 } else { 0.0 };
                            icons::chevron(ui.painter(), pos2(x0 + 8.0, cy), 8.0, open, color);
                            if c.clicked() {
                                toggled = Some(id);
                            }
                        }
                        let p = ui.painter();
                        // A folder is a shell, as on the map; a file a solid ball.
                        let dot = pos2(x0 + 24.0, cy);
                        if is_dir {
                            let mut mesh = egui::epaint::Mesh::default();
                            gloss::bubble(&mut mesh, dot, 6.5, gloss::Look { color: CATEGORY[cat], shell: 0.82, presence: 1.0 });
                            p.add(egui::Shape::mesh(mesh));
                        } else {
                            gloss::dot(p, dot, 5.5, CATEGORY[cat]);
                        }
                        let x = x0 + 36.0;
                        let size = fmt::bytes(w);
                        let sf = if id == focus { semi(text::SMALL) } else { font(text::SMALL) };
                        let sw = widgets::text_width(ui, &size, sf.clone());
                        let nf = semi(text::BODY);
                        let name = widgets::fit(ui, &bubbles::crumb(tree, id), &nf, rr.max.x - 10.0 - sw - 10.0 - x);
                        p.text(pos2(x, cy), Align2::LEFT_CENTER, name, nf, P.fg);
                        p.text(pos2(rr.max.x - 10.0, cy), Align2::RIGHT_CENTER, size, sf, P.fg_muted);
                        // Its share of the folder holding it.
                        let gauge = Rect::from_min_max(pos2(x, rr.max.y - 6.0), pos2(rr.max.x - 10.0, rr.max.y - 3.5));
                        widgets::bar(p, gauge, (w as f64 / parent_w.max(1) as f64) as f32, CATEGORY[cat]);
                        if resp.hovered() {
                            hovered = Some(id);
                        }
                        if resp.clicked() {
                            if !is_dir {
                                event = Some(MapEvent::Select(id));
                            } else if id == focus {
                                toggled = Some(id);
                            } else {
                                event = Some(MapEvent::Zoom(id));
                            }
                        }
                        if resp.secondary_clicked() {
                            *menu_target = Some(id);
                            event = Some(MapEvent::Select(id));
                        }
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if *menu_target == Some(id) {
                            resp.context_menu(|ui| {
                                if let Some(e) = bubbles::menu(ui, tree, id, id, focus) {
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
        if let Some(MapEvent::Zoom(id)) = event {
            self.open.insert(id);
            self.dirty = true;
        }
        (event, hovered)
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
    use fatshame_scan::{Entry, flags};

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
