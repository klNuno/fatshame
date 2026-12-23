//! Icons painted with egui shapes, so they stay sharp at any zoom and need no
//! SVG renderer. Shapes follow the line icons accshift draws
//! (`accshift-egui/src/icons.rs`).
//! Adapted from accshift (MIT), https://github.com/klNuno/accshift

use egui::epaint::{PathShape, PathStroke};
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, vec2};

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

/// A plus sign.
pub fn plus(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.3;
    let stroke = Stroke::new(2.0, color);
    p.line_segment([c - vec2(s, 0.0), c + vec2(s, 0.0)], stroke);
    p.line_segment([c - vec2(0.0, s), c + vec2(0.0, s)], stroke);
}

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

/// A padlock: a shackle over a filled body.
pub fn lock(p: &Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height());
    let o = rect.center() - vec2(s, s) * 0.5;
    let at = |x: f32, y: f32| o + vec2(x, y) * s;
    let arc: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
            at(0.5 + 0.24 * a.cos(), 0.36 + 0.26 * a.sin())
        })
        .collect();
    p.line_segment([at(0.26, 0.36), at(0.26, 0.5)], Stroke::new(1.6, color));
    p.line_segment([at(0.74, 0.36), at(0.74, 0.5)], Stroke::new(1.6, color));
    p.add(PathShape::line(arc, PathStroke::new(1.6, color)));
    p.rect_filled(Rect::from_min_max(at(0.14, 0.46), at(0.86, 0.96)), CornerRadius::same(2), color);
}

/// A cross.
pub fn close(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.28;
    let stroke = Stroke::new(1.8, color);
    p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], stroke);
    p.line_segment([c + vec2(s, -s), c + vec2(-s, s)], stroke);
}

/// An arrow pointing up.
pub fn up(p: &Painter, rect: Rect, color: Color32) {
    let at = grid(rect);
    let stroke = Stroke::new(1.6, color);
    p.line_segment([at(8.0, 13.0), at(8.0, 3.2)], stroke);
    p.add(PathShape::line(vec![at(3.8, 7.2), at(8.0, 3.0), at(12.2, 7.2)], PathStroke::new(1.6, color)));
}

/// A gear: a hub and eight teeth.
pub fn gear(p: &Painter, rect: Rect, color: Color32) {
    let at = grid(rect);
    let s = rect.width() / 16.0;
    p.circle_stroke(at(8.0, 8.0), 3.6 * s, Stroke::new(1.6, color));
    for i in 0..8 {
        let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        p.line_segment([at(8.0 + x * 4.6, 8.0 + y * 4.6), at(8.0 + x * 6.7, 8.0 + y * 6.7)], Stroke::new(1.9, color));
    }
}

/// A magnifying glass.
pub fn search(p: &Painter, rect: Rect, color: Color32) {
    let at = grid(rect);
    p.circle_stroke(at(7.0, 7.0), 4.2 * rect.width() / 16.0, Stroke::new(1.6, color));
    p.line_segment([at(10.2, 10.2), at(13.6, 13.6)], Stroke::new(1.8, color));
}

/// A bin.
pub fn trash(p: &Painter, rect: Rect, color: Color32) {
    let at = grid(rect);
    let (thin, line) = (Stroke::new(1.4, color), PathStroke::new(1.5, color));
    p.line_segment([at(2.8, 4.2), at(13.2, 4.2)], Stroke::new(1.5, color));
    p.add(PathShape::line(vec![at(6.0, 4.2), at(6.0, 2.4), at(10.0, 2.4), at(10.0, 4.2)], line.clone()));
    p.add(PathShape::line(vec![at(4.0, 4.4), at(4.6, 13.6), at(11.4, 13.6), at(12.0, 4.4)], line));
    p.line_segment([at(6.7, 6.8), at(6.9, 11.4)], thin);
    p.line_segment([at(9.3, 6.8), at(9.1, 11.4)], thin);
}

/// Points of a 16 by 16 drawing in `rect`.
fn grid(rect: Rect) -> impl Fn(f32, f32) -> Pos2 {
    let s = rect.width().min(rect.height()) / 16.0;
    let o = rect.center() - vec2(8.0, 8.0) * s;
    move |x, y| o + vec2(x, y) * s
}

/// A folder.
pub fn folder(p: &Painter, rect: Rect, color: Color32) {
    let at = grid(rect);
    let pts = vec![at(1.5, 3.0), at(6.4, 3.0), at(8.2, 5.0), at(14.5, 5.0), at(14.5, 13.0), at(1.5, 13.0)];
    p.add(PathShape::closed_line(pts, PathStroke::new(1.4, color)));
}
