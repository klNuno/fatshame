//! Home: every drive as a glass sphere filled to how full it is, and an
//! empty one to pick a folder. One click scans.

use egui::{Align2, Pos2, Rect, Sense, Ui, pos2, vec2};

use crate::app::Action;
use crate::drives::{Drive, EngineGuess};
use crate::fmt;
use crate::gloss;
use crate::i18n::t;
use crate::screens::sidebar;
use crate::theme::{PALETTE as P, icons, motion, text};
use crate::widgets::{self, font, semi};

pub fn show(ui: &mut Ui, drives: &[Drive], admin: bool, born: f64) -> Option<Action> {
    let mut action = None;
    let full = ui.max_rect();
    let p = ui.painter().clone();
    let enter = widgets::entrance(ui, born, 0.0);

    let left = full.min.x + 28.0;
    let top = full.min.y + 34.0;
    let lift = (1.0 - enter) * 10.0;
    widgets::heavy(&p, pos2(left, top + lift), Align2::LEFT_TOP, t().tagline, text::HERO + 4.0, widgets::with_alpha(P.fg, enter));
    p.text(pos2(left + 1.0, top + 50.0 + lift), Align2::LEFT_TOP, t().home_hint, font(text::LABEL), widgets::with_alpha(P.fg_muted, enter));

    // The spheres, in rows, centred in what is left.
    let area = Rect::from_min_max(pos2(full.min.x + 20.0, top + 96.0), pos2(full.max.x - 20.0, full.max.y - 20.0));
    let items = drives.len() + 1;
    let label_h = 78.0;
    let gap = 28.0;
    let (cols, d) = fit(items, area.width(), area.height(), label_h, gap);
    let rows = items.div_ceil(cols);
    let block_h = rows as f32 * (d + label_h) + (rows - 1) as f32 * gap;
    let y0 = area.min.y + ((area.height() - block_h) * 0.42).max(0.0);
    let time = ui.input(|i| i.time) as f32;
    for i in 0..items {
        let (row, col) = (i / cols, i % cols);
        let in_row = if row + 1 == rows { items - row * cols } else { cols };
        let row_w = in_row as f32 * d + (in_row - 1) as f32 * (gap + 24.0);
        let x = area.center().x - row_w * 0.5 + col as f32 * (d + gap + 24.0);
        let y = y0 + row as f32 * (d + label_h + gap);
        let cell = Rect::from_min_size(pos2(x, y), vec2(d, d + label_h));
        let a = widgets::entrance(ui, born, 0.06 + i as f64 * 0.05);
        let cell = cell.translate(vec2(0.0, (1.0 - a) * 14.0));
        let clicked = match drives.get(i) {
            Some(drive) => drive_sphere(ui, cell, d, drive, admin, a, time, i),
            None => pick_sphere(ui, cell, d, a),
        };
        if clicked {
            action = match drives.get(i) {
                Some(drive) => Some(Action::Scan(drive.path.clone())),
                None => rfd::FileDialog::new().pick_folder().map(Action::Scan),
            };
        }
    }
    action
}

/// Columns and sphere diameter for `items` spheres in `w` x `h`.
fn fit(items: usize, w: f32, h: f32, label_h: f32, gap: f32) -> (usize, f32) {
    let mut best = (1, 60.0f32);
    for cols in 1..=items.min(5) {
        let rows = items.div_ceil(cols);
        let by_w = (w - (cols - 1) as f32 * (gap + 24.0)) / cols as f32;
        let by_h = (h - rows as f32 * label_h - (rows - 1) as f32 * gap) / rows as f32;
        let d = by_w.min(by_h).min(230.0);
        if d > best.1 {
            best = (cols, d);
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn drive_sphere(ui: &mut Ui, cell: Rect, d: f32, drive: &Drive, admin: bool, a: f32, time: f32, i: usize) -> bool {
    let sphere = Rect::from_min_size(cell.min, vec2(d, d));
    let resp = ui.interact(sphere, ui.scope_id().with(("sphere", i)), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), motion::HOVER * 2.0);
    // The liquid only moves under the pointer: a still home costs no frames.
    let wave_t = if hover > 0.0 {
        ui.ctx().request_repaint();
        time
    } else {
        0.0
    };
    let p = ui.painter().clone();
    let used = drive.total.saturating_sub(drive.free);
    let frac = if drive.total > 0 { used as f32 / drive.total as f32 } else { 0.0 };
    let c = sphere.center();
    let r = d * 0.5 * (1.0 + 0.03 * hover);
    let mut halo = egui::Mesh::default();
    gloss::glow(&mut halo, c + vec2(0.0, r * 0.95), r * 0.9, r * 0.16, 0.0, gloss::alpha(P.glow_a, 0.35 * a));
    p.add(egui::Shape::mesh(halo));
    let liquid = if frac > 0.9 { P.liquid_full } else { P.liquid };
    let mut painter = p.clone();
    painter.set_opacity(a);
    gloss::sphere(&painter, c, r, frac, liquid, wave_t);
    let name_size = fit_size(ui, &drive.name, (d * 0.17).clamp(20.0, 40.0), r * 1.5);
    widgets::heavy_on_color(&painter, c - vec2(0.0, r * 0.12), Align2::CENTER_CENTER, &drive.name, name_size, P.fg);
    widgets::heavy_on_color(
        &painter,
        c + vec2(0.0, r * 0.2),
        Align2::CENTER_CENTER,
        &fmt::percent(used, drive.total.max(1)),
        (d * 0.09).clamp(13.0, 20.0),
        P.fg,
    );

    let below = sphere.max.y + 14.0;
    let label = if drive.label.is_empty() { drive.fs.clone() } else { drive.label.clone() };
    painter.text(pos2(c.x, below), Align2::CENTER_TOP, label, semi(text::BODY), P.fg);
    let free = t().free_of.replace("{free}", &fmt::bytes(drive.free)).replace("{total}", &fmt::bytes(drive.total));
    painter.text(pos2(c.x, below + 21.0), Align2::CENTER_TOP, free, font(text::SMALL + 0.5), P.fg_muted);
    engine_line(ui, &painter, pos2(c.x, below + 48.0), drive.engine(admin), i);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn engine_line(ui: &mut Ui, p: &egui::Painter, at: Pos2, guess: EngineGuess, i: usize) {
    let (label, why) = sidebar::engine_text(guess);
    let fast = guess == EngineGuess::Fast;
    let color = if fast { P.accent_light } else { P.fg_subtle };
    let f = font(text::SMALL + 0.5);
    let tw = widgets::text_width(ui, label, f.clone());
    let icon_w = if fast { 16.0 } else { 0.0 };
    let total = icon_w + tw + 22.0;
    let mut x = at.x - total * 0.5;
    if fast {
        icons::bolt(p, Rect::from_center_size(pos2(x + 6.0, at.y), vec2(12.0, 12.0)), color);
        x += icon_w;
    }
    p.text(pos2(x, at.y), Align2::LEFT_CENTER, label, f, color);
    let dot = Rect::from_center_size(pos2(x + tw + 14.0, at.y), vec2(16.0, 16.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(dot).id_salt(("engine", i)));
    widgets::info_dot(&mut child, why);
}

fn pick_sphere(ui: &mut Ui, cell: Rect, d: f32, a: f32) -> bool {
    let sphere = Rect::from_min_size(cell.min, vec2(d, d));
    let resp = ui.interact(sphere, ui.scope_id().with("pick-sphere"), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), motion::HOVER * 2.0);
    let mut p = ui.painter().clone();
    p.set_opacity(a);
    let c = sphere.center();
    let r = d * 0.5 * (0.9 + 0.03 * hover);
    gloss::sphere(&p, c, r, 0.0, P.liquid, 0.0);
    let k = (d * 0.16).clamp(22.0, 40.0);
    icons::plus(&p, Rect::from_center_size(c, vec2(k, k)), widgets::with_alpha(P.fg, 0.75 + 0.25 * hover));
    let below = sphere.max.y + 14.0;
    p.text(pos2(c.x, below), Align2::CENTER_TOP, t().pick_folder, semi(text::BODY), P.fg);
    let g = p.layout(t().pick_folder_hint.to_owned(), font(text::SMALL + 0.5), P.fg_muted, d + 40.0);
    let gw = g.size().x;
    p.galley(pos2(c.x - gw * 0.5, below + 21.0), g, P.fg_muted);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The biggest size up to `max` at which `s` fits in `width`.
fn fit_size(ui: &Ui, s: &str, max: f32, width: f32) -> f32 {
    let w = widgets::text_width(ui, s, semi(max));
    if w <= width { max } else { (max * width / w).max(11.0) }
}
