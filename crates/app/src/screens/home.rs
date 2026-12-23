//! Home: every drive as a bar, as long as the drive is big and filled to
//! how full it is. One click scans, or shows the result kept in memory.

use std::path::Path;

use egui::{Align2, CursorIcon, Rect, Response, ScrollArea, Sense, Ui, pos2, vec2};

use crate::app::Action;
use crate::drives::{Drive, EngineGuess};
use crate::i18n::t;
use crate::theme::{icons, pal, text};
use crate::widgets::{self, Icon, font, hint, semi};
use crate::{fmt, skin};

/// A bar's height, and the shortest one: its texts need the room.
pub const BAR: f32 = 58.0;
const SHORTEST: f32 = 250.0;
/// The line over a drive's bar.
const OVER: f32 = 32.0;

/// Left and right of a page's column.
pub fn margin(width: f32) -> f32 {
    (width * 0.06).clamp(24.0, 72.0)
}

pub struct Home<'a> {
    pub drives: &'a [Drive],
    pub admin: bool,
    /// Offer the access a full scan needs.
    pub offer_elevate: bool,
    /// The folder whose result is kept: it opens without a scan.
    pub kept: Option<&'a Path>,
}

pub fn show(ui: &mut Ui, s: &Home) -> Option<Action> {
    let mut action = None;
    let full = ui.max_rect();
    let side = margin(full.width());
    ScrollArea::vertical().id_salt("home").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = full.width() - 2.0 * side;
        // Room above the title: less of it in a low window, where the bars
        // shrink too, so that the last rows show without a scroll.
        let top = (full.height() * 0.085).clamp(20.0, 64.0);
        let n = s.drives.len() as f32;
        let column = width.min(560.0);
        let offer = s.offer_elevate.then(|| ui.painter().layout(t().admin_hint.to_owned(), font(text::BODY), pal().muted, column));
        let kept = s.kept.filter(|&k| s.drives.iter().all(|d| d.path != k));
        let whole = |(top, bar, gap): (f32, f32, f32)| {
            let kept = if kept.is_some() { bar + 14.0 } else { 0.0 };
            let elevate = offer.as_ref().map_or(0.0, |hint| gap + 44.0 + hint.size().y);
            top + 42.0 + gap + n * (OVER + bar + gap) + kept + bar + elevate
        };
        let sizes = [(top, BAR, 26.0), (top, 40.0, 14.0), (20.0, 40.0, 10.0)];
        let (top, bar, gap) = sizes.into_iter().find(|&s| whole(s) <= full.height()).unwrap_or(sizes[2]);
        ui.add_space(top);
        let row = |ui: &mut Ui, w: f32, h: f32| {
            let (r, resp) = ui.allocate_exact_size(vec2(full.width(), h), Sense::hover());
            (Rect::from_min_size(pos2(full.min.x + side, r.min.y), vec2(w, h)), resp)
        };
        let (title, _) = row(ui, width, 38.0);
        skin::halo_text(ui.painter(), title.left_top(), Align2::LEFT_TOP, t().home_title, semi(text::HERO), pal().fg);
        ui.add_space(gap + 4.0);

        if s.drives.is_empty() {
            let (r, _) = row(ui, width, 40.0);
            skin::halo_text(ui.painter(), r.left_top(), Align2::LEFT_TOP, t().no_drives, font(text::LABEL), pal().muted);
        }
        let biggest = s.drives.iter().map(|d| d.total).max().unwrap_or(0).max(1);
        for drive in s.drives {
            let w = (width * (drive.total as f64 / biggest as f64) as f32).max(SHORTEST).min(width).round();
            let (r, _) = row(ui, w, OVER + bar);
            if drive_bar(ui, r, drive, s) {
                action = Some(Action::Open(drive.path.clone()));
            }
            ui.add_space(gap);
        }

        // A result of a folder that is no drive has its own way back.
        if let Some(kept) = kept {
            let (r, _) = row(ui, column, bar);
            if slot(ui, r, "kept", icons::folder, &kept.display().to_string(), t().result_kept, true).clicked() {
                action = Some(Action::Open(kept.to_owned()));
            }
            ui.add_space(14.0);
        }
        let (r, _) = row(ui, column, bar);
        if slot(ui, r, "pick", icons::plus, t().pick_folder, t().pick_folder_hint, false).clicked() {
            action = Some(Action::Pick);
        }
        if let Some(hint) = &offer {
            ui.add_space(gap);
            let (r, _) = row(ui, column, 44.0 + hint.size().y);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("elevate"));
            if widgets::button(&mut child, t().restart_admin, Some(icons::shield), None).clicked() {
                action = Some(Action::Elevate);
            }
            let at = pos2(r.min.x, r.min.y + 42.0);
            for (k, line) in hint.rows.iter().enumerate() {
                let y = at.y + k as f32 * line.size.y;
                skin::halo_text(ui.painter(), pos2(at.x, y), Align2::LEFT_TOP, line.text().trim_end(), font(text::BODY), pal().muted);
            }
        }
        ui.add_space(24.0);
    });
    action
}

/// Why the scan of a drive goes fast or not.
fn why(guess: EngineGuess) -> &'static str {
    match guess {
        EngineGuess::Fast => t().why_fast,
        EngineGuess::WalkNotAdmin => t().why_walk_admin,
        EngineGuess::WalkFileSystem => t().why_walk_fs,
        EngineGuess::WalkOs => t().why_walk_os,
    }
}

/// The drive's name and what is free over its bar; true when clicked.
fn drive_bar(ui: &mut Ui, r: Rect, drive: &Drive, s: &Home) -> bool {
    let c = pal();
    let bar = Rect::from_min_max(pos2(r.min.x, r.min.y + OVER), r.max);
    let resp = ui.interact(r, ui.scope_id().with(("drive", &drive.path)), Sense::click());
    let hover = widgets::hover(ui, &resp, resp.hovered() || resp.has_focus());
    let used = drive.total.saturating_sub(drive.free);
    let frac = if drive.total > 0 { used as f32 / drive.total as f32 } else { 0.0 };
    let color = if frac > 0.9 { c.full_bar } else { c.used };

    // The line over the bar: what is free keeps its place on the right, the
    // name gives way, then the label.
    let base = bar.min.y - 10.0;
    let p = ui.painter();
    let (big, quiet, strong) = (semi(text::TITLE), font(text::LABEL - 1.0), semi(text::LABEL - 1.0));
    let free = t().free.replace("{n}", "\u{0}");
    let (before, after) = free.split_once('\u{0}').unwrap_or(("", ""));
    let mut right = bar.max.x;
    for (s, font, color) in [(after, &quiet, c.muted), (&fmt::bytes(drive.free), &strong, c.fg), (before, &quiet, c.muted)] {
        if !s.is_empty() {
            right = skin::halo_text(p, pos2(right, base), Align2::RIGHT_BOTTOM, s, font.clone(), color).min.x;
        }
    }
    let name = widgets::Ruler::new(ui.ctx(), big.clone()).fit_end(&drive.name, right - bar.min.x - 14.0);
    let mut x = skin::halo_text(p, pos2(bar.min.x, base + 3.0), Align2::LEFT_BOTTOM, &name, big, c.fg).max.x + 10.0;
    let label = if drive.label.is_empty() { &drive.fs } else { &drive.label };
    let label = widgets::fit(ui, label, &quiet, right - x - 14.0);
    if !label.is_empty() {
        x = skin::halo_text(p, pos2(x, base), Align2::LEFT_BOTTOM, &label, quiet.clone(), c.muted).max.x + 12.0;
    }
    if s.kept == Some(drive.path.as_path()) && right - x - 14.0 > widgets::text_width(ui.ctx(), t().result_kept, strong.clone()) {
        skin::halo_text(p, pos2(x, base), Align2::LEFT_BOTTOM, t().result_kept, strong, c.accent);
    }

    skin::tank(p, bar, (0.0, frac), color, hover);
    // What is used, on the filled part, or past it when that is too short.
    let says = fmt::bytes(used);
    let size = semi(text::LABEL);
    let filled = skin::tank_fill(bar, (0.0, frac)).max.x;
    let inside = filled > bar.min.x + 28.0 + widgets::text_width(ui.ctx(), &says, size.clone());
    if inside {
        skin::tank_text(p, pos2(bar.min.x + 18.0, bar.center().y), Align2::LEFT_CENTER, &says, size);
    } else {
        p.text(pos2(filled + 14.0, bar.center().y), Align2::LEFT_CENTER, &says, size, c.fg);
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_ui(|ui| {
        let title = [&drive.name, &drive.label, &drive.fs].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
        hint(ui, &title, why(drive.engine(s.admin)));
    });
    resp.clicked()
}

/// A row that is no drive: an icon, a name and what it is.
fn slot(ui: &mut Ui, r: Rect, salt: &str, icon: Icon, name: &str, says: &str, solid: bool) -> Response {
    let c = pal();
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click());
    let hover = widgets::hover(ui, &resp, resp.hovered() || resp.has_focus());
    let p = ui.painter();
    skin::slot(p, r, solid, hover);
    icon(p, Rect::from_center_size(pos2(r.min.x + 25.0, r.center().y), vec2(17.0, 17.0)), c.fg);
    let (strong, quiet) = (semi(text::LABEL - 1.0), font(text::LABEL - 1.0));
    let x = r.min.x + 45.0;
    let says_w = widgets::text_width(ui.ctx(), says, quiet.clone());
    let name = widgets::Ruler::new(ui.ctx(), strong.clone()).fit_end(name, r.max.x - x - says_w - 30.0);
    let end = p.text(pos2(x, r.center().y), Align2::LEFT_CENTER, name, strong, c.fg).max.x;
    p.text(pos2(end + 12.0, r.center().y), Align2::LEFT_CENTER, says, quiet, if solid { c.accent } else { c.muted });
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Shape};

    fn drive(name: &str, total: u64, free: u64) -> Drive {
        Drive { path: name.into(), name: name.into(), label: "A label that is rather long".into(), fs: "NTFS".into(), total: total << 30, free: free << 30 }
    }

    fn draw(home: &Home, size: egui::Vec2, click: Option<Pos2>) -> (Option<Action>, Vec<(String, Rect)>) {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let steps = match click {
            None => vec![vec![]],
            Some(at) => vec![vec![], vec![egui::Event::PointerMoved(at)], vec![button(at, true)], vec![button(at, false)]],
        };
        let (mut action, mut texts) = (None, Vec::new());
        for events in steps {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| action = show(ui, home).or(action.take()));
            out.textures_delta.clear();
            texts = out.shapes.iter().filter_map(|s| if let Shape::Text(t) = &s.shape { Some((t.galley.text().to_owned(), t.visual_bounding_rect())) } else { None }).collect();
        }
        (action, texts)
    }

    #[test]
    fn a_small_drive_beside_a_big_one_keeps_its_texts_apart() {
        crate::i18n::set(crate::i18n::Lang::Fr);
        let drives = [drive("C:", 8000, 900), drive("E:", 60, 50)];
        let home = Home { drives: &drives, admin: false, offer_elevate: true, kept: Some(Path::new("E:")) };
        for width in [760.0, 1280.0] {
            let (_, texts) = draw(&home, vec2(width, 760.0), None);
            assert!(texts.iter().any(|t| t.0.contains("50.0") || t.0.contains("50,0")), "{texts:?}");
            for (i, (a, ra)) in texts.iter().enumerate() {
                assert!(ra.max.x <= width && ra.min.x >= 0.0, "{a} leaves the window");
                for (b, rb) in &texts[i + 1..] {
                    let both = ra.intersect(*rb);
                    assert!(both.width() < 1.0 || both.height() < 6.0, "{a:?} runs into {b:?} at {width}: {texts:?}");
                }
            }
        }
    }

    #[test]
    fn three_drives_and_the_folder_row_fit_the_smallest_window() {
        let drives = [drive("C:", 1000, 400), drive("D:", 2000, 60), drive("E:", 500, 170)];
        let height = 480.0 - 44.0;
        for (offer_elevate, what) in [(false, t().pick_folder), (true, t().admin_hint.split(' ').next().unwrap())] {
            let (_, texts) = draw(&Home { drives: &drives, admin: false, offer_elevate, kept: None }, vec2(760.0, height), None);
            let last = texts.iter().rfind(|x| x.0.starts_with(what)).unwrap_or_else(|| panic!("no {what}: {texts:?}")).1;
            assert!(last.max.y < height, "{last:?} is under the edge");
        }
    }

    #[test]
    fn a_click_opens_the_drive_or_the_kept_folder() {
        let drives = [drive("C:", 500, 100)];
        let home = Home { drives: &drives, admin: false, offer_elevate: false, kept: Some(Path::new("/some/folder")) };
        let size = vec2(1000.0, 700.0);
        let (_, texts) = draw(&home, size, None);
        let at = |what: &str| texts.iter().find(|t| t.0 == what).unwrap_or_else(|| panic!("no {what}: {texts:?}")).1.center();
        assert!(matches!(draw(&home, size, Some(at("C:"))).0, Some(Action::Open(p)) if p == Path::new("C:")));
        assert!(matches!(draw(&home, size, Some(at("/some/folder"))).0, Some(Action::Open(p)) if p == Path::new("/some/folder")));
        assert!(matches!(draw(&home, size, Some(at(t().pick_folder))).0, Some(Action::Pick)));
    }
}
