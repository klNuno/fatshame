//! The treemap layout: squarified rectangles, nested into folders until they
//! get too small. Computed once per focus and size, then painted from cache.

use egui::{Rect, pos2, vec2};
use fatshame_scan::{NodeId, Tree};

/// A tile smaller than this (in square points) is folded into its folder's
/// "small items" tile.
const MIN_AREA: f32 = 30.0;
/// A folder at least this wide and tall shows its content.
const MIN_NEST: f32 = 18.0;
/// A folder this tall gets a title strip.
pub const HEADER_MIN_H: f32 = 44.0;
pub const HEADER_H: f32 = 17.0;
const PAD: f32 = 2.0;
const MAX_DEPTH: u8 = 24;
const MAX_TILES: usize = 80_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    /// A folder drawn as one block (too small to open).
    Folder,
    /// A folder drawn as a frame with its content inside.
    Frame { header: bool },
    /// The crumbs of a folder folded into one tile: the folder's id, the count.
    Rest(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub rect: Rect,
    pub id: NodeId,
    pub kind: Kind,
    pub depth: u8,
    pub cat: u8,
}

/// The weight a node takes: bytes on disk, or bytes when the file system
/// reports no allocation.
pub fn weight(tree: &Tree, id: NodeId, use_alloc: bool) -> u64 {
    let n = tree.node(id);
    if use_alloc { n.alloc } else { n.size }
}

pub fn layout(tree: &Tree, cats: &[u8], focus: NodeId, rect: Rect, out: &mut Vec<Tile>) {
    out.clear();
    let use_alloc = tree.node(tree.root()).alloc > 0;
    let mut stack: Vec<(NodeId, Rect, u8)> = vec![(focus, rect, 0)];
    let mut areas: Vec<f32> = Vec::new();
    let mut rects: Vec<Rect> = Vec::new();
    let mut kept: Vec<NodeId> = Vec::new();
    while let Some((dir, r, depth)) = stack.pop() {
        let total = weight(tree, dir, use_alloc);
        if total == 0 || r.width() < 1.0 || r.height() < 1.0 {
            continue;
        }
        let scale = r.area() as f64 / total as f64;
        areas.clear();
        kept.clear();
        let mut sum = 0u64;
        let kids = tree.children(dir);
        for &kid in kids {
            let w = weight(tree, kid, use_alloc);
            let a = (w as f64 * scale) as f32;
            if a < MIN_AREA {
                break;
            }
            areas.push(a);
            kept.push(kid);
            sum += w;
        }
        let rest_count = (kids.len() - kept.len()) as u32;
        let rest_area = (total.saturating_sub(sum) as f64 * scale) as f32;
        let has_rest = rest_area >= 1.0;
        if has_rest {
            areas.push(rest_area);
        }
        rects.clear();
        squarify(&areas, r, &mut rects);
        for (i, &kid) in kept.iter().enumerate() {
            let rc = rects[i];
            let node = tree.node(kid);
            let cat = cats[kid as usize];
            if !node.is_dir() {
                out.push(Tile { rect: rc, id: kid, kind: Kind::File, depth, cat });
                continue;
            }
            let can_nest = rc.width() >= MIN_NEST
                && rc.height() >= MIN_NEST
                && depth < MAX_DEPTH
                && out.len() < MAX_TILES
                && !tree.children(kid).is_empty();
            if !can_nest {
                out.push(Tile { rect: rc, id: kid, kind: Kind::Folder, depth, cat });
                continue;
            }
            let header = rc.height() >= HEADER_MIN_H && rc.width() >= 60.0;
            out.push(Tile { rect: rc, id: kid, kind: Kind::Frame { header }, depth, cat });
            let top = if header { HEADER_H } else { PAD };
            let inner = Rect::from_min_max(pos2(rc.min.x + PAD, rc.min.y + top), pos2(rc.max.x - PAD, rc.max.y - PAD));
            stack.push((kid, inner, depth + 1));
        }
        if has_rest && let Some(&rc) = rects.last() {
            out.push(Tile { rect: rc, id: dir, kind: Kind::Rest(rest_count), depth, cat: 8 });
        }
    }
}

/// Squarified treemap (Bruls, Huizing, van Wijk) of `areas`, biggest first,
/// summing to `rect`'s area. One rect per area, in the same order.
pub fn squarify(areas: &[f32], rect: Rect, out: &mut Vec<Rect>) {
    let mut r = rect;
    let mut i = 0;
    while i < areas.len() {
        let short = r.width().min(r.height()).max(1e-3);
        let mut j = i;
        let mut sum = 0.0f32;
        let mut best = f32::INFINITY;
        while j < areas.len() {
            let s = sum + areas[j];
            let worst = worst_ratio(areas[i], areas[j], s, short);
            if worst > best {
                break;
            }
            best = worst;
            sum = s;
            j += 1;
        }
        let last = j >= areas.len();
        if r.width() >= r.height() {
            // A column at the left.
            let w = if last { r.width() } else { (sum / r.height()).min(r.width()) };
            let mut y = r.min.y;
            for (k, &a) in areas[i..j].iter().enumerate() {
                let h = if k + i + 1 == j { r.max.y - y } else { a / w.max(1e-3) };
                out.push(Rect::from_min_size(pos2(r.min.x, y), vec2(w, h)));
                y += h;
            }
            r.min.x += w;
        } else {
            let h = if last { r.height() } else { (sum / r.width()).min(r.height()) };
            let mut x = r.min.x;
            for (k, &a) in areas[i..j].iter().enumerate() {
                let w = if k + i + 1 == j { r.max.x - x } else { a / h.max(1e-3) };
                out.push(Rect::from_min_size(pos2(x, r.min.y), vec2(w, h)));
                x += w;
            }
            r.min.y += h;
        }
        i = j;
    }
}

/// The worst aspect ratio of a row of areas between `max` and `min`, total
/// `sum`, laid along a side of length `side`.
fn worst_ratio(max: f32, min: f32, sum: f32, side: f32) -> f32 {
    let s2 = sum * sum;
    let w2 = side * side;
    (w2 * max / s2).max(s2 / (w2 * min))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squarify_fills_the_rect() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0));
        let areas = [60000.0, 60000.0, 40000.0, 30000.0, 20000.0, 20000.0, 10000.0];
        let mut out = Vec::new();
        squarify(&areas, rect, &mut out);
        assert_eq!(out.len(), areas.len());
        let total: f32 = out.iter().map(|r| r.area()).sum();
        assert!((total - 240_000.0).abs() < 1.0, "{total}");
        for (r, a) in out.iter().zip(areas) {
            assert!((r.area() - a).abs() / a < 0.01, "{r:?} {a}");
            assert!(rect.expand(0.01).contains_rect(*r));
        }
    }
}
