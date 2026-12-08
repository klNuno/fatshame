//! The file types: bytes on disk per extension, with glossy bars.

use egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::ExtStat;

use crate::category::Category;
use crate::fmt;
use crate::gloss;
use crate::i18n::t;
use crate::theme::{CATEGORY, PALETTE as P, text};
use crate::widgets::{self, font, semi};

const ROW_H: f32 = 40.0;
const HEAD_H: f32 = 44.0;

pub fn show(ui: &mut Ui, rect: Rect, exts: &[ExtStat], cats: &[u8], total: u64) {
    let p = ui.painter().clone();
    gloss::glass(&p, rect, widgets::CARD_RADIUS, P.glass, P.glass_edge);
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let w = inner.width();
    let x_files = inner.max.x - 14.0;
    let x_alloc = x_files - 96.0;
    let x_pct = x_alloc - 104.0;
    let x_bar = inner.min.x + (w * 0.34).clamp(170.0, 280.0);
    let bar_w = (x_pct - 64.0 - x_bar).max(30.0);
    let hy = rect.min.y + HEAD_H * 0.5 + 2.0;
    p.text(pos2(inner.min.x + 14.0, hy), Align2::LEFT_CENTER, t().col_ext, semi(text::SMALL + 0.5), P.fg_subtle);
    p.text(pos2(x_pct, hy), Align2::RIGHT_CENTER, t().col_percent, semi(text::SMALL + 0.5), P.fg_subtle);
    p.text(pos2(x_alloc, hy), Align2::RIGHT_CENTER, t().col_alloc, semi(text::SMALL + 0.5), P.fg_subtle);
    p.text(pos2(x_files, hy), Align2::RIGHT_CENTER, t().col_files, semi(text::SMALL + 0.5), P.fg_subtle);

    let body = Rect::from_min_max(pos2(inner.min.x, rect.min.y + HEAD_H), pos2(inner.max.x, rect.max.y - 6.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(body));
    child.set_clip_rect(body);
    child.spacing_mut().item_spacing.y = 0.0;
    let max = exts.first().map(|e| e.alloc).unwrap_or(1).max(1);
    ScrollArea::vertical().id_salt("exts").auto_shrink([false, false]).show_rows(&mut child, ROW_H, exts.len(), |ui, range| {
        for i in range {
            let e = &exts[i];
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(10), P.glass_hover);
            }
            let cat = cats[i] as usize;
            let cy = rect.center().y;
            let color = CATEGORY[cat];
            gloss::dot(p, pos2(rect.min.x + 18.0, cy), 6.5, color);
            let name = if e.ext.is_empty() { t().no_ext.to_owned() } else { format!(".{}", e.ext) };
            let nr = p.text(pos2(rect.min.x + 34.0, cy), Align2::LEFT_CENTER, name, semi(text::BODY), P.fg);
            if nr.max.x + 90.0 < x_bar {
                p.text(pos2(nr.max.x + 10.0, cy), Align2::LEFT_CENTER, t().categories[cat], font(text::SMALL), P.fg_subtle);
            }
            let bar = Rect::from_min_size(pos2(x_bar, cy - 5.0), vec2(bar_w, 10.0));
            widgets::bar(p, bar, e.alloc as f32 / max as f32, color);
            p.text(pos2(x_pct, cy), Align2::RIGHT_CENTER, fmt::percent(e.alloc, total), font(text::SMALL + 0.5), P.fg_muted);
            p.text(pos2(x_alloc, cy), Align2::RIGHT_CENTER, fmt::bytes(e.alloc), semi(text::BODY), P.fg);
            p.text(pos2(x_files, cy), Align2::RIGHT_CENTER, fmt::count(e.files), font(text::BODY - 0.5), P.fg_muted);
        }
    });
}

/// The category of each extension row, computed once.
pub fn categories(exts: &[ExtStat]) -> Vec<u8> {
    exts.iter().map(|e| Category::of_ext(&e.ext) as u8).collect()
}
