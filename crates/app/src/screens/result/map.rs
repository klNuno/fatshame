//! The map: what the folder in view holds, each item a rectangle as big as
//! its share, folders showing their own content inside. A click selects a
//! file or goes into a folder.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, Mesh, Pos2, Rect, RichText, Sense, Shape, Ui, Vec2, pos2, vec2};
use fatshame_scan::{NONE, NodeId, Tree};

use super::Event;
use crate::category::Weight;
use crate::fmt;
use crate::i18n::{counted, is_french, t};
use crate::skin;
use crate::theme::{self, Theme, motion, pal, text};
use crate::widgets::{self, Ruler, font, semi, swatch};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    File,
    Folder,
    /// Items too small to show, summed: how many.
    Rest(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    /// The node, or the folder holding the small items of a `Rest`.
    pub id: NodeId,
    /// In points, on whole pixels.
    pub rect: Rect,
    pub depth: u8,
    pub cat: u8,
    pub kind: Kind,
    /// A folder with its name above its content.
    head: bool,
    /// A folder showing its content; one too small is a plain tile.
    open: bool,
    pub w: u64,
    /// One past the last tile inside this one: tiles are in pre-order.
    end: u32,
    /// The folder whose content shows inside: `id`, or the last of a chain
    /// of folders each holding little besides the next (`id`/a/b).
    pub deep: NodeId,
}

/// The height of a folder's name, and the room around its content.
const HEAD: f32 = 19.0;
const PAD: f32 = 2.0;
/// Items under this many square points join their folder's rest.
const MIN_AREA: f32 = 12.0;
/// A folder shows its content from this size on.
const OPEN_SIDE: f32 = 8.0;
const OPEN_AREA: f32 = 120.0;
const MAX_ITEMS: usize = 6_000;
const MAX_TILES: usize = 20_000;
/// A folder holding this share of its parent stands in for it: the two show
/// as one, "Users › me".
const CHAIN_SHARE: f64 = 0.97;

/// An area being filled, in physical pixels.
#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy)]
struct Item {
    id: NodeId,
    w: u64,
    kind: Kind,
}

struct Layout<'a> {
    tree: &'a Tree,
    cats: &'a [u8],
    weight: Weight,
    /// Physical pixels per point, and between two tiles.
    ppp: f32,
    gap: f32,
    out: Vec<Tile>,
}

/// The tiles of what `focus` holds, filling `rect`, in pre-order.
pub fn layout(tree: &Tree, cats: &[u8], focus: NodeId, rect: Rect, ppp: f32) -> Vec<Tile> {
    let gap = ppp.round().max(1.0);
    let mut l = Layout { tree, cats, weight: Weight::of(tree), ppp, gap, out: Vec::new() };
    let (x, y) = ((rect.min.x * ppp).ceil(), (rect.min.y * ppp).ceil());
    let area = Area { x, y, w: (rect.max.x * ppp).floor() - x + gap, h: (rect.max.y * ppp).floor() - y + gap };
    if area.w > 4.0 && area.h > 4.0 {
        l.fill(focus, None, area, 0);
    }
    l.out
}

impl Layout<'_> {
    /// Fills `area` with what `id` holds, and `skipped`: the items beside a
    /// chain of folders.
    fn fill(&mut self, id: NodeId, skipped: Option<Item>, area: Area, depth: u8) {
        let kids = self.tree.children(id);
        let w = |k: NodeId| self.weight.get(self.tree, k);
        let total = kids.iter().map(|&k| w(k)).sum::<u64>() + skipped.map_or(0, |s| s.w);
        if total == 0 {
            return;
        }
        // Square pixels per byte.
        let scale = f64::from(area.w) * f64::from(area.h) / total as f64;
        let least = (f64::from(MIN_AREA * self.ppp * self.ppp) / scale).max(1.0);
        // Biggest first under either weight: the tree sorts by bytes on disk,
        // then by size, and a tree without the first has none at all.
        let keep = kids.partition_point(|&k| w(k) as f64 >= least).min(MAX_ITEMS);
        let mut items: Vec<Item> = kids[..keep]
            .iter()
            .map(|&k| Item { id: k, w: w(k), kind: if self.tree.node(k).is_dir() { Kind::Folder } else { Kind::File } })
            .collect();
        let small = &kids[keep..];
        let small = &small[..small.partition_point(|&k| w(k) > 0)];
        let tail = Item { id, w: small.iter().map(|&k| w(k)).sum(), kind: Kind::Rest(small.len() as u32) };
        // What is only counted goes last, in the corner, however big.
        items.extend(skipped.into_iter().chain((tail.w > 0).then_some(tail)));
        self.squarify(id, &items, area, scale, depth);
    }

    /// Rows of tiles as square as they come, laid along the shorter side of
    /// what is left (Bruls, Huizing and van Wijk).
    fn squarify(&mut self, folder: NodeId, items: &[Item], area: Area, scale: f64, depth: u8) {
        let Area { mut x, mut y, mut w, mut h } = area;
        let size = |i: usize| (items[i].w as f64 * scale) as f32;
        let mut i = 0;
        while i < items.len() {
            let side = w.min(h);
            if side < 3.0 * self.ppp {
                break;
            }
            let (mut big, mut least) = (0.0f32, f32::MAX);
            let (mut sum, mut j, mut worst) = (0.0, i, f32::MAX);
            while j < items.len() {
                let a = size(j);
                let s = sum + a;
                (big, least) = (big.max(a), least.min(a));
                let ratio = (side * side * big / (s * s)).max(s * s / (side * side * least));
                if ratio > worst {
                    break;
                }
                (worst, sum) = (ratio, s);
                j += 1;
            }
            let j = j.max(i + 1);
            let thick = sum / side;
            let mut at = if w >= h { y } else { x };
            for (k, &item) in items.iter().enumerate().take(j).skip(i) {
                let len = size(k) / sum * side;
                let r = if w >= h { Area { x, y: at, w: thick, h: len } } else { Area { x: at, y, w: len, h: thick } };
                self.tile(item, r, depth);
                at += len;
            }
            if w >= h {
                x += thick;
                w -= thick;
            } else {
                y += thick;
                h -= thick;
            }
            i = j;
        }
        if i < items.len() {
            let left = &items[i..];
            let n = left.iter().map(|k| if let Kind::Rest(n) = k.kind { n } else { 1 }).sum();
            let rest = Item { id: folder, w: left.iter().map(|k| k.w).sum(), kind: Kind::Rest(n) };
            self.tile(rest, Area { x, y, w, h }, depth);
        }
    }

    fn tile(&mut self, item: Item, a: Area, depth: u8) {
        let (x, y) = (a.x.round(), a.y.round());
        let (w, h) = ((a.x + a.w).round() - x - self.gap, (a.y + a.h).round() - y - self.gap);
        if w < 1.0 || h < 1.0 {
            return;
        }
        let k = self.ppp;
        let rect = Rect::from_min_max(pos2(x / k, y / k), pos2((x + w) / k, (y + h) / k));
        let at = self.out.len();
        let cat = if matches!(item.kind, Kind::Rest(_)) { 0 } else { self.cats[item.id as usize] };
        self.out.push(Tile { id: item.id, rect, depth, cat, kind: item.kind, head: false, open: false, w: item.w, end: at as u32 + 1, deep: item.id });
        if item.kind != Kind::Folder {
            return;
        }
        let (deep, skipped) = chain(self.tree, self.weight, item.id);
        self.out[at].deep = deep;
        let (pw, ph) = (w / k, h / k);
        if pw.min(ph) < OPEN_SIDE || pw * ph < OPEN_AREA || at >= MAX_TILES || depth == u8::MAX || self.tree.children(deep).is_empty() {
            return;
        }
        let head = pw >= 46.0 && ph >= 40.0;
        let (pad, top) = ((PAD * k).round(), (HEAD * k).round());
        let inner = if head {
            Area { x: x + pad, y: y + top, w: w - 2.0 * pad + self.gap, h: h - top - pad + self.gap }
        } else {
            Area { x, y, w: w + self.gap, h: h + self.gap }
        };
        self.fill(deep, skipped, inner, depth + 1);
        let end = self.out.len();
        let tile = &mut self.out[at];
        (tile.head, tile.open, tile.end) = (head, end > at + 1, end as u32);
    }
}

/// The last folder of the chain from `id` down, each holding `CHAIN_SHARE`
/// of its parent; and what the chain holds besides.
fn chain(tree: &Tree, weight: Weight, id: NodeId) -> (NodeId, Option<Item>) {
    let (mut deep, mut n, mut w) = (id, 0u32, 0u64);
    while let Some(&k) = tree.children(deep).first() {
        let (kw, total) = (weight.get(tree, k), weight.get(tree, deep));
        if kw == 0 || !tree.node(k).is_dir() || (kw as f64) < total as f64 * CHAIN_SHARE {
            break;
        }
        let kids = tree.children(deep);
        n += kids.partition_point(|&k| weight.get(tree, k) > 0) as u32 - 1;
        w += kids[1..].iter().map(|&k| weight.get(tree, k)).sum::<u64>();
        deep = k;
    }
    (deep, (w > 0).then_some(Item { id, w, kind: Kind::Rest(n) }))
}

/// "Users › me" for a chain of folders; the middle of a long one is left out.
fn chain_name(tree: &Tree, tile: &Tile) -> String {
    let mut names = vec![tree.name(tile.deep)];
    let mut at = tile.deep;
    while at != tile.id && tree.node(at).parent != NONE {
        at = tree.node(at).parent;
        names.push(tree.name(at));
    }
    names.reverse();
    if names.len() > 4 {
        names.splice(1..names.len() - 2, ["..."]);
    }
    names.join(" › ")
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Name,
    Size,
    Head,
    HeadSize,
    Rest,
}

struct Label {
    at: Pos2,
    text: String,
    look: Look,
    tile: u32,
}

const LINE: f32 = 14.0;

/// What can be read on the tiles: names whole or broken between words,
/// never cut inside one, and sizes where there is room left.
fn labels(ctx: &egui::Context, tree: &Tree, tiles: &[Tile]) -> Vec<Label> {
    let mut out = Vec::new();
    let mut name = Ruler::new(ctx, font(text::SMALL));
    let mut bold = Ruler::new(ctx, semi(text::SMALL));
    let mut small = Ruler::new(ctx, font(text::SMALL - 1.0));
    for (i, tile) in tiles.iter().enumerate() {
        let (r, w, h) = (tile.rect, tile.rect.width(), tile.rect.height());
        let mut put = |x: f32, y: f32, text: String, look: Look| out.push(Label { at: r.min + vec2(x, y), text, look, tile: i as u32 });
        match tile.kind {
            Kind::Rest(n) => {
                let s = format!("+{}", fmt::count(u64::from(n)));
                if h >= 15.0 && small.width(&s) + 6.0 <= w {
                    put(3.0, 1.0, s, Look::Rest);
                }
            }
            Kind::Folder if tile.open => {
                if tile.head {
                    let size = fmt::bytes(tile.w);
                    let sw = if w > 150.0 { small.width(&size) } else { 0.0 };
                    let room = w - 12.0 - if sw > 0.0 { sw + 8.0 } else { 0.0 };
                    put(6.0, 2.0, bold.fit(&chain_name(tree, tile), room), Look::Head);
                    if sw > 0.0 {
                        put(w - 6.0 - sw, 3.0, size, Look::HeadSize);
                    }
                }
            }
            _ => {
                let lines = ((h - 6.0) / LINE).floor() as usize;
                let room = w - 10.0;
                let Some(shown) = fit_name(&mut name, tree.name(tile.id), room, lines.min(3)) else { continue };
                let n = shown.len();
                for (l, s) in shown.into_iter().enumerate() {
                    put(5.0, 3.0 + l as f32 * LINE, s.to_owned(), Look::Name);
                }
                let size = fmt::bytes(tile.w);
                if lines > n && small.width(&size) <= room {
                    put(5.0, 3.5 + n as f32 * LINE, size, Look::Size);
                }
            }
        }
    }
    out
}

/// `name` in `lines` lines of `room` points: whole, else without its
/// extension, else broken after `_`, `-` or a space. `None` when a word does
/// not fit.
fn fit_name<'n>(ruler: &mut Ruler, name: &'n str, room: f32, lines: usize) -> Option<Vec<&'n str>> {
    if room < 14.0 || lines == 0 || name.is_empty() {
        return None;
    }
    if ruler.width(name) <= room {
        return Some(vec![name]);
    }
    let stem = name.rfind('.').filter(|&d| d > 0).map_or(name, |d| &name[..d]);
    if ruler.width(stem) <= room {
        return Some(vec![stem]);
    }
    let mut out: Vec<&str> = Vec::new();
    let (mut from, mut to) = (0, 0);
    for word in stem.split_inclusive(['_', '-', ' ']) {
        let next = to + word.len();
        if ruler.width(&stem[from..next]) > room {
            if to == from || ruler.width(word) > room || out.len() + 1 == lines {
                return None;
            }
            out.push(&stem[from..to]);
            from = to;
        }
        to = next;
    }
    out.push(&stem[from..]);
    Some(out)
}

/// What the tiles were laid out for.
#[derive(Clone, Copy, PartialEq)]
struct Key {
    focus: NodeId,
    rect: Rect,
    ppp: f32,
    version: u32,
    french: bool,
}

/// The map going from one folder to another: the tile of the inner one grows
/// to the whole map, or shrinks back from it.
struct Zoom {
    born: f64,
    old: Vec<Tile>,
    /// The inner folder's tile, in the outer one's map.
    at: Rect,
    inward: bool,
}

#[derive(Default)]
pub struct MapView {
    key: Option<Key>,
    tiles: Vec<Tile>,
    /// The tile of every folder and file shown, chains included.
    index: HashMap<NodeId, u32>,
    labels: Vec<Label>,
    /// The tiles painted, in bands: see `skin::banded`.
    bands: Vec<(Rect, Arc<Mesh>)>,
    painted: Option<(Option<u8>, Theme)>,
    zoom: Option<Zoom>,
    menu_target: Option<NodeId>,
}

/// What the page tells the map.
#[derive(Clone, Copy, Default)]
pub struct View {
    pub focus: NodeId,
    /// Changes when the tree does.
    pub version: u32,
    pub selected: Option<NodeId>,
    /// The node the list's pointer is on.
    pub hot: Option<NodeId>,
    /// The one category to keep lit.
    pub only: Option<u8>,
}

impl MapView {
    /// Paints the map in `rect`: what was asked of it, and the node under
    /// the pointer.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, tree: &Tree, cats: &[u8], v: View) -> (Option<Event>, Option<NodeId>) {
        let resp = ui.interact(rect, ui.scope_id().with("map"), Sense::click());
        let now = ui.input(|i| i.time);
        let ppp = ui.ctx().pixels_per_point();
        let key = Key { focus: v.focus, rect, ppp, version: v.version, french: is_french() };
        if self.key != Some(key) {
            self.lay_out(ui.ctx(), tree, cats, key, now);
        }
        skin::panel(ui.painter(), rect, pal().map);
        let painter = ui.painter_at(rect);

        let mut moving = false;
        if let Some(z) = &self.zoom {
            let t = ((now - z.born) / f64::from(motion::ZOOM)).clamp(0.0, 1.0) as f32;
            if t < 1.0 {
                moving = true;
                self.paint_zoom(&painter, z, rect, 1.0 - (1.0 - t).powi(3), v.only);
                ui.ctx().request_repaint();
            }
        }
        if !moving {
            self.zoom = None;
            self.paint_still(&painter, rect, v.only);
        }
        if self.tiles.is_empty() {
            // A folder of empty files is not an empty folder.
            let say = if tree.children(v.focus).is_empty() { t().empty_folder } else { t().weightless };
            painter.text(rect.center(), Align2::CENTER_CENTER, say, font(text::LABEL), pal().muted);
        }

        let hovered = if moving { None } else { resp.hover_pos().and_then(|p| self.hit(p)).map(|i| self.tiles[i]) };
        if !moving {
            if let Some(tile) = v.selected.and_then(|s| self.drawn(tree, s, v.focus)) {
                skin::ring(&painter, tile.rect, 1.0);
            }
            // The tile under the pointer, else the one of the list's row.
            if let Some(tile) = hovered.or_else(|| v.hot.and_then(|h| self.drawn(tree, h, v.focus))) {
                skin::ring(&painter, tile.rect, 0.75);
            }
        }

        let mut event = None;
        // A right click off any item forgets the last target, so no stale
        // menu opens there.
        if resp.secondary_clicked() && hovered.is_none_or(|b| matches!(b.kind, Kind::Rest(_))) {
            self.menu_target = None;
        }
        if let Some(b) = hovered {
            let parent = tree.node(b.id).parent;
            if resp.double_clicked() && b.kind == Kind::File && parent != v.focus {
                event = Some(Event::Zoom(parent));
            } else if resp.clicked() {
                match b.kind {
                    Kind::Folder => event = Some(Event::Zoom(b.deep)),
                    Kind::File => event = Some(Event::Select(b.id)),
                    Kind::Rest(_) if b.id != v.focus => event = Some(Event::Zoom(b.id)),
                    Kind::Rest(_) => {}
                }
            } else if resp.secondary_clicked() && !matches!(b.kind, Kind::Rest(_)) {
                self.menu_target = Some(b.id);
                event = Some(Event::Select(b.id));
            }
            let still = matches!(b.kind, Kind::Rest(_)) && b.id == v.focus;
            ui.ctx().set_cursor_icon(if still { CursorIcon::Default } else { CursorIcon::PointingHand });
            resp.clone().on_hover_ui_at_pointer(|ui| widgets::tip(ui, 380.0, |ui| tooltip(ui, tree, &b, v.focus)));
        }
        if let Some(target) = self.menu_target {
            let zoom_to = self.zoom_target(target);
            resp.context_menu(|ui| {
                if let Some(e) = super::menu(ui, tree, target, zoom_to, v.focus) {
                    event = Some(e);
                }
            });
        }
        (event, hovered.filter(|b| !matches!(b.kind, Kind::Rest(_))).map(|b| b.id))
    }

    fn lay_out(&mut self, ctx: &egui::Context, tree: &Tree, cats: &[u8], key: Key, now: f64) {
        let inner = Rect::from_min_max(key.rect.min + Vec2::splat(PAD), key.rect.max - Vec2::splat(PAD));
        let tiles = layout(tree, cats, key.focus, inner, key.ppp);
        let old = std::mem::replace(&mut self.tiles, tiles);
        let old_index = std::mem::take(&mut self.index);
        for (i, tile) in self.tiles.iter().enumerate().filter(|(_, b)| !matches!(b.kind, Kind::Rest(_))) {
            let mut at = tile.deep;
            self.index.insert(at, i as u32);
            while at != tile.id {
                at = tree.node(at).parent;
                self.index.insert(at, i as u32);
            }
        }
        self.zoom = self.key.filter(|k| k.focus != key.focus && k.version == key.version && k.rect == key.rect).and_then(|k| {
            // The inner folder, or the nearest one above it, on the outer map.
            let (inward, at) = if below(tree, key.focus, k.focus) {
                (true, nearest(tree, &old_index, key.focus, k.focus).map(|i| old[i].rect))
            } else if below(tree, k.focus, key.focus) {
                (false, nearest(tree, &self.index, k.focus, key.focus).map(|i| self.tiles[i].rect))
            } else {
                (true, None)
            };
            let at = at?;
            Some(Zoom { born: now, old, at: Rect::from_center_size(at.center(), at.size().max(Vec2::splat(6.0))), inward })
        });
        self.labels = labels(ctx, tree, &self.tiles);
        self.painted = None;
        self.key = Some(key);
    }

    fn paint_still(&mut self, p: &egui::Painter, rect: Rect, only: Option<u8>) {
        let look = (only, theme::current());
        if self.painted != Some(look) {
            let px = 1.0 / p.pixels_per_point();
            self.bands = skin::bands(p, rect)
                .into_iter()
                .map(|band| {
                    let mut mesh = Mesh::default();
                    paint(&mut mesh, &self.tiles, band, |r| r, 1.0, only, px);
                    (band, Arc::new(mesh))
                })
                .collect();
            self.painted = Some(look);
        }
        for (band, mesh) in &self.bands {
            p.with_clip_rect(*band).add(Shape::Mesh(mesh.clone()));
        }
        let t = pal();
        for l in &self.labels {
            let tile = &self.tiles[l.tile as usize];
            let k = if only.is_some_and(|c| c != tile.cat) { 0.3 } else { 1.0 };
            let quiet = if theme::og() { t.fg } else { t.muted };
            match l.look {
                Look::Name => skin::tile_text(p, l.at, &l.text, font(text::SMALL), k),
                Look::Size => skin::tile_text(p, l.at, &l.text, font(text::SMALL - 1.0), k * skin::quiet()),
                Look::Head => _ = p.text(l.at, Align2::LEFT_TOP, &l.text, semi(text::SMALL), t.fg),
                Look::HeadSize => _ = p.text(l.at, Align2::LEFT_TOP, &l.text, font(text::SMALL - 1.0), quiet),
                Look::Rest => _ = p.text(l.at, Align2::LEFT_TOP, &l.text, font(text::SMALL - 1.0), quiet),
            }
        }
    }

    /// `e` of the way: the outer map seen closer and closer to the inner
    /// folder's tile, whose own map comes over it, or the way back.
    fn paint_zoom(&self, p: &egui::Painter, z: &Zoom, rect: Rect, e: f32, only: Option<u8>) {
        let px = 1.0 / p.pixels_per_point();
        let lerp = |a: Rect, b: Rect| Rect::from_min_max(a.min + (b.min - a.min) * e, a.max + (b.max - a.max) * e);
        let (outer, inner, at, k) = if z.inward {
            (&z.old, &self.tiles, lerp(z.at, rect), (e * 1.7).min(1.0))
        } else {
            (&self.tiles, &z.old, lerp(rect, z.at), (1.7 * (1.0 - e)).min(1.0))
        };
        let seen = |from: Rect| {
            let k = at.size() / from.size();
            move |r: Rect| Rect::from_min_max(at.min + (r.min - from.min) * k, at.min + (r.max - from.min) * k)
        };
        for band in skin::bands(p, rect) {
            let mut mesh = Mesh::default();
            paint(&mut mesh, outer, band, seen(z.at), 1.0, only, px);
            paint(&mut mesh, inner, band, seen(rect), k, only, px);
            p.with_clip_rect(band).add(Shape::mesh(mesh));
        }
    }

    /// Where a zoom on `id` goes: the last folder of its tile's chain, as a
    /// click on the tile does.
    fn zoom_target(&self, id: NodeId) -> NodeId {
        self.index.get(&id).map(|&i| &self.tiles[i as usize]).filter(|b| b.id == id).map_or(id, |b| b.deep)
    }

    /// The deepest tile under `p`.
    fn hit(&self, p: Pos2) -> Option<usize> {
        let (mut i, mut found) = (0, None);
        while let Some(tile) = self.tiles.get(i) {
            if tile.rect.contains(p) {
                found = Some(i);
                i += 1;
            } else {
                i = tile.end as usize;
            }
        }
        found
    }

    /// The tile of `id`, or of the nearest folder above it shown.
    fn drawn(&self, tree: &Tree, id: NodeId, focus: NodeId) -> Option<Tile> {
        nearest(tree, &self.index, id, focus).map(|i| self.tiles[i])
    }
}

fn nearest(tree: &Tree, index: &HashMap<NodeId, u32>, id: NodeId, focus: NodeId) -> Option<usize> {
    let mut at = id;
    while at != focus && at != NONE {
        if let Some(&i) = index.get(&at) {
            return Some(i as usize);
        }
        at = tree.node(at).parent;
    }
    None
}

/// `id` lies somewhere under `root`.
pub fn below(tree: &Tree, id: NodeId, root: NodeId) -> bool {
    let mut at = tree.node(id).parent;
    while at != NONE && at != root {
        at = tree.node(at).parent;
    }
    at == root
}

/// Paints the tiles `band` shows, moved by `to`, `k` of the way opaque.
fn paint(mesh: &mut Mesh, tiles: &[Tile], band: Rect, to: impl Fn(Rect) -> Rect, k: f32, only: Option<u8>, px: f32) {
    let t = pal();
    let mut i = 0;
    while let Some(tile) = tiles.get(i) {
        let r = to(tile.rect);
        if !r.intersects(band) || r.width() < px * 0.5 || r.height() < px * 0.5 {
            i = tile.end as usize;
            continue;
        }
        i += 1;
        let first = mesh.vertices.len();
        match tile.kind {
            Kind::Rest(_) => skin::stripes(mesh, r),
            Kind::Folder if tile.open => skin::folder(mesh, r, tile.depth as usize, px),
            _ => {
                let c = t.category[tile.cat as usize];
                skin::tile(mesh, r, t.tile_radius, px, if only.is_some_and(|o| o != tile.cat) { skin::dimmed(c) } else { c });
            }
        }
        if k < 1.0 {
            mesh.vertices[first..].iter_mut().for_each(|v| v.color = v.color.gamma_multiply(k));
        }
    }
}

fn tooltip(ui: &mut Ui, tree: &Tree, b: &Tile, focus: NodeId) {
    let p = pal();
    let line = |ui: &mut Ui, s: String, color: Color32| _ = ui.label(RichText::new(s).color(color).size(text::SMALL));
    let path = tree.path(b.id).display().to_string();
    if let Kind::Rest(n) = b.kind {
        ui.label(RichText::new(counted(t().small_items, u64::from(n))).font(semi(text::BODY)).color(p.fg));
        ui.label(RichText::new(fmt::bytes(b.w)).font(semi(text::LABEL)).color(p.fg));
        line(ui, path, p.subtle);
        return;
    }
    let n = tree.node(b.id);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
        swatch(ui.painter(), r.center(), 11.0, p.category[b.cat as usize]);
        ui.label(RichText::new(chain_name(tree, b)).font(semi(text::LABEL)).color(p.fg));
    });
    // The outer folder: the one the menu reveals, copies and moves.
    line(ui, path, p.subtle);
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(fmt::bytes(b.w)).font(semi(text::LABEL)).color(p.fg));
        let total = Weight::of(tree).get(tree, focus).max(1);
        line(ui, t().share.replace("{p}", &fmt::percent(b.w, total)).replace("{name}", &super::name_of(tree, focus)), p.muted);
    });
    let what = if n.is_dir() {
        format!("{}, {}", crate::i18n::files(u64::from(n.files)), crate::i18n::folders(u64::from(n.dirs)))
    } else {
        t().categories[b.cat as usize].to_owned()
    };
    line(ui, what, p.muted);
    let date = fmt::date(n.modified);
    if !date.is_empty() {
        line(ui, t().modified_on.replace("{d}", &date), p.subtle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fatshame_scan::{Entry, flags};

    const SCREEN: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 900.0, y: 600.0 } };

    fn dir() -> Entry {
        Entry { flags: flags::DIR, ..Default::default() }
    }

    fn file(size: u64) -> Entry {
        Entry { size, alloc: size, ..Default::default() }
    }

    fn cats(tree: &Tree) -> Vec<u8> {
        crate::category::categorize(tree, &|| false).unwrap()
    }

    fn sample() -> Tree {
        let mut t = Tree::new("/r");
        for d in 0..6 {
            let id = t.push(0, &format!("d{d}"), dir());
            for f in 0..40 {
                t.push(id, &format!("f{f}.mp4"), file((1 + f * f * (d + 1)) as u64 * 4096));
            }
        }
        for f in 0..500 {
            t.push(0, &format!("tiny{f}.txt"), file(4096));
        }
        t.finish();
        t
    }

    fn top(tiles: &[Tile]) -> Vec<Tile> {
        tiles.iter().filter(|b| b.depth == 0).copied().collect()
    }

    #[test]
    fn a_chain_of_lone_folders_shows_as_one() {
        // r/games/steam/common/{game0..}: each folder all but empty besides
        // the next one, as on a game drive.
        let mut t = Tree::new("/r");
        let games = t.push(0, "games", dir());
        let steam = t.push(games, "steam", dir());
        t.push(games, "notes.txt", file(1 << 29));
        let common = t.push(steam, "common", dir());
        for g in 0..8 {
            let game = t.push(common, &format!("game{g}"), dir());
            for f in 0..4 {
                t.push(game, &format!("pak{f}"), file((1 << 30) + (g * 4 + f) as u64 * (1 << 24)));
            }
        }
        let other = t.push(0, "other", dir());
        t.push(other, "a.bin", file(1 << 32));
        t.finish();
        let cats = cats(&t);
        let tiles = layout(&t, &cats, t.root(), SCREEN, 1.0);
        let at = tiles.iter().position(|b| b.id == games && b.kind == Kind::Folder).expect("games has a tile");
        assert_eq!(tiles[at].deep, common, "games' tile stands for games/steam/common");
        assert_eq!(chain_name(&t, &tiles[at]), "games › steam › common");
        assert!(tiles.iter().all(|b| b.id != steam && b.id != common), "a frame per lone folder");
        let inside: Vec<&Tile> = tiles[at + 1..tiles[at].end as usize].iter().filter(|b| b.depth == 1).collect();
        assert_eq!(inside.iter().filter(|b| b.kind == Kind::Folder && t.node(b.id).parent == common).count(), 8, "the games show at once");
        // The chain's other items (notes.txt) keep their weight in a tile.
        assert!(inside.iter().any(|b| b.id == games && b.kind == Kind::Rest(1) && b.w == 1 << 29));
        // Every folder of the chain is found on that tile, zooms out of it,
        // and its menu zooms where a click does.
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for id in [games, steam, common] {
                let mut map = MapView::default();
                let key = |focus| Key { focus, rect: SCREEN, ppp: 1.0, version: 0, french: false };
                map.lay_out(ui.ctx(), &t, &cats, key(t.root()), 0.0);
                assert_eq!(map.drawn(&t, id, t.root()).map(|b| b.id), Some(games));
                assert_eq!(map.zoom_target(games), common);
                let tile = map.drawn(&t, id, t.root()).unwrap().rect;
                map.lay_out(ui.ctx(), &t, &cats, key(id), 0.0);
                assert!(map.zoom.as_ref().is_some_and(|z| z.inward && z.at == tile), "no zoom into {}", t.name(id));
                map.lay_out(ui.ctx(), &t, &cats, key(t.root()), 0.0);
                assert!(map.zoom.as_ref().is_some_and(|z| !z.inward && z.at == tile), "no zoom out of {}", t.name(id));
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_long_chain_of_folders_lays_out_without_overflow() {
        let mut t = Tree::new("/r");
        let mut at = 0;
        for d in 0..20_000 {
            at = t.push(at, &format!("d{d}"), dir());
        }
        t.push(at, "f", file(4096));
        t.finish();
        let tiles = layout(&t, &cats(&t), t.root(), SCREEN, 1.0);
        assert_eq!((tiles.len(), tiles[0].deep), (2, at));
        assert_eq!(chain_name(&t, &tiles[0]), "d0 › ... › d19998 › d19999");
    }

    #[test]
    fn tiles_stay_inside_their_folder_and_never_overlap() {
        let tree = sample();
        let cats = cats(&tree);
        for ppp in [1.0, 1.25, 2.0] {
            let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(901.0, 503.0));
            let tiles = layout(&tree, &cats, tree.root(), rect, ppp);
            assert!(tiles.iter().any(|b| b.depth == 1), "no folder shows its content");
            let siblings = |list: Vec<Tile>, bounds: Rect| {
                for (i, a) in list.iter().enumerate() {
                    assert!(bounds.expand(0.01).contains_rect(a.rect), "{a:?} leaves {bounds:?}");
                    for b in &list[i + 1..] {
                        let common = a.rect.intersect(b.rect);
                        assert!(!common.is_positive(), "{a:?} overlaps {b:?}");
                    }
                }
            };
            siblings(top(&tiles), rect);
            for (i, b) in tiles.iter().enumerate() {
                let inside = tiles[i + 1..b.end as usize].iter().filter(|k| k.depth == b.depth + 1).copied().collect();
                siblings(inside, b.rect);
            }
        }
    }

    #[test]
    fn areas_follow_sizes_and_fill_the_map() {
        let tree = sample();
        let tiles = top(&layout(&tree, &cats(&tree), tree.root(), SCREEN, 1.0));
        let area = |b: &Tile| (b.rect.width() + 1.0) * (b.rect.height() + 1.0);
        let all: f32 = tiles.iter().map(area).sum();
        assert!((all / SCREEN.area() - 1.0).abs() < 0.02, "{all} of {}", SCREEN.area());
        let total = tree.node(tree.root()).alloc as f32;
        for b in tiles.iter().filter(|b| area(b) > 2000.0) {
            let (a, w) = (area(b) / all, b.w as f32 / total);
            assert!((a / w - 1.0).abs() < 0.05, "{a} of the map for {w} of the bytes");
        }
    }

    #[test]
    fn small_items_are_counted_in_one_tile() {
        let mut tree = Tree::new("/r");
        tree.push(0, "big", file(1 << 40));
        (0..50_000).for_each(|f| _ = tree.push(0, &format!("tiny{f}.txt"), file(1 << 20)));
        tree.finish();
        let tiles = layout(&tree, &cats(&tree), tree.root(), SCREEN, 1.0);
        assert_eq!(tiles.len(), 2, "{tiles:?}");
        assert!(tiles.iter().any(|b| b.kind == Kind::Rest(50_000) && b.id == tree.root()));
    }

    #[test]
    fn names_are_whole_or_broken_between_words() {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut r = Ruler::new(ui.ctx(), font(12.0));
            let w = r.width("holiday_photos.zip");
            assert_eq!(fit_name(&mut r, "holiday_photos.zip", w + 1.0, 3), Some(vec!["holiday_photos.zip"]));
            assert_eq!(fit_name(&mut r, "holiday_photos.zip", w - 1.0, 3), Some(vec!["holiday_photos"]));
            let word = r.width("holiday_") + 1.0;
            assert_eq!(fit_name(&mut r, "holiday_photos.zip", word, 3), Some(vec!["holiday_", "photos"]));
            assert_eq!(fit_name(&mut r, "holiday_photos.zip", word, 1), None);
            assert_eq!(fit_name(&mut r, "pagefile.sys", 20.0, 3), None);
            // A name that starts with a dot is no extension to leave out.
            let w = r.width(".gitconfig");
            assert_eq!(fit_name(&mut r, ".gitconfig", w + 1.0, 3), Some(vec![".gitconfig"]));
            assert_eq!(fit_name(&mut r, ".gitconfig", w - 1.0, 3), None);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_right_click_off_the_items_opens_no_stale_menu() {
        let tree = sample();
        let cats = cats(&tree);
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
                map.show(ui, screen, &tree, &cats, View { focus: tree.root(), ..Default::default() });
            });
            out.textures_delta.clear();
        };
        frame(&mut map, None);
        let area = |b: &&Tile| b.rect.area();
        let file = *map.tiles.iter().filter(|b| b.kind == Kind::File).max_by(|a, b| area(a).total_cmp(&area(b))).unwrap();
        frame(&mut map, Some(file.rect.center()));
        assert_eq!(map.menu_target, Some(file.id));
        frame(&mut map, Some(pos2(0.5, 0.5)));
        assert_eq!(map.menu_target, None, "the menu of the last file stays armed off the items");
    }
}
