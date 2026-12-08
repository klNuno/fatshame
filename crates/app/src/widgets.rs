//! Small painted widgets shared by the screens.

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, vec2,
};

use crate::gloss;
use crate::theme::{self, PALETTE as P, fonts, icons, motion, radius, text};

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, fonts::semibold())
}

/// Big text in the semibold face. Where that face is egui's light one
/// (every OS but Windows), a second pass a fraction of a point to the right
/// gives it weight.
pub fn heavy(p: &Painter, pos: Pos2, align: Align2, s: &str, size: f32, color: Color32) -> Rect {
    let r = p.text(pos, align, s, semi(size), color);
    if !cfg!(windows) {
        let k = (size / 40.0).clamp(0.4, 1.4);
        p.text(pos + vec2(k, 0.0), align, s, semi(size), color);
    }
    r
}

/// Heavy text on colour: a soft shadow first, so it reads on any bubble.
pub fn heavy_on_color(p: &Painter, pos: Pos2, align: Align2, s: &str, size: f32, color: Color32) -> Rect {
    let off = (size / 22.0).clamp(0.8, 2.0);
    heavy(p, pos + vec2(0.0, off), align, s, size, P.ink);
    heavy(p, pos, align, s, size, color)
}

pub fn text_width(ui: &Ui, s: &str, font: FontId) -> f32 {
    ui.ctx().fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font, Color32::WHITE).size().x)
}

/// `s` cut to fit `max` points wide, with three dots when cut.
pub fn fit(ui: &Ui, s: &str, font: &FontId, max: f32) -> String {
    if text_width(ui, s, font.clone()) <= max {
        return s.to_owned();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "...";
        if text_width(ui, &cand, font.clone()) <= max { lo = mid } else { hi = mid - 1 }
    }
    if lo == 0 { String::new() } else { chars[..lo].iter().collect::<String>() + "..." }
}

/// The small "i" that shows details on hover.
pub fn info_dot(ui: &mut Ui, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), motion::HOVER);
    let color = theme::mix(P.fg, t, P.fg_subtle);
    icons::info(ui.painter(), rect.shrink(1.5), color);
    resp.on_hover_ui(|ui| {
        ui.set_max_width(320.0);
        ui.label(egui::RichText::new(tip).color(P.fg).size(text::BODY));
    })
}

pub enum ButtonKind {
    /// The glossy violet pill: the one main action of a screen.
    Primary,
    /// A glass pill.
    Glass,
}

/// A painted icon: painter, its box, its colour.
pub type Icon = fn(&Painter, Rect, Color32);

/// A pill button with an optional painted icon.
pub fn button(ui: &mut Ui, kind: ButtonKind, label_text: &str, icon: Option<Icon>) -> Response {
    let f = semi(text::BODY);
    let tw = text_width(ui, label_text, f.clone());
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let size = vec2(tw + icon_w + 34.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && enabled, motion::HOVER);
    let pressed = resp.is_pointer_button_down_on();
    let r = if pressed { rect.shrink(1.0) } else { rect };
    let p = ui.painter();
    let fg = match kind {
        ButtonKind::Primary => {
            glossy_pill(p, r, P.accent, hover);
            P.accent_fg
        }
        ButtonKind::Glass => {
            let fill = gloss_mix(P.glass, P.glass_lit, hover);
            gloss::glass(p, r, r.height() * 0.5, fill, gloss_mix(P.glass_edge, P.glass_edge_hover, hover));
            P.fg
        }
    };
    let fg = if enabled { fg } else { with_alpha(fg, 0.45) };
    let mut x = r.min.x + 17.0;
    if let Some(icon) = icon {
        icon(p, Rect::from_center_size(Pos2::new(x + 8.0, r.center().y), Vec2::splat(16.0)), fg);
        x += icon_w;
    }
    p.text(Pos2::new(x, r.center().y), Align2::LEFT_CENTER, label_text, f, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A round glass button holding one icon.
pub fn round_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let enabled = ui.is_enabled();
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && enabled, motion::HOVER);
    let p = ui.painter();
    gloss::glass(p, rect, 18.0, gloss_mix(P.glass, P.glass_lit, hover), gloss_mix(P.glass_edge, P.glass_edge_hover, hover));
    let fg = if enabled { P.fg } else { with_alpha(P.fg, 0.35) };
    icon(p, Rect::from_center_size(rect.center(), Vec2::splat(16.0)), fg);
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.on_hover_text(tip)
}

/// The glossy violet of the main action: a vertical gradient, a sheen on its
/// top half, a rim of light.
pub fn glossy_pill(p: &Painter, r: Rect, color: Color32, hover: f32) {
    let top = theme::lighter(color, 0.28 + 0.12 * hover);
    let bottom = theme::deeper(color, 0.22 - 0.1 * hover);
    let rounding = CornerRadius::same((r.height() * 0.5) as u8);
    p.rect_filled(r, rounding, bottom);
    let mut mesh = Mesh::default();
    let k = r.height() * 0.5;
    // A stadium: two half discs and a band, shaded by height.
    let n = 16;
    let mut pts = Vec::new();
    for (cx, start) in [(r.max.x - k, -std::f32::consts::FRAC_PI_2), (r.min.x + k, std::f32::consts::FRAC_PI_2)] {
        for s in 0..=n {
            let a = start + std::f32::consts::PI * s as f32 / n as f32;
            pts.push(Pos2::new(cx + a.cos() * (k - 0.6), r.center().y + a.sin() * (k - 0.6)));
        }
    }
    let shade = |y: f32| {
        let t = ((y - r.min.y) / r.height()).clamp(0.0, 1.0);
        theme::mix(bottom, t, top)
    };
    mesh.colored_vertex(r.center(), shade(r.center().y));
    for q in &pts {
        mesh.colored_vertex(*q, shade(q.y));
    }
    let m = pts.len() as u32;
    for i in 0..m {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % m);
    }
    // The sheen: an upper band of white fading down.
    gloss::glow(
        &mut mesh,
        Pos2::new(r.center().x, r.min.y + r.height() * 0.28),
        r.width() * 0.46,
        r.height() * 0.26,
        0.0,
        gloss::alpha(Color32::WHITE, 0.30),
    );
    p.add(Shape::mesh(mesh));
    p.rect_stroke(r, rounding, Stroke::new(1.0, gloss::alpha(theme::lighter(color, 0.6), 0.7)), StrokeKind::Inside);
}

/// A glass pill with text, and a glossy dot or a painted icon before it.
/// The width `chip` takes for `s`.
pub fn chip_width(ui: &Ui, s: &str, icon: bool) -> f32 {
    text_width(ui, s, font(text::SMALL + 0.5)) + if icon { 16.0 } else { 0.0 } + 22.0
}

pub fn chip(ui: &mut Ui, s: &str, color: Color32, icon: Option<Icon>) -> Response {
    let f = font(text::SMALL + 0.5);
    let icon_w = if icon.is_some() { 16.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(chip_width(ui, s, icon.is_some()), 28.0), Sense::hover());
    let p = ui.painter();
    gloss::glass(p, rect, 14.0, P.glass, P.glass_edge);
    let mut x = rect.min.x + 11.0;
    if let Some(icon) = icon {
        icon(p, Rect::from_center_size(Pos2::new(x + 6.0, rect.center().y), Vec2::splat(12.0)), color);
        x += icon_w;
    }
    p.text(Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, s, f, color);
    resp
}

/// A glossy horizontal bar: a track and `frac` of it filled.
pub fn bar(p: &Painter, rect: Rect, frac: f32, color: Color32) {
    let r = CornerRadius::same((rect.height() * 0.5).min(255.0) as u8);
    p.rect_filled(rect, r, P.track);
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.0 {
        let w = (rect.width() * frac).max(rect.height().min(rect.width()));
        let fill = Rect::from_min_size(rect.min, vec2(w, rect.height()));
        p.rect_filled(fill, r, color);
        let top = Rect::from_min_size(fill.min + vec2(1.0, 1.0), vec2((w - 2.0).max(0.0), rect.height() * 0.42));
        p.rect_filled(top, r, gloss::alpha(Color32::WHITE, 0.28));
    }
}

/// 0 to 1 over the entrance time after `born` (plus `delay`), eased out.
pub fn entrance(ui: &Ui, born: f64, delay: f64) -> f32 {
    let now = ui.input(|i| i.time);
    let t = (((now - born - delay) / motion::ENTRANCE as f64).clamp(0.0, 1.0)) as f32;
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    1.0 - (1.0 - t).powi(3)
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

/// Between two premultiplied colours.
pub fn gloss_mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

/// A one-line section title in the sidebar and the panels.
pub fn section(p: &Painter, at: Pos2, s: &str) {
    p.text(at, Align2::LEFT_CENTER, s, semi(text::SMALL + 0.5), P.fg_subtle);
}

/// The radius used for glass cards.
pub const CARD_RADIUS: f32 = radius::LG as f32;
