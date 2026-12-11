//! The title bar, Aero glass across the top of the window: a tinted pane
//! with a gloss over its upper half and a streak of sky light, the mark on
//! the left (back to the drives), and on Windows and Linux the caption
//! buttons hanging from the top edge as one glass capsule, the close button
//! red. macOS keeps its own traffic lights on the left of the bar.
//!
//! Pressing the bar drags the window, a double click maximizes it. Where
//! the caption buttons are goes to the window layer each frame
//! ([`crate::window::set_caption`]), so its resize edges stay off them and
//! Windows can offer Snap Layouts on the maximize button.

use egui::{
    Align2, Color32, CornerRadius, Id, Mesh, Painter, PointerButton, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    ViewportCommand, pos2, vec2,
};

use crate::gloss::{self, alpha};
use crate::i18n::t;
use crate::theme::{PALETTE as P, motion, text};
use crate::widgets::{self, semi};

/// Which frame the window has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chrome {
    /// The app draws the caption buttons (Windows, Linux).
    Caption,
    /// The system's traffic lights sit on the left of the bar (macOS).
    Mac,
}

impl Chrome {
    pub fn native() -> Chrome {
        if cfg!(target_os = "macos") { Chrome::Mac } else { Chrome::Caption }
    }

    /// The bar's height in points. On macOS the traffic lights are centred
    /// in a 28 point title bar.
    pub fn height(self) -> f32 {
        match self {
            Chrome::Caption => 36.0,
            Chrome::Mac => 28.0,
        }
    }
}

/// The caption buttons: minimize, maximize, close, in points.
const BUTTON_W: [f32; 3] = [32.0, 32.0, 52.0];
const BUTTON_H: f32 = 24.0;
/// Room left of the mark for the macOS traffic lights.
const MAC_LIGHTS: f32 = 78.0;

pub struct Bar {
    pub chrome: Chrome,
    /// The mark leads back to the drives (a result or a failure is up).
    pub can_home: bool,
}

/// What the bar asks of the app. Window moves go straight to the window.
pub enum BarAction {
    Home,
}

pub fn show(ui: &mut Ui, rect: Rect, bar: &Bar) -> Option<BarAction> {
    let (maximized, fullscreen) = ui.input(|i| {
        let v = i.viewport();
        (v.maximized.unwrap_or(false), v.fullscreen.unwrap_or(false))
    });
    let ctx = ui.ctx().clone();
    let p = ui.painter().with_clip_rect(rect);
    paint_glass(&p, rect, maximized || fullscreen);

    // The bar itself, under everything on it.
    let drag = ui.interact(rect, Id::unique("titlebar"), Sense::click_and_drag());
    if drag.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() && !fullscreen {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    let left = match bar.chrome {
        Chrome::Mac if !fullscreen => MAC_LIGHTS,
        _ => 10.0,
    };
    let mut action = None;
    if mark(ui, &p, rect, left, bar.can_home) {
        action = Some(BarAction::Home);
    }

    let ppp = ctx.pixels_per_point();
    if bar.chrome == Chrome::Caption {
        let (buttons, max) = caption_buttons(ui, &p, rect, maximized);
        crate::window::set_caption(Some(buttons), Some(max), ppp);
    } else {
        crate::window::set_caption(None, None, ppp);
    }
    action
}

/// The pane: the tint from top to bottom, the gloss over the upper half,
/// a glow of sky light and the slanted streaks of a glass reflection, a
/// bright line along the top of a floating window and the lit edge along
/// the bottom.
fn paint_glass(p: &Painter, rect: Rect, flush: bool) {
    let mut mesh = Mesh::default();
    vertical(&mut mesh, rect, P.aero_top, P.aero_bottom);
    let mid = rect.min.y + (rect.height() * 0.48).round();
    vertical(&mut mesh, Rect::from_min_max(rect.min, pos2(rect.max.x, mid)), P.aero_gloss, alpha(P.aero_gloss, 0.35));
    let w = rect.width();
    gloss::glow(&mut mesh, pos2(rect.min.x + 0.3 * w, rect.min.y), 0.32 * w, rect.height() * 1.4, 0.0, alpha(P.aero_streak, 0.16));
    gloss::glow(&mut mesh, pos2(rect.min.x + 0.78 * w, rect.max.y), 0.22 * w, rect.height(), 0.0, alpha(P.aero_streak, 0.08));
    for (at, width, k) in [(0.40, 30.0, 0.10), (0.43, 9.0, 0.12), (0.66, 46.0, 0.07), (0.70, 12.0, 0.09)] {
        streak(&mut mesh, rect, rect.min.x + at * w, width, alpha(Color32::WHITE, k));
    }
    p.add(Shape::mesh(mesh));
    if !flush {
        p.hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, alpha(Color32::WHITE, 0.35)));
    }
    p.hline(rect.x_range(), rect.max.y - 1.5, Stroke::new(1.0, P.aero_rim));
    p.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, P.ink));
}

/// A band of light leaning right across `bar`, centred on `x` at mid
/// height, `color` along its middle and gone at its sides.
fn streak(mesh: &mut Mesh, bar: Rect, x: f32, width: f32, color: Color32) {
    let lean = bar.height() * 0.6;
    let i = mesh.vertices.len() as u32;
    for (y, dx) in [(bar.min.y, lean / 2.0), (bar.max.y, -lean / 2.0)] {
        mesh.colored_vertex(pos2(x + dx - width / 2.0, y), Color32::TRANSPARENT);
        mesh.colored_vertex(pos2(x + dx, y), color);
        mesh.colored_vertex(pos2(x + dx + width / 2.0, y), Color32::TRANSPARENT);
    }
    for k in 0..2 {
        mesh.add_triangle(i + k, i + k + 1, i + k + 4);
        mesh.add_triangle(i + k, i + k + 4, i + k + 3);
    }
}

/// A rect shaded from `top` to `bottom`.
fn vertical(mesh: &mut Mesh, r: Rect, top: Color32, bottom: Color32) {
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(r.left_top(), top);
    mesh.colored_vertex(r.right_top(), top);
    mesh.colored_vertex(r.right_bottom(), bottom);
    mesh.colored_vertex(r.left_bottom(), bottom);
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

/// The logo and the name; a click goes back to the drives.
fn mark(ui: &mut Ui, p: &Painter, bar: Rect, left: f32, can_home: bool) -> bool {
    let size = 20.0;
    let font = semi(text::BODY + 0.5);
    let name_w = widgets::text_width(ui, "fatshame", font.clone());
    let area = Rect::from_min_size(pos2(bar.min.x + left, bar.center().y - 13.0), vec2(size + 14.0 + name_w + 8.0, 26.0));
    let resp = ui.interact(area, Id::unique("titlebar-mark"), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && can_home, motion::HOVER);
    if hover > 0.0 {
        gloss::glass(p, area, 8.0, alpha(P.glass_hover, hover), alpha(P.glass_edge, hover));
    }
    gloss::logo(p, pos2(area.min.x + 5.0, area.center().y - size / 2.0), size);
    let at = pos2(area.min.x + size + 11.0, area.center().y);
    p.text(at + vec2(0.0, 1.0), Align2::LEFT_CENTER, "fatshame", font.clone(), P.ink);
    p.text(at, Align2::LEFT_CENTER, "fatshame", font, P.fg);
    can_home && resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t().back).clicked()
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// The capsule of caption buttons; returns where it is and where its
/// maximize button is.
fn caption_buttons(ui: &mut Ui, p: &Painter, bar: Rect, maximized: bool) -> (Rect, Rect) {
    let ctx = ui.ctx().clone();
    let total: f32 = BUTTON_W.iter().sum();
    let right = bar.max.x - if maximized { 2.0 } else { 8.0 };
    let group = Rect::from_min_size(pos2(right - total, bar.min.y), vec2(total, BUTTON_H));
    let radius = 7u8;

    // The dark outline around the capsule, then each button over it.
    let outline = Rect::from_min_max(pos2(group.min.x - 1.0, group.min.y), pos2(group.max.x + 1.0, group.max.y + 1.0));
    p.rect_filled(outline, CornerRadius { nw: 0, ne: 0, sw: radius + 1, se: radius + 1 }, alpha(P.ink, 0.9));

    let glyphs = [Glyph::Minimize, if maximized { Glyph::Restore } else { Glyph::Maximize }, Glyph::Close];
    let mut x = group.min.x;
    let mut max_rect = group;
    for (i, glyph) in glyphs.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, group.min.y), vec2(BUTTON_W[i], BUTTON_H));
        x += BUTTON_W[i];
        if i == 1 {
            max_rect = r;
        }
        let resp = ui.interact(r, Id::unique(("caption", i)), Sense::click());
        let snap = i == 1 && crate::window::maximize_hover();
        let hovered = resp.hovered() || snap;
        let hover = ctx.animate_bool_with_time(resp.id, hovered, motion::HOVER);
        let pressed = resp.is_pointer_button_down_on();
        let corners = CornerRadius {
            nw: 0,
            ne: 0,
            sw: if i == 0 { radius } else { 0 },
            se: if i == 2 { radius } else { 0 },
        };
        paint_button(p, r, corners, glyph, hover, pressed);
        if i > 0 {
            // The groove between two buttons.
            p.vline(r.min.x - 0.5, r.y_range(), Stroke::new(1.0, alpha(P.ink, 0.9)));
            p.vline(r.min.x + 0.5, r.y_range(), Stroke::new(1.0, alpha(Color32::WHITE, 0.16)));
        }
        let label = match glyph {
            Glyph::Minimize => t().minimize,
            Glyph::Maximize => t().maximize,
            Glyph::Restore => t().restore,
            Glyph::Close => t().close,
        };
        if resp.on_hover_text(label).clicked() {
            ctx.send_viewport_cmd(match glyph {
                Glyph::Minimize => ViewportCommand::Minimized(true),
                Glyph::Maximize | Glyph::Restore => ViewportCommand::Maximized(!maximized),
                Glyph::Close => ViewportCommand::Close,
            });
        }
    }
    (group, max_rect)
}

/// One button: its glass (red for close), the gloss on its upper half, a
/// glow rising from its bottom when hovered, its rim and its glyph.
fn paint_button(p: &Painter, r: Rect, corners: CornerRadius, glyph: Glyph, hover: f32, pressed: bool) {
    let close = glyph == Glyph::Close;
    let base = if close { P.close } else { P.caption };
    p.rect_filled(r, corners, base);
    let glow_color = if close { P.close_glow } else { P.caption_glow };
    let rest = if close { 0.35 } else { 0.0 };
    let k = rest + (1.0 - rest) * hover;
    if k > 0.0 {
        let mut mesh = Mesh::default();
        gloss::glow(&mut mesh, pos2(r.center().x, r.max.y), r.width() * 0.62, r.height() * 0.95, 0.0, alpha(glow_color, 0.85 * k));
        p.with_clip_rect(r.intersect(p.clip_rect())).add(Shape::mesh(mesh));
    }
    let top = Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + (r.height() * 0.46).round()));
    let gloss_k = if pressed { 0.4 } else { 1.0 };
    let mut mesh = Mesh::default();
    vertical(&mut mesh, top, alpha(Color32::WHITE, 0.30 * gloss_k), alpha(Color32::WHITE, 0.12 * gloss_k));
    p.add(Shape::mesh(mesh));
    if pressed {
        p.rect_filled(r, corners, alpha(P.ink, 0.35));
    }
    p.rect_stroke(r, corners, Stroke::new(1.0, alpha(Color32::WHITE, 0.22)), StrokeKind::Inside);
    let c = r.center() + vec2(0.0, 0.5);
    draw_glyph(p, c + vec2(0.0, 1.0), glyph, alpha(P.ink, 0.9));
    draw_glyph(p, c, glyph, Color32::WHITE);
}

fn draw_glyph(p: &Painter, c: egui::Pos2, glyph: Glyph, color: Color32) {
    let s = Stroke::new(1.6, color);
    match glyph {
        Glyph::Minimize => {
            p.line_segment([c + vec2(-5.0, 3.5), c + vec2(5.0, 3.5)], Stroke::new(2.4, color));
        }
        Glyph::Maximize => {
            let r = Rect::from_center_size(c, vec2(11.0, 8.5));
            p.rect_stroke(r, 0.0, s, StrokeKind::Middle);
            p.hline(r.x_range(), r.min.y + 0.6, Stroke::new(1.6, color));
        }
        Glyph::Restore => {
            let back = Rect::from_min_size(c + vec2(-2.5, -5.5), vec2(8.5, 6.5));
            let front = Rect::from_min_size(c + vec2(-5.5, -1.5), vec2(8.5, 6.5));
            p.line_segment([back.left_top(), back.right_top()], s);
            p.line_segment([back.right_top(), back.right_bottom()], s);
            p.line_segment([back.left_top(), pos2(back.min.x, front.min.y)], s);
            p.line_segment([pos2(front.max.x, back.max.y), back.right_bottom()], s);
            p.rect_stroke(front, 0.0, s, StrokeKind::Middle);
        }
        Glyph::Close => {
            let s = Stroke::new(2.2, color);
            p.line_segment([c + vec2(-4.5, -4.0), c + vec2(4.5, 4.0)], s);
            p.line_segment([c + vec2(4.5, -4.0), c + vec2(-4.5, 4.0)], s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_os_gets_its_frame() {
        let native = Chrome::native();
        if cfg!(target_os = "macos") {
            assert_eq!(native, Chrome::Mac);
        } else {
            assert_eq!(native, Chrome::Caption);
        }
        assert!(Chrome::Mac.height() < Chrome::Caption.height());
    }
}
