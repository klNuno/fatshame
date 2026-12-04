//! The file types: bytes on disk per extension, with bars.

use egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use fatshame_scan::ExtStat;

use crate::category::Category;
use crate::fmt;
use crate::i18n::t;
use crate::theme::{CATEGORY, PALETTE as P, text};
use crate::widgets::{self, font, semi};

const ROW_H: f32 = 30.0;
const HEAD_H: f32 = 32.0;

pub fn show(ui: &mut Ui, exts: &[ExtStat], cats: &[u8], total: u64) {
    let full = ui.available_rect_before_wrap();
    let head = Rect::from_min_size(full.min, vec2(full.width(), HEAD_H));
    ui.allocate_rect(head, Sense::hover());
    let p = ui.painter().clone();
    p.line_segment([pos2(head.min.x, head.max.y), pos2(head.max.x, head.max.y)], (1.0, P.border));
    let w = full.width();
    let x_files = full.max.x - 10.0;
    let x_alloc = x_files - 90.0;
    let x_pct = x_alloc - 96.0;
    let x_bar = full.min.x + (w * 0.38).clamp(150.0, 260.0);
    let bar_w = (x_pct - 64.0 - x_bar).max(30.0);
    let hy = head.center().y;
    p.text(pos2(full.min.x + 12.0, hy), Align2::LEFT_CENTER, t().col_ext, semi(text::SMALL), P.fg_subtle);
    p.text(pos2(x_pct, hy), Align2::RIGHT_CENTER, t().col_percent, semi(text::SMALL), P.fg_subtle);
    p.text(pos2(x_alloc, hy), Align2::RIGHT_CENTER, t().col_alloc, semi(text::SMALL), P.fg);
    p.text(pos2(x_files, hy), Align2::RIGHT_CENTER, t().col_files, semi(text::SMALL), P.fg_subtle);

    let max = exts.first().map(|e| e.alloc).unwrap_or(1).max(1);
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical().id_salt("exts").auto_shrink([false, false]).show_rows(ui, ROW_H, exts.len(), |ui, range| {
        for i in range {
            let e = &exts[i];
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(4), P.bg_card_hover);
            }
            let cat = cats[i] as usize;
            let cy = rect.center().y;
            let color = CATEGORY[cat];
            p.rect_filled(
                Rect::from_center_size(pos2(rect.min.x + 18.0, cy), vec2(12.0, 12.0)),
                CornerRadius::same(3),
                color,
            );
            let name = if e.ext.is_empty() { t().no_ext.to_owned() } else { format!(".{}", e.ext) };
            let nr = p.text(pos2(rect.min.x + 34.0, cy), Align2::LEFT_CENTER, name, semi(text::BODY), P.fg);
            if nr.max.x + 90.0 < x_bar {
                p.text(pos2(nr.max.x + 10.0, cy), Align2::LEFT_CENTER, t().categories[cat], font(text::SMALL), P.fg_subtle);
            }
            let bar = Rect::from_min_size(pos2(x_bar, cy - 4.0), vec2(bar_w, 8.0));
            widgets::bar(p, bar, e.alloc as f32 / max as f32, color, P.bar_track);
            p.text(pos2(x_pct, cy), Align2::RIGHT_CENTER, fmt::percent(e.alloc, total), font(text::SMALL), P.fg_muted);
            p.text(pos2(x_alloc, cy), Align2::RIGHT_CENTER, fmt::bytes(e.alloc), font(text::BODY - 0.5), P.fg);
            p.text(pos2(x_files, cy), Align2::RIGHT_CENTER, fmt::count(e.files), font(text::BODY - 0.5), P.fg_muted);
        }
    });
    ui.spacing_mut().item_spacing.y = spacing;
}

/// The category of each extension row, computed once.
pub fn categories(exts: &[ExtStat]) -> Vec<u8> {
    exts.iter().map(|e| Category::of_ext(&e.ext) as u8).collect()
}
