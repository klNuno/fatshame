//! Glass and gloss, painted as vertex-coloured meshes: the backdrop, glass
//! panels, glossy bubbles, ring gauges and liquid spheres. Every mesh edge
//! ends in a one-pixel fade to transparent, since raw meshes get no
//! antialiasing from the tessellator.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2, pos2, vec2};

use crate::theme::{PALETTE as P, deeper, lighter};

pub fn alpha(c: Color32, k: f32) -> Color32 {
    c.gamma_multiply(k.clamp(0.0, 1.0))
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

/// How many segments a circle of radius `r` needs to look round.
pub fn segments(r: f32) -> usize {
    ((r * 0.9) as usize).clamp(12, 96)
}

/// A disc shaded by rings around a focal point. Ring `t` runs through
/// `f + (b - f) * t` for each point `b` of the circle, `f` the focal point
/// (`focal` is its offset from the centre, in radii). `stops` go from `t = 0`
/// out to `t = 1`; a fade ring just past the edge follows.
fn shaded_disc(mesh: &mut Mesh, c: Pos2, r: f32, focal: Vec2, stops: &[(f32, Color32)]) {
    let n = segments(r);
    let f = c + focal * r;
    let base = mesh.vertices.len() as u32;
    mesh.colored_vertex(f, stops[0].1);
    let edge: Vec<Vec2> = (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            (c + vec2(a.cos(), a.sin()) * r) - f
        })
        .collect();
    let feather = 1.0 + 1.1 / r.max(1.0);
    let last = stops.last().map(|s| s.1).unwrap_or(Color32::TRANSPARENT);
    let rings: Vec<(f32, Color32)> = stops[1..]
        .iter()
        .copied()
        .chain(std::iter::once((feather, alpha(last, 0.0))))
        .collect();
    for (t, color) in &rings {
        for e in &edge {
            mesh.colored_vertex(f + *e * *t, *color);
        }
    }
    let n32 = n as u32;
    for i in 0..n32 {
        let j = (i + 1) % n32;
        mesh.add_triangle(base, base + 1 + i, base + 1 + j);
    }
    for ring in 0..rings.len() as u32 - 1 {
        let a = base + 1 + ring * n32;
        let b = a + n32;
        for i in 0..n32 {
            let j = (i + 1) % n32;
            mesh.add_triangle(a + i, b + i, b + j);
            mesh.add_triangle(a + i, b + j, a + j);
        }
    }
}

/// A soft elliptic glow: `color` at the centre, gone at the edge.
pub fn glow(mesh: &mut Mesh, c: Pos2, rx: f32, ry: f32, angle: f32, color: Color32) {
    let n = segments(rx.max(ry)).min(48);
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

/// How a bubble looks: its colour, how much of a see-through shell it is
/// (0 a solid glossy ball, 1 a glass shell that shows what it holds), and
/// how present it is (dimmed bubbles drop toward 0).
#[derive(Clone, Copy)]
pub struct Look {
    pub color: Color32,
    pub shell: f32,
    pub presence: f32,
}

/// The body of a bubble, lit from the top left.
pub fn bubble_body(mesh: &mut Mesh, c: Pos2, r: f32, look: Look) {
    let k = look.color;
    let s = look.shell;
    let pr = look.presence;
    let solid = [lighter(k, 0.42), lighter(k, 0.12), k, deeper(k, 0.22), lighter(k, 0.28)];
    let shell = [
        alpha(lighter(k, 0.3), 0.10),
        alpha(k, 0.12),
        alpha(k, 0.20),
        alpha(lighter(k, 0.1), 0.42),
        alpha(lighter(k, 0.55), 0.92),
    ];
    let ts = [0.0, 0.42, 0.78, 0.93, 1.0];
    let mut stops = [(0.0, Color32::TRANSPARENT); 5];
    for i in 0..5 {
        stops[i] = (ts[i], alpha(lerp_color(solid[i], shell[i], s), pr));
    }
    if r < 2.5 {
        shaded_disc(mesh, c, r, Vec2::ZERO, &[stops[0], (1.0, stops[2].1)]);
        return;
    }
    shaded_disc(mesh, c, r, vec2(-0.32, -0.36), &stops);
}

/// The light on a bubble, drawn over whatever it holds.
pub fn bubble_shine(mesh: &mut Mesh, c: Pos2, r: f32, look: Look) {
    if r < 5.0 {
        return;
    }
    let pr = look.presence;
    let hi = 0.62 - 0.16 * look.shell;
    glow(mesh, c + vec2(-0.27, -0.45) * r, 0.5 * r, 0.27 * r, -0.42, alpha(Color32::WHITE, hi * pr));
    if r >= 9.0 {
        glow(mesh, c + vec2(-0.5, -0.5) * r, 0.11 * r, 0.07 * r, -0.7, alpha(Color32::WHITE, 0.75 * pr));
        glow(mesh, c + vec2(0.08, 0.62) * r, 0.5 * r, 0.2 * r, 0.12, alpha(lighter(look.color, 0.6), 0.34 * pr));
    }
}

pub fn bubble(mesh: &mut Mesh, c: Pos2, r: f32, look: Look) {
    bubble_body(mesh, c, r, look);
    bubble_shine(mesh, c, r, look);
}

/// A small glossy ball, for legends and list rows.
pub fn dot(p: &Painter, c: Pos2, r: f32, color: Color32) {
    let mut mesh = Mesh::default();
    bubble(&mut mesh, c, r, Look { color, shell: 0.0, presence: 1.0 });
    p.add(Shape::mesh(mesh));
}

/// The night backdrop: an indigo gradient and two glows.
pub fn sky(p: &Painter, rect: Rect) {
    let mut mesh = Mesh::default();
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), P.sky_top);
    mesh.colored_vertex(rect.right_top(), lerp_color(P.sky_top, P.sky_bottom, 0.45));
    mesh.colored_vertex(rect.right_bottom(), P.sky_bottom);
    mesh.colored_vertex(rect.left_bottom(), lerp_color(P.sky_top, P.sky_bottom, 0.75));
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
    let (w, h) = (rect.width(), rect.height());
    glow(&mut mesh, rect.min + vec2(0.22 * w, 0.02 * h), 0.55 * w, 0.55 * h, 0.2, alpha(P.glow_a, 0.42));
    glow(&mut mesh, rect.min + vec2(0.92 * w, 0.98 * h), 0.5 * w, 0.5 * h, -0.3, alpha(P.glow_b, 0.36));
    glow(&mut mesh, rect.min + vec2(0.62 * w, 0.35 * h), 0.3 * w, 0.25 * h, 0.0, alpha(P.glow_a, 0.12));
    add_banded(p, rect, std::sync::Arc::new(mesh));
}

/// Adds `mesh` (lying within `bounds`) cut in horizontal bands, each with a
/// clip rect of its own. egui merges shapes sharing a clip rect into one
/// primitive, and the rasterizer draws a primitive on one thread and redraws
/// all of it when any part changes: apart, the bands draw in parallel and
/// the shapes around them redraw alone.
pub fn add_banded(p: &Painter, bounds: Rect, mesh: std::sync::Arc<Mesh>) {
    const BAND: f32 = 160.0;
    let area = bounds.intersect(p.clip_rect());
    if !area.is_positive() {
        return;
    }
    let n = (area.height() / BAND).ceil().max(1.0) as usize;
    // Cuts on whole pixels, or the rows on a cut are drawn twice.
    let ppp = p.pixels_per_point();
    let cut = |k: usize| {
        let y = area.min.y + area.height() * k as f32 / n as f32;
        if k == 0 || k == n { y } else { (y * ppp).round() / ppp }
    };
    for k in 0..n {
        p.with_clip_rect(Rect::from_x_y_ranges(area.x_range(), cut(k)..=cut(k + 1))).add(Shape::Mesh(mesh.clone()));
    }
}

/// The outline of a rounded rect, clockwise from the top left corner's start.
fn rounded_points(rect: Rect, radius: f32) -> Vec<Pos2> {
    let k = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let corners = [
        (pos2(rect.max.x - k, rect.min.y + k), -FRAC_PI_2),
        (pos2(rect.max.x - k, rect.max.y - k), 0.0),
        (pos2(rect.min.x + k, rect.max.y - k), FRAC_PI_2),
        (pos2(rect.min.x + k, rect.min.y + k), std::f32::consts::PI),
    ];
    let steps = 8;
    let mut pts = Vec::with_capacity(4 * (steps + 1));
    for (c, start) in corners {
        for s in 0..=steps {
            let a = start + FRAC_PI_2 * s as f32 / steps as f32;
            pts.push(c + vec2(a.cos(), a.sin()) * k);
        }
    }
    pts
}

/// A glass panel: a translucent fill, its edge, and a sheen fading down from
/// the top.
pub fn glass(p: &Painter, rect: Rect, radius: f32, fill: Color32, edge: Color32) {
    let rounding = egui::CornerRadius::same(radius.min(255.0) as u8);
    p.rect(rect, rounding, fill, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let pts = rounded_points(rect.shrink(1.0), (radius - 1.0).max(0.0));
    let depth = (rect.height() * 0.55).max(1.0);
    let shade = |y: f32| alpha(P.sheen, 1.0 - ((y - rect.min.y) / depth));
    let mut mesh = Mesh::default();
    let c = rect.center();
    mesh.colored_vertex(c, shade(c.y));
    for q in &pts {
        mesh.colored_vertex(*q, shade(q.y));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(Shape::mesh(mesh));
}

/// A ring gauge: the track, then `frac` of the ring from the top, clockwise,
/// its colour running from `from` to `to`.
pub fn ring(p: &Painter, c: Pos2, r: f32, width: f32, frac: f32, from: Color32, to: Color32) {
    p.circle_stroke(c, r, egui::Stroke::new(width, P.track));
    let frac = frac.clamp(0.0, 1.0);
    if frac <= 0.0 {
        return;
    }
    let n = ((r * TAU * frac / 3.0) as usize).clamp(6, 160);
    let mut mesh = Mesh::default();
    let half = width * 0.5;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let a = -FRAC_PI_2 + t * frac * TAU;
        let d = vec2(a.cos(), a.sin());
        let col = lerp_color(from, to, t);
        mesh.colored_vertex(c + d * (r - half - 0.8), alpha(col, 0.0));
        mesh.colored_vertex(c + d * (r - half + 0.4), col);
        mesh.colored_vertex(c + d * (r + half - 0.4), col);
        mesh.colored_vertex(c + d * (r + half + 0.8), alpha(col, 0.0));
    }
    for i in 0..n as u32 {
        let a = i * 4;
        let b = a + 4;
        for k in 0..3 {
            mesh.add_triangle(a + k, b + k, b + k + 1);
            mesh.add_triangle(a + k, b + k + 1, a + k + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// A glass sphere holding liquid up to `level` (0..1), its surface a slow
/// wave, small bubbles rising through it. `time` drives the motion.
pub fn sphere(p: &Painter, c: Pos2, r: f32, level: f32, liquid: Color32, time: f32) {
    let glass_tint = lighter(P.sky_top, 0.35);
    let mut mesh = Mesh::default();
    bubble_body(&mut mesh, c, r, Look { color: glass_tint, shell: 1.0, presence: 1.0 });

    let inner = r * 0.93;
    let level = level.clamp(0.0, 1.0);
    if level > 0.0 {
        let cols = (inner as usize).clamp(32, 240);
        let rest_y = c.y + inner * (1.0 - 2.0 * level);
        let amp = inner * 0.035 * (1.0 - (2.0 * level - 1.0).powi(4)).max(0.15);
        let surface = lighter(liquid, 0.55);
        let body = liquid;
        let bottom = deeper(liquid, 0.35);
        let base = mesh.vertices.len() as u32;
        for i in 0..=cols {
            let x = c.x - inner + 2.0 * inner * i as f32 / cols as f32;
            let dx = x - c.x;
            let half = (inner * inner - dx * dx).max(0.0).sqrt();
            let (top_c, bot_c) = (c.y - half, c.y + half);
            let wave = rest_y + amp * (dx / inner * 5.0 + time * 1.7).sin() + amp * 0.5 * (dx / inner * 9.0 - time * 2.3).sin();
            let top = wave.clamp(top_c, bot_c);
            let band = (top + 5.0).min(bot_c);
            mesh.colored_vertex(pos2(x, top), alpha(surface, 0.95));
            mesh.colored_vertex(pos2(x, band), alpha(body, 0.92));
            mesh.colored_vertex(pos2(x, bot_c), alpha(bottom, 0.95));
        }
        for i in 0..cols as u32 {
            let a = base + i * 3;
            let b = a + 3;
            for k in 0..2 {
                mesh.add_triangle(a + k, b + k, b + k + 1);
                mesh.add_triangle(a + k, b + k + 1, a + k + 1);
            }
        }
        // Bubbles rising through the liquid.
        let depth = c.y + inner - rest_y;
        for k in 0..14 {
            let seed = k as f32 * 12.9898;
            let fx = (seed.sin() * 43758.547).fract().abs();
            let speed = 0.12 + 0.1 * ((seed * 1.7).cos() * 9631.3).fract().abs();
            let br = r * (0.012 + 0.022 * ((seed * 3.1).sin() * 2741.9).fract().abs());
            let t = (time * speed + fx * 7.0).fract();
            let x = c.x + (fx * 2.0 - 1.0) * inner * 0.7 + (time * 1.3 + seed).sin() * r * 0.02;
            let y = c.y + inner - t * depth;
            let dx = x - c.x;
            let half = (inner * inner - dx * dx).max(0.0).sqrt();
            if y - br > rest_y + amp && y + br < c.y + half {
                bubble(&mut mesh, pos2(x, y), br, Look { color: lighter(liquid, 0.5), shell: 1.0, presence: 0.9 });
            }
        }
    }
    bubble_shine(&mut mesh, c, r, Look { color: glass_tint, shell: 1.0, presence: 1.0 });
    p.add(Shape::mesh(mesh));
}

/// The mark: three glossy bubbles.
pub fn logo(p: &Painter, at: Pos2, size: f32) {
    let mut mesh = Mesh::default();
    let u = size / 32.0;
    let balls = [
        (vec2(10.0, 19.0), 9.0, crate::theme::CATEGORY[4]),
        (vec2(24.0, 22.0), 7.0, crate::theme::CATEGORY[2]),
        (vec2(19.0, 10.0), 8.5, P.accent),
    ];
    for (o, r, color) in balls {
        bubble(&mut mesh, at + o * u, r * u, Look { color, shell: 0.0, presence: 1.0 });
    }
    p.add(Shape::mesh(mesh));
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
                    add_banded(ui.painter(), flat, std::sync::Arc::new(mesh));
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
