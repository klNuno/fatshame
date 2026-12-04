//! Home: the drives as cards and a folder picker. One click scans.

use egui::{
    Align2, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use crate::app::Action;
use crate::drives::{Drive, EngineGuess};
use crate::fmt;
use crate::i18n::t;
use crate::theme::{self, PALETTE as P, icons, motion, radius, space, text};
use crate::widgets::{self, ButtonKind, font, semi};

const CARD_W: f32 = 300.0;
const CARD_H: f32 = 164.0;
const GAP: f32 = 16.0;

pub fn show(ui: &mut Ui, drives: &[Drive], admin: bool, offer_elevate: bool, born: f64) -> Option<Action> {
    let mut action = None;
    let full = ui.max_rect();
    let cols = (((full.width() - 2.0 * space::XL * 2.0 + GAP) / (CARD_W + GAP)).floor() as usize).clamp(1, 4);
    let items = drives.len() + 1;
    let cols = cols.min(items);
    let grid_w = cols as f32 * CARD_W + (cols - 1) as f32 * GAP;
    let rows = items.div_ceil(cols);
    let grid_h = rows as f32 * CARD_H + (rows - 1) as f32 * GAP;
    let head_h = 120.0;
    let total_h = head_h + grid_h;
    let left = full.center().x - grid_w * 0.5;
    let top = (full.center().y - total_h * 0.5).max(full.min.y + space::XL * 2.0);

    let p = ui.painter().clone();
    // The wordmark and the one line under it.
    let enter = widgets::entrance(ui, born, 0.0);
    let lift = (1.0 - enter) * 8.0;
    widgets::heavy(&p, pos2(left, top + lift), Align2::LEFT_TOP, "fatshame", text::GIANT, widgets::with_alpha(P.fg, enter));
    p.text(
        pos2(left + 2.0, top + 66.0 + lift),
        Align2::LEFT_TOP,
        t().tagline,
        font(text::LABEL + 1.0),
        widgets::with_alpha(P.fg_muted, enter),
    );

    // Not elevated on Windows: the offer to restart elevated sits right of
    // the wordmark, after the engine it gets now and why.
    if offer_elevate {
        let r = Rect::from_min_size(pos2(left + grid_w - 520.0, top + 18.0), vec2(520.0, 36.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
        child.set_opacity(enter);
        if widgets::button(&mut child, ButtonKind::Secondary, t().restart_admin, Some(icons::shield)).clicked() {
            action = Some(Action::Elevate);
        }
        child.add_space(space::SM);
        widgets::info_dot(&mut child, t().admin_hint);
        widgets::chip(&mut child, t().engine_walk, P.fg_muted, None);
    }

    let grid_top = top + head_h;
    for i in 0..items {
        let (c, r) = (i % cols, i / cols);
        let rect = Rect::from_min_size(
            pos2(left + c as f32 * (CARD_W + GAP), grid_top + r as f32 * (CARD_H + GAP)),
            vec2(CARD_W, CARD_H),
        );
        let enter = widgets::entrance(ui, born, 0.05 + i as f64 * 0.04);
        let rect = rect.translate(vec2(0.0, (1.0 - enter) * 10.0));
        let clicked = if let Some(d) = drives.get(i) {
            drive_card(ui, rect, d, admin, enter, i)
        } else {
            folder_card(ui, rect, enter)
        };
        if clicked {
            action = match drives.get(i) {
                Some(d) => Some(Action::Scan(d.path.clone())),
                None => rfd::FileDialog::new().pick_folder().map(Action::Scan),
            };
        }
    }
    if drives.is_empty() {
        p.text(
            pos2(left, grid_top + CARD_H + GAP + 8.0),
            Align2::LEFT_TOP,
            t().no_drives,
            font(text::BODY),
            P.fg_subtle,
        );
    }
    action
}

fn card_base(ui: &mut Ui, rect: Rect, id: usize, alpha: f32) -> (egui::Response, f32) {
    let resp = ui.interact(rect, ui.scope_id().with(("card", id)), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), motion::HOVER);
    let fill = theme::mix(P.bg_card_hover, hover, P.bg_card);
    let border = theme::mix(P.fg_subtle, hover, P.border);
    ui.painter().rect(
        rect,
        CornerRadius::same(radius::LG),
        widgets::with_alpha(fill, alpha),
        Stroke::new(1.0, widgets::with_alpha(border, alpha)),
        StrokeKind::Inside,
    );
    (resp.on_hover_cursor(egui::CursorIcon::PointingHand), hover)
}

fn drive_card(ui: &mut Ui, rect: Rect, d: &Drive, admin: bool, alpha: f32, id: usize) -> bool {
    let (resp, hover) = card_base(ui, rect, id, alpha);
    let a = |c| widgets::with_alpha(c, alpha);
    let p = ui.painter().clone();
    let inner = rect.shrink(18.0);
    let used = d.total.saturating_sub(d.free);
    let frac = if d.total > 0 { used as f32 / d.total as f32 } else { 0.0 };

    icons::drive(&p, Rect::from_min_size(inner.min, vec2(26.0, 26.0)), a(P.fg_muted), a(theme::mix(P.accent, hover, P.fg_subtle)));
    let name_x = inner.min.x + 38.0;
    widgets::heavy(&p, pos2(name_x, inner.min.y - 2.0), Align2::LEFT_TOP, &d.name, text::TITLE + 2.0, a(P.fg));
    let label = if d.label.is_empty() { d.fs.clone() } else { d.label.clone() };
    let fs_w = widgets::text_width(ui, &d.fs, font(text::SMALL));
    p.text(
        pos2(name_x, inner.min.y + 26.0),
        Align2::LEFT_TOP,
        label,
        font(text::SMALL + 0.5),
        a(P.fg_subtle),
    );
    // The file system, top right.
    let fs_rect = Rect::from_min_size(pos2(inner.max.x - fs_w - 16.0, inner.min.y), vec2(fs_w + 16.0, 22.0));
    p.rect_filled(fs_rect, CornerRadius::same(11), a(P.bg_muted));
    p.text(fs_rect.center(), Align2::CENTER_CENTER, &d.fs, font(text::SMALL), a(P.fg_muted));

    // The gauge: thick, the card's main thing.
    let bar = Rect::from_min_size(pos2(inner.min.x, inner.min.y + 56.0), vec2(inner.width(), 12.0));
    let fill = if frac > 0.9 { P.warning } else { theme::mix(P.fg, 0.55 + 0.25 * hover, P.fg_subtle) };
    widgets::bar(&p, bar, frac, a(fill), a(P.bar_track));
    let free = t().free_of.replace("{free}", &fmt::bytes(d.free)).replace("{total}", &fmt::bytes(d.total));
    p.text(pos2(inner.min.x, bar.max.y + 9.0), Align2::LEFT_TOP, free, font(text::BODY), a(P.fg_muted));
    let pct = fmt::percent(used, d.total.max(1));
    p.text(pos2(inner.max.x, bar.max.y + 9.0), Align2::RIGHT_TOP, pct, semi(text::BODY), a(P.fg_muted));
    p.line_segment(
        [pos2(inner.min.x, inner.max.y - 24.0), pos2(inner.max.x, inner.max.y - 24.0)],
        Stroke::new(1.0, a(P.border)),
    );

    // The engine, bottom row, with its "i".
    let guess = d.engine(admin);
    engine_row(ui, pos2(inner.min.x, inner.max.y - 6.0), guess, alpha, id);
    resp.clicked()
}

fn engine_row(ui: &mut Ui, at: Pos2, guess: EngineGuess, alpha: f32, id: usize) {
    let fast = guess == EngineGuess::Fast;
    let (label, why) = match guess {
        EngineGuess::Fast => (t().engine_fast, t().why_fast),
        EngineGuess::WalkNotAdmin => (t().engine_walk, t().why_walk_admin),
        EngineGuess::WalkFileSystem => (t().engine_walk, t().why_walk_fs),
        EngineGuess::WalkOs => (t().engine_walk, t().why_walk_os),
    };
    let color = widgets::with_alpha(if fast { P.accent } else { P.fg_subtle }, alpha);
    let p = ui.painter().clone();
    let mut x = at.x;
    if fast {
        icons::bolt(&p, Rect::from_center_size(pos2(x + 6.0, at.y), vec2(13.0, 13.0)), color);
        x += 16.0;
    }
    let r = p.text(pos2(x, at.y), Align2::LEFT_CENTER, label, font(text::SMALL + 0.5), color);
    let dot = Rect::from_center_size(pos2(r.max.x + 12.0, at.y), vec2(16.0, 16.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(dot).id_salt(("engine", id)));
    widgets::info_dot(&mut child, why);
}

fn folder_card(ui: &mut Ui, rect: Rect, alpha: f32) -> bool {
    let resp = ui.interact(rect, ui.scope_id().with("pick"), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), motion::HOVER);
    let p = ui.painter().clone();
    let fill = theme::mix(P.bg_card, hover, P.bg);
    p.rect_filled(rect, CornerRadius::same(radius::LG), widgets::with_alpha(fill, alpha));
    let border = widgets::with_alpha(theme::mix(P.fg_muted, hover, P.border), alpha);
    dashed_rect(&p, rect.shrink(0.5), border);
    let c = rect.center() - vec2(0.0, 18.0);
    let ring = Rect::from_center_size(c, vec2(40.0, 40.0));
    p.circle_filled(ring.center(), 20.0, widgets::with_alpha(P.bg_muted, alpha));
    icons::plus(&p, ring.shrink(8.0), widgets::with_alpha(theme::mix(P.fg, hover, P.fg_muted), alpha));
    p.text(c + vec2(0.0, 34.0), Align2::CENTER_TOP, t().pick_folder, semi(text::LABEL), widgets::with_alpha(P.fg, alpha));
    p.text(
        c + vec2(0.0, 56.0),
        Align2::CENTER_TOP,
        t().pick_folder_hint,
        font(text::SMALL),
        widgets::with_alpha(P.fg_subtle, alpha),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn dashed_rect(p: &egui::Painter, r: Rect, color: egui::Color32) {
    let k = radius::LG as f32;
    let pts = [
        pos2(r.min.x + k, r.min.y),
        pos2(r.max.x - k, r.min.y),
        pos2(r.max.x, r.min.y + k),
        pos2(r.max.x, r.max.y - k),
        pos2(r.max.x - k, r.max.y),
        pos2(r.min.x + k, r.max.y),
        pos2(r.min.x, r.max.y - k),
        pos2(r.min.x, r.min.y + k),
    ];
    let stroke = Stroke::new(1.2, color);
    for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7)] {
        p.extend(Shape::dashed_line(&[pts[a], pts[b]], stroke, 6.0, 5.0));
    }
    // Corners as quarter arcs.
    let corners = [
        (pos2(r.max.x - k, r.min.y + k), -90.0f32),
        (pos2(r.max.x - k, r.max.y - k), 0.0),
        (pos2(r.min.x + k, r.max.y - k), 90.0),
        (pos2(r.min.x + k, r.min.y + k), 180.0),
    ];
    for (c, start) in corners {
        let arc: Vec<Pos2> = (0..=6)
            .map(|i| {
                let a = (start + 15.0 * i as f32).to_radians();
                c + vec2(a.cos(), a.sin()) * k
            })
            .collect();
        p.add(Shape::line(arc, stroke));
    }
}
