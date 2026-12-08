//! The bubble map: the focus folder's content as packed glossy bubbles, big
//! folders showing their own content inside, a click to zoom in.

use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use fatshame_scan::{NONE, NodeId, Tree};

use crate::category::{Category, Weight};
use crate::fmt;
use crate::gloss::{self, Look};
use crate::i18n::t;
use crate::pack::{self, Circle};
use crate::theme::{self, CATEGORY, PALETTE as P, motion, text};
use crate::widgets::{self, font, semi};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    File,
    Folder,
    /// The small items of a folder, summed in one bubble: how many.
    Rest(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Ball {
    /// The node, or the folder holding the small items of a `Rest`.
    pub id: NodeId,
    pub c: Pos2,
    pub r: f32,
    pub depth: u8,
    pub cat: u8,
    pub kind: Kind,
    /// What it weighs: bytes on disk, or bytes where the file system has no
    /// allocation.
    pub w: u64,
    /// One past the last ball drawn inside this one: balls are in pre-order.
    pub end: u32,
}

/// The most bubbles on the first level, and inside one bubble.
const TOP_MAX: usize = 160;
const INNER_MAX: usize = 70;
/// Under this share of their folder, items join the folder's rest bubble.
const TOP_MIN_SHARE: f64 = 0.0004;
const INNER_MIN_SHARE: f64 = 0.004;
/// A folder bubble this big (in points) shows its content inside.
const NEST_MIN_R: f32 = 24.0;
const MAX_DEPTH: u8 = 3;
const MAX_BALLS: usize = 3000;

/// The children of `id` worth a bubble, biggest first, and the rest: how
/// many and how much.
fn picks(tree: &Tree, weight: Weight, id: NodeId, max: usize, min_share: f64) -> (Vec<(NodeId, u64)>, u32, u64) {
    let mut kids: Vec<(NodeId, u64)> =
        tree.children(id).iter().map(|&k| (k, weight.get(tree, k))).filter(|&(_, w)| w > 0).collect();
    if !kids.is_sorted_by(|a, b| a.1 >= b.1) {
        kids.sort_by_key(|k| std::cmp::Reverse(k.1));
    }
    let total: u64 = kids.iter().map(|k| k.1).sum();
    let floor = (total as f64 * min_share) as u64;
    let keep = kids.iter().take(max).take_while(|k| k.1 >= floor.max(1)).count();
    let rest = &kids[keep..];
    let rest_w = rest.iter().map(|k| k.1).sum();
    let rest_n = rest.len() as u32;
    kids.truncate(keep);
    (kids, rest_n, rest_w)
}

/// Lays out the content of `focus` in `rect`, in pre-order.
pub fn layout(tree: &Tree, cats: &[u8], focus: NodeId, rect: Rect, out: &mut Vec<Ball>) {
    out.clear();
    let weight = Weight::of(tree);
    let (kids, rest_n, rest_w) = picks(tree, weight, focus, TOP_MAX, TOP_MIN_SHARE);
    let mut items: Vec<(NodeId, u64, Kind)> = kids.iter().map(|&(id, w)| (id, w, kind_of(tree, id))).collect();
    if rest_n > 0 && rest_w > 0 {
        items.push((focus, rest_w, Kind::Rest(rest_n)));
    }
    if items.is_empty() || rect.width() < 10.0 || rect.height() < 10.0 {
        return;
    }
    items.sort_by_key(|k| std::cmp::Reverse(k.1));
    let mut circles: Vec<Circle> = items.iter().map(|&(_, w, _)| Circle { x: 0.0, y: 0.0, r: (w as f64).sqrt() }).collect();
    pack::pack(&mut circles, (rect.width() / rect.height()) as f64);
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for c in &circles {
        x0 = x0.min(c.x - c.r);
        y0 = y0.min(c.y - c.r);
        x1 = x1.max(c.x + c.r);
        y1 = y1.max(c.y + c.r);
    }
    let area = rect.shrink(6.0);
    let s = (area.width() as f64 / (x1 - x0)).min(area.height() as f64 / (y1 - y0));
    let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    let center = area.center();
    for (&(id, w, kind), c) in items.iter().zip(&circles) {
        let at = pos2(center.x + ((c.x - mx) * s) as f32, center.y + ((c.y - my) * s) as f32);
        let r = (c.r * s) as f32;
        place(tree, cats, weight, (id, w, kind), at, r, 0, out);
    }
}

fn kind_of(tree: &Tree, id: NodeId) -> Kind {
    if tree.node(id).is_dir() { Kind::Folder } else { Kind::File }
}

/// Pushes one ball whose packed circle is (`c`, `r`), then its content.
#[allow(clippy::too_many_arguments)]
fn place(tree: &Tree, cats: &[u8], weight: Weight, item: (NodeId, u64, Kind), c: Pos2, r: f32, depth: u8, out: &mut Vec<Ball>) {
    let (id, w, kind) = item;
    // A gap between neighbours that grows a little with size.
    let drawn = (r * 0.975 - 0.6).max(r * 0.7);
    if drawn < 1.2 {
        return;
    }
    let cat = match kind {
        Kind::Rest(_) => Category::Other as u8,
        _ => cats[id as usize],
    };
    let at = out.len();
    out.push(Ball { id, c, r: drawn, depth, cat, kind, w, end: 0 });
    if kind == Kind::Folder && depth < MAX_DEPTH && drawn >= NEST_MIN_R && out.len() < MAX_BALLS {
        let max = ((drawn / 3.5) as usize).clamp(6, INNER_MAX);
        let (kids, rest_n, rest_w) = picks(tree, weight, id, max, INNER_MIN_SHARE);
        let mut items: Vec<(NodeId, u64, Kind)> = kids.iter().map(|&(k, w)| (k, w, kind_of(tree, k))).collect();
        if rest_n > 0 && rest_w > 0 {
            items.push((id, rest_w, Kind::Rest(rest_n)));
        }
        if !items.is_empty() {
            items.sort_by_key(|k| std::cmp::Reverse(k.1));
            let mut circles: Vec<Circle> = items.iter().map(|&(_, w, _)| Circle { x: 0.0, y: 0.0, r: (w as f64).sqrt() }).collect();
            pack::pack(&mut circles, 1.0);
            let e = pack::enclose(&circles);
            let k = (drawn * 0.86) as f64 / e.r.max(1e-9);
            for (&item, cc) in items.iter().zip(&circles) {
                let kc = pos2(c.x + ((cc.x - e.x) * k) as f32, c.y + ((cc.y - e.y) * k) as f32);
                place(tree, cats, weight, item, kc, (cc.r * k) as f32, depth + 1, out);
            }
        }
    }
    out[at].end = out.len() as u32;
}

pub enum MapEvent {
    Select(NodeId),
    Zoom(NodeId),
    Reveal(NodeId),
    Copy(NodeId),
}

/// The zoom in progress: the new level grows out of the bubble clicked, or
/// the old level shrinks back into its bubble.
#[derive(Clone, Copy)]
struct Zoom {
    born: f64,
    /// Where the content's centre starts and at what scale.
    from: Pos2,
    scale: f32,
}

#[derive(Default)]
pub struct MapView {
    key: Option<(NodeId, [i32; 4], Option<u8>)>,
    balls: Vec<Ball>,
    mesh: Arc<Mesh>,
    zoom: Option<Zoom>,
    menu_target: Option<NodeId>,
}

impl MapView {
    /// Paints the map in `rect`. `hot` is the node the list points at;
    /// `dim` keeps only one category lit.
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
        dim: Option<u8>,
    ) -> (Option<MapEvent>, Option<NodeId>) {
        let resp = ui.interact(rect, ui.scope_id().with("bubbles"), Sense::click());
        let now = ui.input(|i| i.time);
        let key = (focus, [rect.min.x as i32, rect.min.y as i32, rect.width() as i32, rect.height() as i32], dim);
        if self.key != Some(key) {
            let old_focus = self.key.map(|k| k.0);
            let mut balls = Vec::new();
            layout(tree, cats, focus, rect, &mut balls);
            if let Some(old) = old_focus.filter(|&f| f != focus) {
                self.zoom = zoom_between(&self.balls, &balls, old, focus, rect, now);
            }
            self.balls = balls;
            self.mesh = Arc::new(build_mesh(&self.balls, dim));
            self.key = Some(key);
        }

        let painter = ui.painter_at(rect);
        let center = rect.center();
        let (mut map_to, mut scale, mut fade) = (center, 1.0f32, 1.0f32);
        if let Some(z) = self.zoom {
            let t = ((now - z.born) / motion::ZOOM as f64).clamp(0.0, 1.0) as f32;
            if t >= 1.0 {
                self.zoom = None;
            } else {
                let e = 1.0 - (1.0 - t).powi(3);
                scale = (z.scale.ln() * (1.0 - e)).exp();
                map_to = z.from + (center - z.from) * e;
                fade = (t / 0.45).min(1.0);
                ui.ctx().request_repaint();
            }
        }
        let moving = self.zoom.is_some();
        if moving {
            let mut mesh = (*self.mesh).clone();
            for v in &mut mesh.vertices {
                v.pos = map_to + (v.pos - center) * scale;
                v.color = v.color.gamma_multiply(fade);
            }
            painter.add(Shape::mesh(mesh));
        } else {
            painter.add(Shape::Mesh(self.mesh.clone()));
        }

        if self.balls.is_empty() {
            // A folder of empty files is not an empty folder.
            let say = if tree.children(focus).is_empty() { t().empty_folder } else { t().weightless };
            painter.text(center, Align2::CENTER_CENTER, say, font(text::LABEL), P.fg_subtle);
        }

        let hovered = if moving { None } else { resp.hover_pos().and_then(|p| self.hit(p)) };
        if !moving {
            // Parents first (pre-order): a label that would cross one already
            // drawn is left out.
            let mut placed: Vec<Rect> = Vec::new();
            for (i, b) in self.balls.iter().enumerate() {
                paint_label(ui, &painter, tree, b, b.end as usize > i + 1, &mut placed);
            }
            // The list's row under the pointer, else the bubble under it.
            let ring = hovered.map(|i| self.balls[i]).or_else(|| hot.and_then(|h| self.find_drawn(tree, h, focus)));
            if let Some(b) = ring {
                painter.circle_stroke(b.c, b.r + 1.5, Stroke::new(2.0, gloss::alpha(Color32::WHITE, 0.9)));
            }
            if let Some(b) = selected.and_then(|s| self.find_drawn(tree, s, focus)).filter(|b| b.id != focus) {
                painter.circle_stroke(b.c, b.r + 3.5, Stroke::new(2.5, P.accent_light));
                painter.circle_stroke(b.c, b.r + 1.0, Stroke::new(1.5, P.sky_bottom));
            }
        }

        let mut event = None;
        // A right click off any bubble with a menu forgets the last target,
        // so no stale menu opens there.
        if resp.secondary_clicked() && hovered.is_none_or(|i| matches!(self.balls[i].kind, Kind::Rest(_))) {
            self.menu_target = None;
        }
        if let Some(i) = hovered {
            let b = self.balls[i];
            if resp.clicked() {
                match b.kind {
                    Kind::Folder => event = Some(MapEvent::Zoom(b.id)),
                    Kind::File => event = Some(MapEvent::Select(b.id)),
                    Kind::Rest(_) if b.id != focus => event = Some(MapEvent::Zoom(b.id)),
                    Kind::Rest(_) => {}
                }
            } else if resp.secondary_clicked() && !matches!(b.kind, Kind::Rest(_)) {
                self.menu_target = Some(b.id);
                event = Some(MapEvent::Select(b.id));
            }
            let cursor = if matches!(b.kind, Kind::Rest(_)) && b.id == focus { egui::CursorIcon::Default } else { egui::CursorIcon::PointingHand };
            ui.ctx().set_cursor_icon(cursor);
            let total = weight_of(tree, focus);
            resp.clone().on_hover_ui_at_pointer(|ui| tooltip(ui, tree, &b, total, focus));
        }
        if let Some(target) = self.menu_target {
            resp.context_menu(|ui| {
                if let Some(e) = menu(ui, tree, target, focus) {
                    event = Some(e);
                }
            });
        }
        (event, hovered.map(|i| self.balls[i]).filter(|b| !matches!(b.kind, Kind::Rest(_))).map(|b| b.id))
    }

    /// The deepest bubble under `p`, skipping specks too small to aim at.
    fn hit(&self, p: Pos2) -> Option<usize> {
        self.balls.iter().rposition(|b| b.r >= 4.0 && b.c.distance_sq(p) <= b.r * b.r)
    }

    /// The bubble of `id`, or of its nearest ancestor drawn under `focus`.
    fn find_drawn(&self, tree: &Tree, id: NodeId, focus: NodeId) -> Option<Ball> {
        let mut at = id;
        loop {
            if let Some(b) = self.balls.iter().find(|b| b.id == at && !matches!(b.kind, Kind::Rest(_))) {
                return Some(*b);
            }
            let parent = tree.node(at).parent;
            if at == focus || parent == NONE {
                return None;
            }
            at = parent;
        }
    }
}

/// The context menu for `target`, shared with the list.
pub fn menu(ui: &mut Ui, tree: &Tree, target: NodeId, focus: NodeId) -> Option<MapEvent> {
    let mut event = None;
    if tree.node(target).is_dir() && target != focus && ui.button(t().zoom_in).clicked() {
        event = Some(MapEvent::Zoom(target));
    }
    if ui.button(t().open_in_files).clicked() {
        event = Some(MapEvent::Reveal(target));
    }
    if ui.button(t().copy_path).clicked() {
        event = Some(MapEvent::Copy(target));
    }
    event
}

fn weight_of(tree: &Tree, id: NodeId) -> u64 {
    Weight::of(tree).get(tree, id)
}

/// The zoom from the level before to this one: in when the new focus is a
/// bubble of the old level, out when the old focus is a bubble of the new.
fn zoom_between(old: &[Ball], new: &[Ball], old_focus: NodeId, focus: NodeId, rect: Rect, now: f64) -> Option<Zoom> {
    let reach = rect.width().max(rect.height()) * 0.5;
    let is = |b: &&Ball, id: NodeId| b.id == id && !matches!(b.kind, Kind::Rest(_));
    if let Some(b) = old.iter().find(|b| is(b, focus)) {
        return Some(Zoom { born: now, from: b.c, scale: (b.r / reach).clamp(0.02, 1.0) });
    }
    if let Some(b) = new.iter().find(|b| is(b, old_focus)) {
        let scale = (reach / b.r.max(1.0)).clamp(1.0, 40.0);
        let c = rect.center();
        return Some(Zoom { born: now, from: c + (c - b.c) * scale, scale });
    }
    None
}

fn look(b: &Ball, dim: Option<u8>) -> Look {
    let presence = match dim {
        Some(cat) if cat != b.cat => 0.16,
        _ => 1.0,
    };
    match b.kind {
        Kind::Rest(_) => Look { color: theme::mix(P.fg_subtle, 0.5, P.sky_top), shell: 0.7, presence },
        _ => Look { color: CATEGORY[b.cat as usize], shell: 0.0, presence },
    }
}

fn build_mesh(balls: &[Ball], dim: Option<u8>) -> Mesh {
    let mut mesh = Mesh::default();
    let mut i = 0;
    while i < balls.len() {
        i = paint_ball(&mut mesh, balls, i, dim);
    }
    mesh
}

/// Paints ball `i` and what it holds; returns the index after them.
fn paint_ball(mesh: &mut Mesh, balls: &[Ball], i: usize, dim: Option<u8>) -> usize {
    let b = balls[i];
    let mut lk = look(&b, dim);
    let holds = b.end as usize > i + 1;
    if holds {
        lk.shell = 0.82;
    }
    gloss::bubble_body(mesh, b.c, b.r, lk);
    let mut j = i + 1;
    while j < b.end as usize {
        j = paint_ball(mesh, balls, j, dim);
    }
    gloss::bubble_shine(mesh, b.c, b.r, lk);
    b.end as usize
}

fn paint_label(ui: &Ui, p: &egui::Painter, tree: &Tree, b: &Ball, holds: bool, placed: &mut Vec<Rect>) {
    let min_r = if b.depth == 0 { 30.0 } else { 44.0 };
    if b.r < min_r {
        return;
    }
    let name = match b.kind {
        Kind::Rest(n) => t().small_items.replace("{n}", &fmt::count(n as u64)),
        _ => tree.name(b.id).to_owned(),
    };
    let size = fmt::bytes(b.w);
    if holds {
        // A bubble showing its content: one line along its top, on a soft
        // plate, so the content stays in view.
        let big = (b.r * 0.085).clamp(11.5, 20.0);
        let pad = (b.r * 0.07).max(8.0);
        let cy = b.c.y - b.r + pad + big * 0.6;
        let dy = b.c.y - cy;
        let chord = 2.0 * (b.r * b.r - dy * dy).max(0.0).sqrt() * 0.86;
        let size_w = widgets::text_width(ui, &size, font(big * 0.9));
        let name = widgets::fit(ui, &name, &semi(big), chord - size_w - 10.0);
        if too_cut(&name) {
            return;
        }
        let name_w = widgets::text_width(ui, &name, semi(big));
        let w = name_w + 8.0 + size_w;
        let area = Rect::from_center_size(pos2(b.c.x, cy), vec2(w + 8.0, big + 6.0));
        if placed.iter().any(|r| r.intersects(area)) {
            return;
        }
        placed.push(area);
        let mut plate = Mesh::default();
        gloss::glow(&mut plate, area.center(), w * 0.62 + 14.0, big * 1.3, 0.0, gloss::alpha(P.sky_bottom, 0.5));
        p.add(Shape::mesh(plate));
        let x = b.c.x - w * 0.5;
        widgets::heavy_on_color(p, pos2(x, cy), Align2::LEFT_CENTER, &name, big, P.fg);
        p.text(pos2(x + name_w + 8.0 + 0.5, cy + 1.0), Align2::LEFT_CENTER, &size, font(big * 0.9), P.ink);
        p.text(pos2(x + name_w + 8.0, cy), Align2::LEFT_CENTER, &size, font(big * 0.9), P.fg_muted);
        return;
    }
    let big = (b.r * 0.2).clamp(11.5, 28.0);
    let f = semi(big);
    let name = widgets::fit(ui, &name, &f, b.r * 1.6);
    if too_cut(&name) {
        return;
    }
    let sub = big * 0.78;
    let block = big + sub + 2.0;
    let top = b.c.y - block * 0.5;
    let name_w = widgets::text_width(ui, &name, f.clone());
    let size_w = widgets::text_width(ui, &size, semi(sub));
    let area = Rect::from_center_size(b.c, vec2(name_w.max(size_w) + 6.0, block + 4.0));
    if placed.iter().any(|r| r.intersects(area)) {
        return;
    }
    placed.push(area);
    widgets::heavy_on_color(p, pos2(b.c.x, top), Align2::CENTER_TOP, &name, big, P.fg);
    widgets::heavy_on_color(p, pos2(b.c.x, top + big + 2.0), Align2::CENTER_TOP, &size, sub, gloss::alpha(P.fg, 0.92));
}

/// A name cut so short it no longer says anything.
fn too_cut(name: &str) -> bool {
    name.is_empty() || (name.ends_with("...") && name.chars().count() < 7)
}

fn tooltip(ui: &mut Ui, tree: &Tree, b: &Ball, total: u64, focus: NodeId) {
    ui.set_max_width(380.0);
    match b.kind {
        Kind::Rest(n) => {
            ui.label(egui::RichText::new(t().small_items.replace("{n}", &fmt::count(n as u64))).font(semi(text::BODY)).color(P.fg));
            ui.label(egui::RichText::new(fmt::bytes(b.w)).font(semi(text::LABEL)).color(P.fg));
            ui.label(egui::RichText::new(tree.path(b.id).display().to_string()).color(P.fg_subtle).size(text::SMALL));
        }
        _ => {
            let n = tree.node(b.id);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                gloss::dot(ui.painter(), r.center(), 6.0, CATEGORY[b.cat as usize]);
                ui.label(egui::RichText::new(tree.name(b.id)).font(semi(text::LABEL)).color(P.fg));
            });
            ui.label(egui::RichText::new(tree.path(b.id).display().to_string()).color(P.fg_subtle).size(text::SMALL));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let w = b.w;
                ui.label(egui::RichText::new(fmt::bytes(w)).font(semi(text::LABEL)).color(P.fg));
                ui.label(egui::RichText::new(t().on_disk).color(P.fg_subtle).size(text::SMALL));
                let share = t().share.replace("{p}", &fmt::percent(w, total.max(1))).replace("{name}", &crumb(tree, focus));
                ui.label(egui::RichText::new(share).color(P.fg_muted).size(text::SMALL));
            });
            if n.is_dir() {
                let s = format!("{}, {}", crate::i18n::files(n.files as u64), crate::i18n::folders(n.dirs as u64));
                ui.label(egui::RichText::new(s).color(P.fg_muted).size(text::SMALL));
            } else {
                ui.label(egui::RichText::new(t().categories[b.cat as usize]).color(P.fg_muted).size(text::SMALL));
            }
            let date = fmt::date(n.modified);
            if !date.is_empty() {
                ui.label(egui::RichText::new(t().modified_on.replace("{d}", &date)).color(P.fg_subtle).size(text::SMALL));
            }
        }
    }
}

pub fn crumb(tree: &Tree, id: NodeId) -> String {
    if id == tree.root() { tree.root_path().display().to_string() } else { tree.name(id).to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fatshame_scan::{Entry, flags};

    fn sample() -> Tree {
        let mut t = Tree::new("/r");
        for d in 0..6 {
            let dir = t.push(0, &format!("d{d}"), Entry { flags: flags::DIR, ..Default::default() });
            for f in 0..40 {
                let size = (1 + f * f * (d + 1)) as u64 * 4096;
                t.push(dir, &format!("f{f}.mp4"), Entry { size, alloc: size, ..Default::default() });
            }
        }
        for f in 0..500 {
            t.push(0, &format!("tiny{f}.txt"), Entry { size: 10, alloc: 4096, ..Default::default() });
        }
        t.finish();
        t
    }

    #[test]
    fn bubbles_stay_inside_the_map_and_inside_their_folder() {
        let tree = sample();
        let cats = crate::category::categorize(&tree);
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(900.0, 500.0));
        let mut balls = Vec::new();
        layout(&tree, &cats, tree.root(), rect, &mut balls);
        assert!(balls.iter().any(|b| b.depth == 1), "no folder shows its content");
        for (i, b) in balls.iter().enumerate() {
            if b.depth == 0 {
                assert!(rect.expand(0.5).contains(b.c - vec2(b.r, b.r)) && rect.expand(0.5).contains(b.c + vec2(b.r, b.r)), "{b:?} leaves the map");
            }
            for k in &balls[i + 1..b.end as usize] {
                assert!(k.c.distance(b.c) + k.r <= b.r + 0.01, "{k:?} leaves {b:?}");
            }
        }
    }

    #[test]
    fn siblings_never_overlap() {
        let tree = sample();
        let cats = crate::category::categorize(&tree);
        let mut balls = Vec::new();
        layout(&tree, &cats, tree.root(), Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0)), &mut balls);
        let top: Vec<&Ball> = balls.iter().filter(|b| b.depth == 0).collect();
        for (i, a) in top.iter().enumerate() {
            for b in &top[i + 1..] {
                assert!(a.c.distance(b.c) + 0.01 >= a.r + b.r, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn small_items_join_one_bubble() {
        let tree = sample();
        let cats = crate::category::categorize(&tree);
        let mut balls = Vec::new();
        layout(&tree, &cats, tree.root(), Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0)), &mut balls);
        let top = balls.iter().filter(|b| b.depth == 0).count();
        assert!(top <= TOP_MAX + 1, "{top} bubbles on the first level");
        assert!(balls.iter().any(|b| b.depth == 0 && matches!(b.kind, Kind::Rest(n) if n > 0)), "no rest bubble");
    }

    #[test]
    fn bubble_areas_follow_sizes() {
        let tree = sample();
        let cats = crate::category::categorize(&tree);
        let mut balls = Vec::new();
        layout(&tree, &cats, tree.root(), Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0)), &mut balls);
        let dirs: Vec<&Ball> = balls.iter().filter(|b| b.depth == 0 && b.kind == Kind::Folder).collect();
        let (a, b) = (dirs[0], dirs[dirs.len() - 1]);
        let ratio_area = (a.r / b.r).powi(2);
        let ratio_size = tree.node(a.id).alloc as f32 / tree.node(b.id).alloc as f32;
        assert!((ratio_area / ratio_size - 1.0).abs() < 0.12, "areas {ratio_area} vs sizes {ratio_size}");
    }

    #[test]
    fn a_right_click_off_the_bubbles_opens_no_stale_menu() {
        let tree = sample();
        let cats = crate::category::categorize(&tree);
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        let mut map = MapView::default();
        let frame = |map: &mut MapView, at: Option<Pos2>| {
            let mut events = Vec::new();
            if let Some(p) = at {
                events.push(egui::Event::PointerMoved(p));
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
                }
            }
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                map.show(ui, screen, &tree, &cats, tree.root(), None, None, None);
            });
            out.textures_delta.clear();
        };
        frame(&mut map, None);
        let file = *map.balls.iter().filter(|b| b.kind == Kind::File).max_by(|a, b| a.r.total_cmp(&b.r)).unwrap();
        frame(&mut map, Some(file.c));
        assert_eq!(map.menu_target, Some(file.id));
        frame(&mut map, Some(pos2(2.0, 2.0)));
        assert_eq!(map.menu_target, None, "the menu of the last file stays armed off the bubbles");
    }
}
