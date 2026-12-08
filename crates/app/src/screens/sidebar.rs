//! The sidebar: the mark, the drives with their gauges, the folder picker,
//! and the offer to restart elevated. It stays on every screen.

use std::path::Path;

use egui::{Align2, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::Action;
use crate::drives::{Drive, EngineGuess};
use crate::fmt;
use crate::gloss;
use crate::i18n::t;
use crate::theme::{self, PALETTE as P, icons, motion, text};
use crate::widgets::{self, font, semi};

pub const WIDTH: f32 = 256.0;

pub struct Sidebar<'a> {
    pub drives: &'a [Drive],
    pub admin: bool,
    pub offer_elevate: bool,
    /// The path the result or the scan is about: its drive is lit.
    pub active: Option<&'a Path>,
    /// A scan runs: nothing here starts another one.
    pub busy: bool,
}

pub fn show(ui: &mut Ui, rect: Rect, s: &Sidebar) -> Option<Action> {
    let mut action = None;
    let panel = rect.shrink(10.0);
    let p = ui.painter().clone();
    gloss::glass(&p, panel, 20.0, P.glass, P.glass_edge);
    let inner = panel.shrink2(vec2(14.0, 0.0));

    // The mark.
    let top = panel.min.y + 20.0;
    // The mark leads back to the drives.
    let mark = Rect::from_min_size(pos2(inner.min.x - 6.0, top - 6.0), vec2(inner.width() + 12.0, 44.0));
    let resp = ui.interact(mark, ui.scope_id().with("home"), Sense::click());
    let can = !s.busy && s.active.is_some();
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && can, motion::HOVER);
    if hover > 0.0 {
        p.rect_filled(mark, egui::CornerRadius::same(12), widgets::with_alpha(P.glass_hover, hover));
    }
    gloss::logo(&p, pos2(inner.min.x, top), 32.0);
    widgets::heavy(&p, pos2(inner.min.x + 42.0, top + 16.0), Align2::LEFT_CENTER, "fatshame", text::TITLE + 2.0, P.fg);
    if can && resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t().back).clicked() {
        action = Some(Action::Home);
    }

    widgets::section(&p, pos2(inner.min.x + 2.0, top + 70.0), t().drives_title);
    // The actions keep their place at the bottom; the drives scroll above
    // them when there are more than the window holds.
    let y0 = top + 86.0;
    let elevate_h = if s.offer_elevate { 112.0 + 12.0 } else { 0.0 };
    let pick_h = 48.0;
    let floor = panel.max.y - 14.0 - elevate_h;
    let drives_h = if s.drives.is_empty() {
        p.layout(t().no_drives.to_owned(), font(text::SMALL + 0.5), P.fg_subtle, inner.width()).size().y + 12.0
    } else {
        s.drives.len() as f32 * 76.0
    };
    let list_h = drives_h.min((floor - pick_h - 8.0 - y0).max(76.0));
    let list = Rect::from_min_size(pos2(inner.min.x, y0), vec2(inner.width(), list_h));
    let mut child = ui.new_child(UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    ScrollArea::vertical().id_salt("drives").auto_shrink([false, false]).max_height(list_h).show(&mut child, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        if s.drives.is_empty() {
            ui.label(egui::RichText::new(t().no_drives).color(P.fg_subtle).size(text::SMALL + 0.5));
        }
        for (i, d) in s.drives.iter().enumerate() {
            let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), 68.0), Sense::hover());
            let lit = s.active.is_some_and(|a| a == d.path);
            if drive_card(ui, card, d, s, lit, i) && !s.busy {
                action = Some(Action::Scan(d.path.clone()));
            }
        }
    });
    let pick = Rect::from_min_size(pos2(inner.min.x, list.max.y + 8.0), vec2(inner.width(), pick_h));
    if pick_card(ui, pick, s.busy) {
        action = rfd::FileDialog::new().pick_folder().map(Action::Scan);
    }

    if s.offer_elevate {
        let card = Rect::from_min_max(pos2(inner.min.x, panel.max.y - 14.0 - 112.0), pos2(inner.max.x, panel.max.y - 14.0));
        if elevate_card(ui, card) {
            action = Some(Action::Elevate);
        }
    }
    action
}

fn hover_glass(ui: &Ui, rect: Rect, id: egui::Id, hovered: bool, lit: bool) -> f32 {
    let hover = ui.ctx().animate_bool_with_time(id, hovered, motion::HOVER);
    let (fill, edge) = if lit {
        (P.glass_lit, P.glass_edge_hover)
    } else {
        (widgets::gloss_mix(P.glass, P.glass_hover, hover), widgets::gloss_mix(P.glass_edge, P.glass_edge_hover, hover))
    };
    gloss::glass(ui.painter(), rect, widgets::CARD_RADIUS - 2.0, fill, edge);
    hover
}

fn drive_card(ui: &mut Ui, rect: Rect, d: &Drive, s: &Sidebar, lit: bool, i: usize) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with(("drive", i)), Sense::click());
    hover_glass(ui, rect, resp.id, resp.hovered() && !s.busy, lit);
    let p = ui.painter();
    let used = d.total.saturating_sub(d.free);
    let frac = if d.total > 0 { used as f32 / d.total as f32 } else { 0.0 };
    let x = rect.min.x + 14.0;
    let name = widgets::heavy(p, pos2(x, rect.min.y + 22.0), Align2::LEFT_CENTER, &d.name, text::LABEL + 3.0, P.fg);
    let guess = d.engine(s.admin);
    if guess == EngineGuess::Fast {
        icons::bolt(p, Rect::from_center_size(pos2(name.max.x + 11.0, name.center().y), vec2(12.0, 12.0)), P.accent_light);
    }
    let line = format!("{} / {}", fmt::bytes(used), fmt::bytes(d.total));
    p.text(pos2(x, rect.min.y + 47.0), Align2::LEFT_CENTER, line, font(text::SMALL), P.fg_muted);

    let c = pos2(rect.max.x - 34.0, rect.center().y);
    let (from, to) = if frac > 0.9 { (P.warning, P.danger) } else { (P.accent_light, P.liquid) };
    gloss::ring(p, c, 19.0, 5.0, frac, from, to);
    p.text(c, Align2::CENTER_CENTER, format!("{}%", (frac * 100.0).round() as u32), semi(text::SMALL - 1.0), P.fg);

    let resp = if s.busy { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
    let resp = resp.on_hover_ui(|ui| {
        ui.set_max_width(300.0);
        let label = if d.label.is_empty() { d.fs.clone() } else { format!("{}  {}", d.label, d.fs) };
        ui.label(egui::RichText::new(label).font(semi(text::BODY)).color(P.fg));
        ui.label(
            egui::RichText::new(t().free_of.replace("{free}", &fmt::bytes(d.free)).replace("{total}", &fmt::bytes(d.total)))
                .color(P.fg_muted)
                .size(text::SMALL + 0.5),
        );
        ui.add_space(4.0);
        let (name, why) = engine_text(guess);
        ui.label(egui::RichText::new(name).font(semi(text::SMALL + 0.5)).color(if guess == EngineGuess::Fast { P.accent_light } else { P.fg }));
        ui.label(egui::RichText::new(why).color(P.fg_muted).size(text::SMALL + 0.5));
    });
    resp.clicked()
}

pub fn engine_text(guess: EngineGuess) -> (&'static str, &'static str) {
    match guess {
        EngineGuess::Fast => (t().engine_fast, t().why_fast),
        EngineGuess::WalkNotAdmin => (t().engine_walk, t().why_walk_admin),
        EngineGuess::WalkFileSystem => (t().engine_walk, t().why_walk_fs),
        EngineGuess::WalkOs => (t().engine_walk, t().why_walk_os),
    }
}

fn pick_card(ui: &mut Ui, rect: Rect, busy: bool) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with("pick"), Sense::click());
    let hover = hover_glass(ui, rect, resp.id, resp.hovered() && !busy, false);
    let p = ui.painter();
    let c = pos2(rect.min.x + 26.0, rect.center().y);
    p.circle_filled(c, 13.0, widgets::gloss_mix(P.glass_hover, P.glass_lit, hover));
    icons::plus(p, Rect::from_center_size(c, vec2(12.0, 12.0)), P.fg);
    p.text(pos2(rect.min.x + 48.0, rect.center().y), Align2::LEFT_CENTER, t().pick_folder, semi(text::BODY), P.fg);
    let resp = if busy { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
    resp.on_hover_text(t().pick_folder_hint).clicked() && !busy
}

fn elevate_card(ui: &mut Ui, rect: Rect) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with("elevate"), Sense::click());
    let hover = hover_glass(ui, rect, resp.id, resp.hovered(), false);
    let p = ui.painter();
    let x = rect.min.x + 14.0;
    icons::shield(p, Rect::from_min_size(pos2(x, rect.min.y + 13.0), vec2(16.0, 16.0)), theme::mix(P.fg, hover, P.accent_light));
    p.text(pos2(x + 24.0, rect.min.y + 21.0), Align2::LEFT_CENTER, t().restart_admin, semi(text::BODY), P.fg);
    let g = p.layout(t().admin_hint.to_owned(), font(text::SMALL), P.fg_muted, rect.width() - 28.0);
    p.galley(pos2(x, rect.min.y + 38.0), g, P.fg_muted);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
