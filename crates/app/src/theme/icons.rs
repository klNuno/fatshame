//! Icons painted with egui shapes, so they stay sharp at any zoom and need no
//! SVG renderer. Shapes follow the line icons accshift draws
//! (`accshift-egui/src/icons.rs`).
//! Adapted from accshift (MIT), https://github.com/klNuno/accshift

use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind};

/// A folder: a tab and a body, filled.
pub fn folder(p: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), vec2(s, s * 0.8));
    let tab = Rect::from_min_size(r.min, vec2(r.width() * 0.45, r.height() * 0.3));
    let dim = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 200);
    p.rect_filled(tab, CornerRadius::same(1), dim);
    let body = Rect::from_min_max(pos2(r.min.x, r.min.y + r.height() * 0.18), r.max);
    p.rect_filled(body, CornerRadius::same(2), color);
}

/// A file: a sheet with a folded corner.
pub fn file(p: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), vec2(s * 0.72, s * 0.9));
    let fold = r.width() * 0.32;
    let pts = vec![
        r.min,
        pos2(r.max.x - fold, r.min.y),
        pos2(r.max.x, r.min.y + fold),
        r.max,
        pos2(r.min.x, r.max.y),
    ];
    p.add(PathShape::convex_polygon(pts, color, Stroke::NONE));
}

/// A chevron pointing right, or down when `open` (0..1 animates between).
pub fn chevron(p: &Painter, center: Pos2, size: f32, open: f32, color: Color32) {
    let a = open * std::f32::consts::FRAC_PI_2;
    let rot = |x: f32, y: f32| {
        let (s, c) = a.sin_cos();
        center + vec2(x * c - y * s, x * s + y * c) * size
    };
    let pts = vec![rot(-0.2, -0.4), rot(0.2, 0.0), rot(-0.2, 0.4)];
    p.add(PathShape::line(pts, PathStroke::new(1.6, color)));
}

/// A circular arrow, the rescan button.
pub fn refresh(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36;
    let n = 20;
    let start = -0.3f32;
    let end = start + std::f32::consts::TAU * 0.8;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let t = start + (end - start) * i as f32 / n as f32;
            c + vec2(t.cos(), t.sin()) * r
        })
        .collect();
    let tip = *pts.last().unwrap_or(&c);
    p.add(PathShape::line(pts, PathStroke::new(1.8, color)));
    let d = r * 0.55;
    let head = vec![tip + vec2(-d, -d * 0.15), tip, tip + vec2(d * 0.1, -d)];
    p.add(PathShape::line(head, PathStroke::new(1.8, color)));
}

/// A left arrow.
pub fn back(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.32;
    let stroke = Stroke::new(1.8, color);
    p.line_segment([c + vec2(s, 0.0), c + vec2(-s, 0.0)], stroke);
    p.add(PathShape::line(
        vec![c + vec2(-s * 0.1, -s * 0.9), c + vec2(-s, 0.0), c + vec2(-s * 0.1, s * 0.9)],
        PathStroke::new(1.8, color),
    ));
}

/// A plus sign.
pub fn plus(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.3;
    let stroke = Stroke::new(2.0, color);
    p.line_segment([c - vec2(s, 0.0), c + vec2(s, 0.0)], stroke);
    p.line_segment([c - vec2(0.0, s), c + vec2(0.0, s)], stroke);
}

/// A lightning bolt, the fast engine.
/// A lightning bolt, as two convex halves (a concave path feathers into spikes).
pub fn bolt(p: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let o = rect.center() - vec2(s, s) * 0.5;
    let at = |x: f32, y: f32| o + vec2(x, y) * s;
    p.add(PathShape::convex_polygon(
        vec![at(0.58, 0.04), at(0.20, 0.56), at(0.47, 0.56), at(0.53, 0.42)],
        color,
        Stroke::NONE,
    ));
    p.add(PathShape::convex_polygon(
        vec![at(0.53, 0.42), at(0.47, 0.56), at(0.40, 0.96), at(0.80, 0.42)],
        color,
        Stroke::NONE,
    ));
}

/// A drive: a rounded slab with a status light.
pub fn drive(p: &Painter, rect: Rect, color: Color32, light: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), vec2(s, s * 0.62));
    p.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.8, color), StrokeKind::Inside);
    let y = r.center().y;
    p.line_segment(
        [pos2(r.min.x + s * 0.16, y), pos2(r.min.x + s * 0.5, y)],
        Stroke::new(1.8, color),
    );
    p.circle_filled(pos2(r.max.x - s * 0.2, y), s * 0.07, light);
}

/// The small "i" of a details tooltip.
/// A shield: the elevation mark.
pub fn shield(p: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let o = rect.center() - vec2(s, s) * 0.5;
    let at = |x: f32, y: f32| o + vec2(x, y) * s;
    let pts = vec![
        at(0.5, 0.06),
        at(0.86, 0.2),
        at(0.84, 0.5),
        at(0.74, 0.72),
        at(0.5, 0.94),
        at(0.26, 0.72),
        at(0.16, 0.5),
        at(0.14, 0.2),
    ];
    p.add(PathShape::closed_line(pts, PathStroke::new(1.6, color)));
    p.add(PathShape::convex_polygon(
        vec![at(0.5, 0.2), at(0.72, 0.29), at(0.7, 0.5), at(0.62, 0.66), at(0.5, 0.78)],
        color,
        Stroke::NONE,
    ));
}

pub fn info(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5 - 1.0;
    p.circle_stroke(c, r, Stroke::new(1.2, color));
    p.line_segment([c + vec2(0.0, -r * 0.05), c + vec2(0.0, r * 0.5)], Stroke::new(1.5, color));
    p.circle_filled(c + vec2(0.0, -r * 0.45), 1.1, color);
}

/// A cross.
pub fn close(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.28;
    let stroke = Stroke::new(1.8, color);
    p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], stroke);
    p.line_segment([c + vec2(s, -s), c + vec2(-s, s)], stroke);
}
