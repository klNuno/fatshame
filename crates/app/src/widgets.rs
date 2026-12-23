//! Small painted widgets shared by the screens.

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, FontFamily, FontId, Painter, Pos2, Rect, Response, RichText, Sense, Ui, Vec2, pos2, vec2};

use crate::skin;
use crate::theme::{fonts, mix, motion, og, pal, text};

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, fonts::semibold())
}

pub fn text_width(ctx: &egui::Context, s: &str, font: FontId) -> f32 {
    ctx.fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font, Color32::WHITE).size().x)
}

/// How wide texts come out in one font, letter by letter: for fitting
/// thousands of names without laying each one out.
pub struct Ruler {
    ctx: egui::Context,
    font: FontId,
    seen: HashMap<char, f32>,
}

impl Ruler {
    pub fn new(ctx: &egui::Context, font: FontId) -> Ruler {
        Ruler { ctx: ctx.clone(), font, seen: HashMap::new() }
    }

    fn letter(&mut self, c: char) -> f32 {
        let (ctx, font) = (&self.ctx, &self.font);
        *self.seen.entry(c).or_insert_with(|| ctx.fonts_mut(|f| f.glyph_width(font, c)))
    }

    pub fn width(&mut self, s: &str) -> f32 {
        s.chars().map(|c| self.letter(c)).sum()
    }

    /// `s` cut to `max` points, with three dots when cut; "" with no room.
    pub fn fit(&mut self, s: &str, max: f32) -> String {
        if self.width(s) <= max {
            return s.to_owned();
        }
        let mut room = max - self.width("...");
        let mut out = String::new();
        for c in s.chars() {
            room -= self.letter(c);
            if room < 0.0 {
                break;
            }
            out.push(c);
        }
        if !out.is_empty() {
            out.truncate(out.trim_end().len());
            out.push_str("...");
        }
        out
    }

    /// `s` without its start when it is too long: the end of a path tells
    /// the most.
    pub fn fit_end(&mut self, s: &str, max: f32) -> String {
        if self.width(s) <= max {
            return s.to_owned();
        }
        let mut room = max - self.width("...");
        let mut from = s.len();
        for (i, c) in s.char_indices().rev() {
            room -= self.letter(c);
            if room < 0.0 {
                break;
            }
            from = i;
        }
        if from == s.len() { String::new() } else { format!("...{}", &s[from..]) }
    }
}

/// `s` cut to fit `max` points, with three dots when cut.
pub fn fit(ui: &Ui, s: &str, font: &FontId, max: f32) -> String {
    Ruler::new(ui.ctx(), font.clone()).fit(s, max)
}

/// 0 to 1 as the pointer comes over `resp`.
pub fn hover(ui: &Ui, resp: &Response, on: bool) -> f32 {
    ui.ctx().animate_bool_with_time(resp.id, on && ui.is_enabled(), motion::HOVER)
}

/// A painted icon: painter, its box, its colour.
pub type Icon = fn(&Painter, Rect, Color32);

/// How wide `button` comes out.
pub fn button_width(ctx: &egui::Context, label: &str, icon: bool) -> f32 {
    text_width(ctx, label, semi(text::BODY)) + if icon { 22.0 } else { 0.0 } + 28.0
}

/// A button with an optional painted icon. `color` makes it the main action.
pub fn button(ui: &mut Ui, label: &str, icon: Option<Icon>, color: Option<Color32>) -> Response {
    let size = vec2(button_width(ui.ctx(), label, icon.is_some()), 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    button_at(ui, rect, &resp, label, icon, color);
    if ui.is_enabled() { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

fn button_at(ui: &Ui, rect: Rect, resp: &Response, label: &str, icon: Option<Icon>, color: Option<Color32>) {
    let t = pal();
    let k = hover(ui, resp, resp.hovered() || resp.has_focus());
    let p = ui.painter();
    skin::plate(p, rect, color, k, resp.is_pointer_button_down_on());
    let fg = match color {
        Some(_) if !og() => Color32::WHITE,
        Some(c) => if luma(c) < 0.45 { Color32::WHITE } else { t.on_tile },
        None => t.fg,
    };
    let mut x = rect.min.x + 14.0;
    if let Some(icon) = icon {
        icon(p, Rect::from_center_size(pos2(x + 7.0, rect.center().y), Vec2::splat(16.0)), fg);
        x += 22.0;
    }
    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, semi(text::BODY), fg);
}

fn luma(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

/// An icon alone, its ground showing under the pointer. `on` keeps it lit.
pub fn icon_button(ui: &mut Ui, rect: Rect, salt: &str, icon: Icon, tip: &str, on: bool) -> Response {
    let resp = ui.interact(rect, ui.scope_id().with(salt), Sense::click());
    let k = hover(ui, &resp, resp.hovered() || on);
    let t = pal();
    skin::lit(ui.painter(), rect, t.radius, k);
    // egui fades it where the ui is off.
    let color = match ui.is_enabled() {
        _ if og() => t.fg,
        true => mix(t.fg, k, t.muted),
        false => t.subtle,
    };
    icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(16.0)), color);
    let resp = if ui.is_enabled() { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
}

/// What a tooltip says, off its sides: egui gives it the margin of a menu,
/// whose rows bring their own.
pub fn tip(ui: &mut Ui, width: f32, says: impl FnOnce(&mut Ui)) {
    ui.set_max_width(width);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 2)).show(ui, says);
}

/// A hint: a title and a sentence under it.
pub fn hint(ui: &mut Ui, title: &str, why: &str) {
    tip(ui, 320.0, |ui| {
        let t = pal();
        if !title.is_empty() {
            ui.label(RichText::new(title).font(semi(text::BODY)).color(t.fg));
        }
        ui.label(RichText::new(why).color(t.muted).size(text::LIST));
    });
}

/// A square in a category's colour.
pub fn swatch(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let r = Rect::from_center_size(center, Vec2::splat(size));
    let mut m = egui::Mesh::default();
    skin::rounded(&mut m, r, 2.0, 1.0 / p.pixels_per_point(), &[(0.0, if og() { mix(Color32::WHITE, 0.4, color) } else { color }), (1.0, color)]);
    p.add(egui::Shape::mesh(m));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cut_at_the_end_and_paths_at_the_start() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut r = Ruler::new(ui.ctx(), font(12.0));
            let whole = r.width("Windows/System32/drivers");
            assert!((whole - text_width(ui.ctx(), "Windows/System32/drivers", font(12.0))).abs() < whole * 0.03);
            assert_eq!(r.fit("Windows/System32/drivers", whole + 1.0), "Windows/System32/drivers");
            let cut = r.fit("Windows/System32/drivers", whole * 0.6);
            assert!(cut.starts_with("Windows/") && cut.ends_with("...") && r.width(&cut) <= whole * 0.6, "{cut}");
            let end = r.fit_end("Windows/System32/drivers", whole * 0.6);
            assert!(end.starts_with("...") && end.ends_with("/drivers") && r.width(&end) <= whole * 0.6, "{end}");
            assert_eq!(r.fit("Windows", 2.0), "");
        });
        out.textures_delta.clear();
    }
}
