//! Small painted widgets shared by the screens.

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, vec2,
};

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

pub fn text_width(ui: &Ui, s: &str, font: FontId) -> f32 {
    ui.ctx().fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font, Color32::WHITE).size().x)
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
    /// The accent fill: the one main action of a screen.
    Primary,
    /// A quiet button on a card.
    Ghost,
    /// A raised neutral button: an offer next to a hint, never the main action.
    Secondary,
}

/// A button with an optional painted icon.
pub fn button(
    ui: &mut Ui,
    kind: ButtonKind,
    label_text: &str,
    icon: Option<Icon>,
) -> Response {
    let f = semi(text::BODY);
    let tw = text_width(ui, label_text, f.clone());
    let icon_w = if icon.is_some() { 22.0 } else { 0.0 };
    let size = vec2(tw + icon_w + 28.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), motion::HOVER);
    let pressed = resp.is_pointer_button_down_on();
    let (fill, fg, stroke) = match kind {
        ButtonKind::Primary => {
            let fill = theme::mix(P.fg, 0.14 * hover, P.accent);
            (fill, P.accent_fg, Stroke::NONE)
        }
        ButtonKind::Secondary => {
            let fill = theme::mix(P.bg_card_hover, 1.0 - hover, P.bg_elevated);
            (fill, P.fg, Stroke::new(1.0, theme::mix(P.fg_subtle, hover, P.border)))
        }
        ButtonKind::Ghost => {
            let fill = theme::mix(P.bg_card_hover, hover, P.bg_muted);
            (fill, P.fg, Stroke::new(1.0, P.border))
        }
    };
    let r = if pressed { rect.shrink(1.0) } else { rect };
    let p = ui.painter();
    p.rect(r, CornerRadius::same(radius::MD), fill, stroke, StrokeKind::Inside);
    let mut x = r.min.x + 14.0;
    if let Some(icon) = icon {
        icon(p, Rect::from_center_size(Pos2::new(x + 8.0, r.center().y), Vec2::splat(16.0)), fg);
        x += icon_w;
    }
    p.text(Pos2::new(x, r.center().y), Align2::LEFT_CENTER, label_text, f, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A pill with text, and a painted icon before it.
/// A painted icon: painter, its box, its colour.
pub type Icon = fn(&Painter, Rect, Color32);

pub fn chip(ui: &mut Ui, s: &str, color: Color32, icon: Option<Icon>) -> Response {
    let f = font(text::SMALL + 0.5);
    let tw = text_width(ui, s, f.clone());
    let icon_w = if icon.is_some() { 16.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + icon_w + 20.0, 26.0), Sense::hover());
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(13), P.bg_muted, Stroke::new(1.0, P.border), StrokeKind::Inside);
    let mut x = rect.min.x + 10.0;
    if let Some(icon) = icon {
        icon(p, Rect::from_center_size(Pos2::new(x + 6.0, rect.center().y), Vec2::splat(12.0)), color);
        x += icon_w;
    }
    p.text(Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, s, f, color);
    resp
}

/// A horizontal bar: a track and a fill of `frac` of it.
pub fn bar(p: &Painter, rect: Rect, frac: f32, fill: Color32, track: Color32) {
    let r = CornerRadius::same((rect.height() * 0.5).min(255.0) as u8);
    p.rect_filled(rect, r, track);
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.0 {
        let w = (rect.width() * frac).max(rect.height().min(rect.width()));
        p.rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), r, fill);
    }
}

/// Fades and lifts content in over the card entrance time, from `born`.
pub fn entrance(ui: &Ui, born: f64, delay: f64) -> f32 {
    let now = ui.input(|i| i.time);
    let t = (((now - born - delay) / motion::CARD_ENTRANCE as f64).clamp(0.0, 1.0)) as f32;
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    // ease-out cubic
    1.0 - (1.0 - t).powi(3)
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}
