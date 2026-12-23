//! How the two themes paint: flat dark surfaces, or a wallpaper under
//! frosted glass with gel on top. The screens say what a thing is (a panel,
//! a tile, a gauge), the theme in use says how it looks.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::epaint::RectShape;
use egui::{Align2, Color32, ColorImage, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2, pos2, vec2};

use crate::theme::{mix, og, pal};

pub fn alpha(c: Color32, k: f32) -> Color32 {
    c.gamma_multiply(k.clamp(0.0, 1.0))
}

fn white(k: f32) -> Color32 {
    alpha(Color32::WHITE, k)
}

/// The dark blue of outlines and shadows on glass.
const DEEP: Color32 = Color32::from_rgb(20, 90, 140);

// Wallpaper and glass

/// The OG wallpaper, and a small blurred copy frosted glass shows.
#[derive(Clone)]
struct Wallpaper {
    sharp: TextureHandle,
    soft: TextureHandle,
}

const WALLPAPER: &[u8] = include_bytes!("../assets/aero.jpg");
/// How much smaller the blurred copy is.
const SOFT: usize = 8;

fn wallpaper(ctx: &egui::Context) -> Wallpaper {
    let id = egui::Id::unique("wallpaper");
    if let Some(w) = ctx.data(|d| d.get_temp::<Wallpaper>(id)) {
        return w;
    }
    let sharp = decode(WALLPAPER).unwrap_or_else(|| ColorImage::filled([1, 1], pal().bg));
    let soft = blurred(&sharp);
    let w = Wallpaper {
        sharp: ctx.load_texture("wallpaper", sharp, TextureOptions::LINEAR),
        soft: ctx.load_texture("wallpaper-soft", soft, TextureOptions::LINEAR),
    };
    ctx.data_mut(|d| d.insert_temp(id, w.clone()));
    w
}

/// Frees the wallpaper's memory once the theme without one is on.
pub fn forget_wallpaper(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Wallpaper>(egui::Id::unique("wallpaper")));
}

fn decode(jpeg: &[u8]) -> Option<ColorImage> {
    let mut decoder = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(jpeg));
    let rgb = decoder.decode().ok()?;
    let (w, h) = decoder.dimensions()?;
    (rgb.len() == w * h * 3).then(|| ColorImage::from_rgb([w, h], &rgb))
}

/// `img` at an eighth of its size, box blurred three times.
fn blurred(img: &ColorImage) -> ColorImage {
    let [w, h] = [img.resolution()[0].div_ceil(SOFT), img.resolution()[1].div_ceil(SOFT)];
    let mut px = vec![[0.0f32; 3]; w * h];
    for (i, out) in px.iter_mut().enumerate() {
        let (x0, y0) = (i % w * SOFT, i / w * SOFT);
        let mut n = 0.0;
        for y in y0..(y0 + SOFT).min(img.resolution()[1]) {
            for c in &img.pixels()[y * img.resolution()[0] + x0..y * img.resolution()[0] + (x0 + SOFT).min(img.resolution()[0])] {
                for (o, v) in out.iter_mut().zip([c.r(), c.g(), c.b()]) {
                    *o += f32::from(v);
                }
                n += 1.0;
            }
        }
        out.iter_mut().for_each(|v| *v /= n);
    }
    const R: isize = 2;
    for _ in 0..3 {
        for (dx, dy) in [(1isize, 0isize), (0, 1)] {
            px = (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as isize, (i / w) as isize);
                    let mut sum = [0.0; 3];
                    for k in -R..=R {
                        let at = (y + k * dy).clamp(0, h as isize - 1) as usize * w + (x + k * dx).clamp(0, w as isize - 1) as usize;
                        (0..3).for_each(|c| sum[c] += px[at][c]);
                    }
                    sum.map(|v| v / (2 * R + 1) as f32)
                })
                .collect();
        }
    }
    ColorImage::new([w, h], px.iter().map(|c| Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8)).collect())
}

/// The part of the wallpaper behind `rect`: it covers the window, centred.
fn behind(ctx: &egui::Context, rect: Rect, size: Vec2) -> Rect {
    let window = ctx.viewport_rect();
    let k = (window.width() / size.x).max(window.height() / size.y);
    let at = |p: Pos2| pos2(0.5, 0.5) + (p - window.center()) / (size * k);
    Rect::from_min_max(at(rect.min), at(rect.max))
}

/// What lies under the whole window.
pub fn backdrop(p: &Painter, window: Rect) {
    if !og() {
        p.rect_filled(window, 0.0, pal().bg);
        return;
    }
    let w = wallpaper(p.ctx());
    let mut mesh = Mesh::with_texture(w.sharp.id());
    mesh.add_rect_with_uv(window, behind(p.ctx(), window, w.sharp.resolution_vec2()), Color32::WHITE);
    banded(p, window, Shape::mesh(mesh));
}

/// A surface holding content, `fill` its colour (over frosted glass in OG).
pub fn panel(p: &Painter, rect: Rect, fill: Color32) {
    let r = pal().radius;
    if og() {
        frost(p, rect, r, fill);
        p.rect_stroke(rect, r, Stroke::new(1.0, white(0.9)), StrokeKind::Outside);
    } else {
        p.rect_filled(rect, r, fill);
    }
}

/// Frosted glass: a soft shadow, the wallpaper blurred, a tint.
fn frost(p: &Painter, rect: Rect, radius: f32, tint: Color32) {
    let round = egui::CornerRadius::same(radius.min(255.0) as u8);
    let shadow = egui::Shadow { offset: [0, 2], blur: 10, spread: 1, color: alpha(Color32::from_rgb(10, 70, 120), 0.28) };
    p.add(shadow.as_shape(rect, round));
    let soft = wallpaper(p.ctx()).soft;
    let uv = behind(p.ctx(), rect, soft.resolution_vec2());
    banded(p, rect, Shape::Rect(RectShape::filled(rect, round, Color32::WHITE).with_texture(soft.id(), uv)));
    banded(p, rect, Shape::rect_filled(rect, round, tint));
}

/// Adds `shape` (lying within `bounds`) cut in horizontal bands, each with a
/// clip rect of its own. egui merges shapes sharing a clip rect into one
/// primitive, and the rasterizer draws a primitive on one thread and redraws
/// all of it when any part changes: apart, the bands draw in parallel and
/// the shapes around them redraw alone.
pub fn banded(p: &Painter, bounds: Rect, shape: Shape) {
    for band in bands(p, bounds) {
        p.with_clip_rect(band).add(shape.clone());
    }
}

/// The bands `bounds` is drawn in, cut on whole pixels: a cut within a row
/// would draw it twice.
pub fn bands(p: &Painter, bounds: Rect) -> Vec<Rect> {
    const BAND: f32 = 160.0;
    let area = bounds.intersect(p.clip_rect());
    if !area.is_positive() {
        return Vec::new();
    }
    let n = (area.height() / BAND).ceil().max(1.0) as usize;
    let ppp = p.pixels_per_point();
    let cut = |k: usize| {
        let y = area.min.y + area.height() * k as f32 / n as f32;
        if k == 0 || k == n { y } else { (y * ppp).round() / ppp }
    };
    (0..n).map(|k| Rect::from_x_y_ranges(area.x_range(), cut(k)..=cut(k + 1))).collect()
}

// Shapes in a mesh

/// A rect shaded from `top` to `bottom`.
pub fn shade(mesh: &mut Mesh, r: Rect, top: Color32, bottom: Color32) {
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

/// A rounded rect coloured by height: `stops` from 0 at the top to 1 at the
/// bottom. Its corners fade over a pixel, `px` in points; its sides are cut
/// sharp, for a rect lying on whole pixels.
pub fn rounded(mesh: &mut Mesh, r: Rect, radius: f32, px: f32, stops: &[(f32, Color32)]) {
    let k = radius.min(r.width() * 0.5).min(r.height() * 0.5);
    let h = r.height();
    let inset = |y: f32| {
        let d = (k - y.min(h - y)).clamp(0.0, k);
        k - (k * k - d * d).max(0.0).sqrt()
    };
    let color = |y: f32| {
        let t = y / h;
        let i = stops.partition_point(|s| s.0 <= t).clamp(1, stops.len() - 1);
        let (a, b) = (stops[i - 1], stops[i]);
        a.1.lerp_to_gamma(b.1, ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0))
    };
    let mut ys: Vec<f32> = stops.iter().map(|s| s.0 * h).collect();
    let steps = if k < 0.5 { 0 } else { (k as usize / 3).clamp(2, 10) };
    for i in 0..=steps {
        let y = k * (1.0 - (FRAC_PI_2 * i as f32 / steps.max(1) as f32).cos());
        ys.extend([y, h - y]);
    }
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let base = mesh.vertices.len() as u32;
    for &y in &ys {
        let (x, c) = (inset(y), color(y));
        let f = if x > 0.01 { px * 0.5 } else { 0.0 };
        for (x, c) in [(r.min.x + x - f, Color32::TRANSPARENT), (r.min.x + x + f, c), (r.max.x - x - f, c), (r.max.x - x + f, Color32::TRANSPARENT)] {
            mesh.colored_vertex(pos2(x, r.min.y + y), if f == 0.0 { color(y) } else { c });
        }
    }
    for row in 0..ys.len() as u32 - 1 {
        let (a, b) = (base + row * 4, base + row * 4 + 4);
        for i in 0..3 {
            mesh.add_triangle(a + i, a + i + 1, b + i + 1);
            mesh.add_triangle(a + i, b + i + 1, b + i);
        }
    }
}

/// Gel over `c`, top to bottom: light on the upper half, a sharp edge at
/// the middle, light coming back up. `k` is how much light.
pub fn gel(c: Color32, k: f32) -> [(f32, Color32); 4] {
    [
        (0.0, mix(Color32::WHITE, k, c)),
        (0.46, mix(Color32::WHITE, k * 0.3, c)),
        (0.5, mix(Color32::from_rgb(0, 20, 50), 0.06, c)),
        (1.0, mix(Color32::WHITE, k * 0.35, c)),
    ]
}

/// A coloured tile of the map or the strip under it, `radius` its corners.
pub fn tile(mesh: &mut Mesh, r: Rect, radius: f32, px: f32, c: Color32) {
    let side = r.width().min(r.height());
    if !og() {
        if side >= 14.0 {
            rounded(mesh, r, radius, px, &[(0.0, c), (1.0, c)]);
        } else {
            mesh.add_colored_rect(r, c);
        }
    } else if side >= 14.0 {
        let rim = mix(Color32::WHITE, 0.5, c);
        rounded(mesh, r, radius, px, &[(0.0, rim), (1.0, rim)]);
        rounded(mesh, r.shrink(px), radius - px, px, &gel(c, 0.44));
    } else if side >= 5.0 {
        let g = gel(c, 0.44);
        let mid = (r.min.y + r.height() * 0.48).round();
        shade(mesh, Rect::from_min_max(r.min, pos2(r.max.x, mid)), g[0].1, g[1].1);
        shade(mesh, Rect::from_min_max(pos2(r.min.x, mid), r.max), g[2].1, g[3].1);
    } else {
        mesh.add_colored_rect(r, mix(Color32::WHITE, 0.18, c));
    }
}

/// A tile's colour while another category is singled out.
pub fn dimmed(c: Color32) -> Color32 {
    if og() { mix(c, 0.26, Color32::from_rgb(0xd6, 0xe9, 0xf5)) } else { mix(c, 0.24, pal().map) }
}

/// A folder on the map, under what it holds.
pub fn folder(mesh: &mut Mesh, r: Rect, depth: usize, px: f32) {
    let p = pal();
    let fill = p.folder[depth.min(2)];
    let framed = r.width().min(r.height()) >= 14.0;
    if framed {
        rounded(mesh, r, p.tile_radius, px, &[(0.0, fill), (1.0, fill)]);
    } else {
        mesh.add_colored_rect(r, fill);
    }
    if og() && framed {
        let line = white(0.8);
        for edge in [
            Rect::from_min_max(pos2(r.min.x + 2.0, r.min.y), pos2(r.max.x - 2.0, r.min.y + px)),
            Rect::from_min_max(pos2(r.min.x + 2.0, r.max.y - px), pos2(r.max.x - 2.0, r.max.y)),
            Rect::from_min_max(pos2(r.min.x, r.min.y + 2.0), pos2(r.min.x + px, r.max.y - 2.0)),
            Rect::from_min_max(pos2(r.max.x - px, r.min.y + 2.0), pos2(r.max.x, r.max.y - 2.0)),
        ] {
            mesh.add_colored_rect(edge, line);
        }
    }
}

/// Slanted stripes: what is too small to show on its own.
pub fn stripes(mesh: &mut Mesh, r: Rect) {
    const STEP: f32 = 8.4;
    let [a, b] = pal().stripe;
    if r.width().min(r.height()) < 5.0 {
        mesh.add_colored_rect(r, b);
        return;
    }
    if !og() {
        mesh.add_colored_rect(r, b);
    }
    // Each band lies between two lines x + y = c, cut by the rect.
    let first = ((r.min.x + r.min.y) / STEP).floor() as i32;
    let last = ((r.max.x + r.max.y) / STEP).ceil() as i32;
    for i in first..last {
        for (from, to, color) in [(0.0, 0.5, a), (0.5, 1.0, b)] {
            if color == b && !og() {
                continue;
            }
            let (c0, c1) = ((i as f32 + from) * STEP, (i as f32 + to) * STEP);
            let poly = vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
            let poly = cut(&cut(&poly, 1.0, -c0), -1.0, c1);
            let n = mesh.vertices.len() as u32;
            poly.iter().for_each(|&q| mesh.colored_vertex(q, color));
            (2..poly.len() as u32).for_each(|k| mesh.add_triangle(n, n + k - 1, n + k));
        }
    }
}

/// The part of a convex polygon where `sign * (x + y) + off >= 0`.
fn cut(poly: &[Pos2], sign: f32, off: f32) -> Vec<Pos2> {
    let side = |q: Pos2| sign * (q.x + q.y) + off;
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        let (da, db) = (side(a), side(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            out.push(a + (b - a) * (da / (da - db)));
        }
    }
    out
}

/// A soft elliptic glow: `color` at the centre, gone at the edge.
pub fn glow(mesh: &mut Mesh, c: Pos2, rx: f32, ry: f32, angle: f32, color: Color32) {
    let n = ((rx.max(ry) * 0.9) as usize).clamp(12, 48);
    let (s, co) = angle.sin_cos();
    let at = |a: f32, k: f32| {
        let (x, y) = (a.cos() * rx * k, a.sin() * ry * k);
        c + vec2(x * co - y * s, x * s + y * co)
    };
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, color);
    for (k, fade) in [(0.45, 0.62), (1.0, 0.0)] {
        for i in 0..n {
            mesh.colored_vertex(at(i as f32 / n as f32 * TAU, k), alpha(color, fade));
        }
    }
    let n = n as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(base, base + 1 + i, base + 1 + j);
        mesh.add_triangle(base + 1 + i, base + 1 + n + i, base + 1 + n + j);
        mesh.add_triangle(base + 1 + i, base + 1 + n + j, base + 1 + j);
    }
}

// Parts

fn mesh(p: &Painter, paint: impl FnOnce(&mut Mesh, f32)) {
    let mut m = Mesh::default();
    paint(&mut m, 1.0 / p.pixels_per_point());
    p.add(Shape::mesh(m));
}

/// A horizontal gauge, `frac` of it filled.
pub fn gauge(p: &Painter, r: Rect, frac: f32, color: Color32) {
    let k = r.height() * 0.5;
    let track = pal().track;
    let w = (r.width() * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { r.height().min(3.0) } else { 0.0 });
    let fill = Rect::from_min_size(r.min, vec2(w, r.height()));
    mesh(p, |m, px| {
        if og() {
            rounded(m, r, k, px, &[(0.0, alpha(Color32::from_rgb(0, 40, 80), 0.30)), (0.35, track), (1.0, track)]);
        } else {
            rounded(m, r, k, px, &[(0.0, track), (1.0, track)]);
        }
        if w > 0.0 {
            let stops: &[(f32, Color32)] = &if og() { gel(color, 0.62) } else { [(0.0, color), (0.4, color), (0.6, color), (1.0, color)] };
            rounded(m, fill, k, px, stops);
        }
    });
}

/// The filled part of a tank, true to `span` except in OG under the width
/// of its own round ends.
pub fn tank_fill(r: Rect, span: (f32, f32)) -> Rect {
    let r = if og() { r.shrink(4.0) } else { r };
    let (from, to) = (span.0.clamp(0.0, 1.0), span.1.clamp(0.0, 1.0));
    let (mut left, mut right) = (r.min.x + r.width() * from, r.min.x + r.width() * to);
    if og() && right > left {
        right = right.max(left + r.height()).min(r.max.x);
        left = left.min(right - r.height());
    }
    Rect::from_x_y_ranges(left..=right, r.y_range())
}

/// A big drive: a tank filled from `span.0` to `span.1` of its width.
pub fn tank(p: &Painter, r: Rect, span: (f32, f32), color: Color32, lit: f32) {
    let fill = tank_fill(r, span);
    let some = fill.width() > 0.0;
    if !og() {
        p.rect_filled(r, 8.0, pal().card);
        if some {
            // The tank's own shape, seen through the filled part.
            p.with_clip_rect(fill.intersect(p.clip_rect())).rect_filled(r, 8.0, color);
        }
        if lit > 0.0 {
            p.rect_stroke(r.expand(2.0), 10.0, Stroke::new(2.0, alpha(pal().fg, lit)), StrokeKind::Outside);
        }
        return;
    }
    let k = r.height() * 0.5;
    let round = egui::CornerRadius::same(k as u8);
    p.add(egui::Shadow { offset: [0, 5], blur: 14, spread: 0, color: alpha(Color32::from_rgb(10, 70, 120), 0.3) }.as_shape(r, round));
    if lit > 0.0 {
        p.add(egui::Shadow { offset: [0, 0], blur: 18, spread: 5, color: white(0.95 * lit) }.as_shape(r, round));
    }
    let inner = r.shrink(4.0);
    mesh(p, |m, px| {
        let glass = [(0.0, white(0.9)), (0.45, white(0.38)), (0.52, alpha(Color32::from_rgb(190, 226, 246), 0.42)), (1.0, white(0.75))];
        rounded(m, r, k, px, &glass);
        let shade = alpha(Color32::from_rgb(0, 60, 110), 0.22);
        rounded(m, inner, k - 4.0, px, &[(0.0, shade), (0.22, Color32::TRANSPARENT), (1.0, Color32::TRANSPARENT)]);
        if !some {
            return;
        }
        let rim = mix(Color32::WHITE, 0.55, color);
        rounded(m, fill, k - 4.0, px, &[(0.0, rim), (1.0, rim)]);
        let light = mix(Color32::WHITE, 0.72, color);
        let deep = mix(Color32::BLACK, 0.12, color);
        let stops = [(0.0, light), (0.46, mix(Color32::WHITE, 0.28, color)), (0.51, deep), (0.92, mix(Color32::WHITE, 0.35, color)), (1.0, mix(Color32::WHITE, 0.62, color))];
        rounded(m, fill.shrink(1.0), k - 5.0, px, &stops);
    });
    p.rect_stroke(r, k, Stroke::new(1.0, alpha(DEEP, 0.5)), StrokeKind::Outside);
}

/// A row of the home screen that is no drive: `solid`, or an outline to
/// fill. `hover` fades its light in.
pub fn slot(p: &Painter, r: Rect, solid: bool, hover: f32) {
    if og() {
        let k = r.height() * 0.5;
        let round = egui::CornerRadius::same(k as u8);
        if hover > 0.0 {
            p.add(egui::Shadow { offset: [0, 0], blur: 18, spread: 5, color: white(0.95 * hover) }.as_shape(r, round));
        }
        let fill = white(if solid { 0.72 } else { 0.5 });
        mesh(p, |m, px| rounded(m, r, k, px, &[(0.0, fill), (1.0, fill)]));
        p.rect_stroke(r, k, Stroke::new(1.0, white(1.0)), StrokeKind::Inside);
        p.rect_stroke(r, k, Stroke::new(1.0, alpha(DEEP, 0.3)), StrokeKind::Outside);
        return;
    }
    if solid {
        p.rect_filled(r, 8.0, mix(pal().hover, hover, pal().card));
        return;
    }
    p.rect_filled(r, 8.0, alpha(pal().card, hover));
    let line = Stroke::new(1.5, mix(pal().muted, hover, Color32::from_rgb(0x3f, 0x3f, 0x46)));
    let r = r.shrink(0.75);
    let mut path = Vec::new();
    for (corner, from) in [(r.right_top() + vec2(-8.0, 8.0), -1.0), (r.right_bottom() + vec2(-8.0, -8.0), 0.0), (r.left_bottom() + vec2(8.0, -8.0), 1.0), (r.left_top() + vec2(8.0, 8.0), 2.0)] {
        path.extend((0..=4).map(|i| corner + 8.0 * Vec2::angled((from + i as f32 / 4.0) * FRAC_PI_2)));
    }
    path.push(path[0]);
    p.extend(Shape::dashed_line(&path, line, 4.0, 3.0));
}

/// A theme in small, for its button in the settings.
pub fn preview(p: &Painter, r: Rect, theme: crate::theme::Theme) {
    crate::theme::painting_as(theme, || {
        let t = pal();
        let map = Rect::from_min_max(r.min + vec2(8.0, 18.0), r.max - vec2(8.0, 8.0));
        mesh(p, |m, px| {
            if og() {
                let (sky, haze, grass) = (Color32::from_rgb(0x1c, 0x9c, 0xea), Color32::from_rgb(0xd4, 0xf2, 0xff), Color32::from_rgb(0x5c, 0xb8, 0x14));
                rounded(m, r, 6.0, px, &[(0.0, sky), (0.74, haze), (0.76, mix(Color32::WHITE, 0.25, grass)), (1.0, grass)]);
                rounded(m, map.expand(1.0), 4.0, px, &[(0.0, white(0.75)), (1.0, white(0.75))]);
            } else {
                rounded(m, r, 6.0, px, &[(0.0, t.bg), (1.0, t.bg)]);
                rounded(m, map, 3.0, px, &[(0.0, t.map), (1.0, t.map)]);
            }
            for (x, y, w, h, c) in [(0.0, 0.0, 0.46, 1.0, 3), (0.46, 0.0, 0.54, 0.55, 0), (0.46, 0.55, 0.3, 0.45, 4), (0.76, 0.55, 0.24, 0.45, 2)] {
                let at = |x: f32, y: f32| pos2((map.min.x + map.width() * x).round(), (map.min.y + map.height() * y).round());
                tile(m, Rect::from_min_max(at(x, y), at(x + w, y + h) - vec2(1.0, 1.0)), t.tile_radius, px, t.category[c]);
            }
            let bar = Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(26.0, 4.0));
            rounded(m, bar, 2.0, px, &[(0.0, t.accent), (1.0, t.accent)]);
        });
    });
}

/// The ground of what is lit among its likes: the drive in view, the tab
/// picked, the row of the folder in view. `k` fades it in.
pub fn lit(p: &Painter, r: Rect, radius: f32, k: f32) {
    if k <= 0.0 {
        return;
    }
    if !og() {
        p.rect_filled(r, radius, alpha(pal().card, k));
        return;
    }
    let sky = Color32::from_rgb(205, 236, 255);
    mesh(p, |m, px| rounded(m, r, radius, px, &[(0.0, white(0.95 * k)), (0.5, white(0.6 * k)), (0.51, alpha(sky, 0.7 * k)), (1.0, white(0.85 * k))]));
    p.rect_stroke(r, radius, Stroke::new(1.0, alpha(DEEP, 0.4 * k)), StrokeKind::Outside);
}

/// A button's ground.
pub fn plate(p: &Painter, r: Rect, color: Option<Color32>, hover: f32, pressed: bool) {
    let radius = pal().radius;
    let Some(c) = color else {
        if og() {
            lit(p, r, radius, 0.75 + 0.25 * hover);
        } else {
            p.rect_filled(r, radius, mix(pal().line, 0.55 + 0.45 * hover, pal().hover));
        }
        return;
    };
    let c = if pressed { mix(Color32::BLACK, 0.12, c) } else { mix(Color32::WHITE, 0.10 * hover, c) };
    mesh(p, |m, px| tile(m, r, radius, px, c));
}

/// Text straight on the wallpaper: a halo of light keeps it readable.
pub fn halo_text(p: &Painter, at: Pos2, align: Align2, s: &str, font: FontId, color: Color32) -> Rect {
    let galley = p.layout_no_wrap(s.to_owned(), font, color);
    let r = align.anchor_size(at, galley.size());
    if og() {
        let mut m = Mesh::default();
        glow(&mut m, r.center(), r.width() * 0.62 + 10.0, r.height() * 0.95, 0.0, white(0.55));
        p.add(Shape::mesh(m));
        for o in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
            p.galley_with_override_text_color(r.min + o, galley.clone(), white(0.5));
        }
    }
    p.galley(r.min, galley, color);
    r
}

/// How strong a size reads beside its name on a tile: the gel needs all.
pub fn quiet() -> f32 {
    if og() { 1.0 } else { 0.85 }
}

/// Text on a coloured tile, its edge lit or shaded for contrast.
pub fn tile_text(p: &Painter, at: Pos2, s: &str, font: FontId, k: f32) {
    let t = pal();
    let galley = p.layout_no_wrap(s.to_owned(), font, t.on_tile);
    p.galley_with_override_text_color(at + vec2(0.0, 1.0), galley.clone(), alpha(t.on_tile_edge, k));
    p.galley_with_override_text_color(at, galley, alpha(t.on_tile, k));
}

/// Text on the filled part of a tank.
pub fn tank_text(p: &Painter, at: Pos2, align: Align2, s: &str, font: FontId) {
    if og() {
        let shade = Color32::from_rgba_unmultiplied(0, 40, 20, 90);
        for o in [vec2(0.0, 1.0), vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 2.0)] {
            p.text(at + o, align, s, font.clone(), shade);
        }
    }
    p.text(at, align, s, font, Color32::WHITE);
}

/// The outline of the item pointed at or selected on the map.
pub fn ring(p: &Painter, r: Rect, k: f32) {
    let radius = pal().tile_radius;
    let p = p.with_clip_rect(r.expand(3.0).intersect(p.clip_rect()));
    if og() {
        p.rect_stroke(r, radius, Stroke::new(1.5, alpha(DEEP, k)), StrokeKind::Outside);
    }
    p.rect_stroke(r, radius, Stroke::new(2.0, alpha(pal().ring, k)), StrokeKind::Inside);
}

/// The title bar's ground: nothing on the dark theme, Aero glass in OG.
pub fn title_glass(p: &Painter, r: Rect, flush: bool) {
    if !og() {
        return;
    }
    let soft = wallpaper(p.ctx()).soft;
    let uv = behind(p.ctx(), r, soft.resolution_vec2());
    let mut m = Mesh::with_texture(soft.id());
    m.add_rect_with_uv(r, uv, Color32::WHITE);
    p.add(Shape::mesh(m));
    let mid = r.min.y + (r.height() * 0.49).round();
    mesh(p, |m, _| {
        shade(m, Rect::from_min_max(r.min, pos2(r.max.x, mid)), white(0.72), white(0.28));
        shade(m, Rect::from_min_max(pos2(r.min.x, mid), r.max), alpha(Color32::from_rgb(120, 200, 245), 0.25), white(0.35));
    });
    if !flush {
        p.hline(r.x_range(), r.min.y + 0.5, Stroke::new(1.0, white(0.6)));
    }
    p.hline(r.x_range(), r.max.y - 1.5, Stroke::new(1.0, white(0.9)));
    p.hline(r.x_range(), r.max.y - 0.5, Stroke::new(1.0, alpha(DEEP, 0.35)));
}

/// The mark: a small map of three tiles.
pub fn logo(p: &Painter, at: Pos2, size: f32) {
    let u = size / 18.0;
    let t = pal();
    let tiles = [((0.0, 0.0, 7.0, 10.0), t.accent), ((9.0, 0.0, 9.0, 10.0), t.category[2]), ((0.0, 12.0, 18.0, 6.0), t.category[4])];
    mesh(p, |m, px| {
        for ((x, y, w, h), c) in tiles {
            let r = Rect::from_min_size(at + vec2(x, y) * u, vec2(w, h) * u);
            let stops = if og() { gel(c, 0.44) } else { [(0.0, c), (0.4, c), (0.6, c), (1.0, c)] };
            rounded(m, r, 2.0 * u, px, &stops);
        }
    });
}

#[cfg(test)]
mod band_tests {
    use super::*;
    use egui::{RawInput, Ui, ViewportId, ViewportInfo};
    use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};

    /// Draws `paint` at scale `ppp`, cached or not; returns the pixels.
    fn draw(ppp: f32, caching: bool, (w, h): (f32, f32), paint: impl FnMut(&mut Ui)) -> (Vec<[u8; 4]>, usize) {
        let ctx = egui::Context::default();
        let mut raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))), ..Default::default() };
        raw.viewports.insert(ViewportId::ROOT, ViewportInfo { native_pixels_per_point: Some(ppp), ..Default::default() });
        let mut out = ctx.run_ui(raw, paint);
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let (pw, ph) = ((w * ppp).round() as usize, (h * ppp).round() as usize);
        let mut pixels = vec![[0u8; 4]; pw * ph];
        let mut render = EguiSoftwareRender::new(ColorFieldOrder::Rgba).with_caching(caching);
        render.render(&mut BufferMutRef::new(&mut pixels, pw, ph), &prims, &out.textures_delta, out.pixels_per_point);
        // Applied above; epaint asserts in debug builds that none is dropped.
        out.textures_delta.clear();
        (pixels, pw)
    }

    /// A translucent flat cut in bands at a scale where cuts fall between
    /// pixels: no row may be painted twice, cached or not.
    #[test]
    fn bands_leave_no_seam_at_any_scale() {
        for caching in [true, false] {
            for ppp in [1.0f32, 1.25, 1.5, 1.75, 2.25] {
                let flat = Rect::from_min_max(pos2(10.0, 3.3), pos2(110.0, 997.1));
                let (pixels, pw) = draw(ppp, caching, (120.0, 1000.0), |ui| {
                    let mut mesh = Mesh::default();
                    mesh.add_colored_rect(flat, Color32::from_white_alpha(90));
                    banded(ui.painter(), flat, Shape::mesh(mesh));
                });
                let x = pw / 2;
                let inside = ((flat.min.y * ppp).ceil() as usize + 1)..((flat.max.y * ppp).floor() as usize - 1);
                let want = pixels[inside.start * pw + x];
                for y in inside {
                    assert_eq!(pixels[y * pw + x], want, "row {y} at scale {ppp}, caching {caching}");
                }
            }
        }
    }

    /// A clip off the pixel grid (a scroll area part way through a row)
    /// covers the same rows whichever path draws it.
    #[test]
    fn a_fractional_clip_covers_the_same_rows_on_both_paths() {
        let rows = |caching| {
            let (pixels, pw) = draw(1.0, caching, (16.0, 40.0), |ui| {
                let clip = Rect::from_min_max(pos2(0.0, 10.6), pos2(16.0, 20.4));
                ui.painter().with_clip_rect(clip).rect_filled(Rect::from_min_size(Pos2::ZERO, vec2(16.0, 40.0)), 0.0, Color32::WHITE);
            });
            (0..40).filter(|y| pixels[y * pw + 8][0] > 0).collect::<Vec<usize>>()
        };
        assert_eq!(rows(true), rows(false));
        assert_eq!(rows(true), (11..20).collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{self, Theme};

    #[test]
    fn the_wallpaper_decodes() {
        let img = decode(WALLPAPER).expect("a JPEG");
        assert!(img.resolution()[0] >= 1600 && img.resolution()[1] >= 900, "{:?}", img.resolution());
        let soft = blurred(&img);
        assert_eq!(soft.pixels().len(), soft.resolution()[0] * soft.resolution()[1]);
        // Blue sky above, green grass below, both blurred.
        let (top, bottom) = (soft.pixels()[soft.resolution()[0] / 2], soft.pixels()[soft.pixels().len() - soft.resolution()[0] / 2]);
        assert!(top.b() > top.r() && bottom.g() > bottom.b(), "{top:?} {bottom:?}");
    }

    #[test]
    fn a_tank_is_as_full_as_the_drive_in_both_themes() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(250.0, 58.0));
        for theme in [Theme::Base, Theme::Og] {
            theme::set(&egui::Context::default(), theme);
            for share in [0.31, 0.5, 0.97, 1.0] {
                let fill = tank_fill(r, (0.0, share));
                assert!((fill.max.x / r.width() - share).abs() < 0.02, "{share} shows as {fill:?}");
            }
            assert_eq!(tank_fill(r, (0.0, 0.0)).width(), 0.0);
            assert!(tank_fill(r, (0.97, 0.99)).max.x <= r.max.x);
        }
    }

    #[test]
    fn stripes_and_corners_stay_in_their_rect() {
        let r = Rect::from_min_max(pos2(13.0, 27.0), pos2(91.0, 48.0));
        for paint in [&(|m: &mut Mesh| stripes(m, r)) as &dyn Fn(&mut Mesh), &|m| rounded(m, r, 6.0, 1.0, &gel(Color32::RED, 0.4))] {
            let mut m = Mesh::default();
            paint(&mut m);
            assert!(!m.is_empty() && m.is_valid());
            assert!(m.vertices.iter().all(|v| r.expand(0.51).contains(v.pos)));
        }
    }
}
