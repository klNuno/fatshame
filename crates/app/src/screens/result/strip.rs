//! The types along the bottom: each as wide as its share of the folder in
//! view, all of them named. A click keeps one: its files list, and the rest
//! of the map goes quiet.

use egui::{Align2, Mesh, Rect, Sense, Shape, Ui, pos2, vec2};

use crate::category::{Category, Totals};
use crate::i18n::t;
use crate::theme::{motion, pal, text};
use crate::widgets::{font, hint, semi, text_width};
use crate::{fmt, skin};

/// How wide the parts of `sizes` come out in `room` points, each at least
/// its `min`; all shrink alike where the minimums do not fit.
fn widths(sizes: &[u64], mins: &[f32], room: f32) -> Vec<f32> {
    let need: f32 = mins.iter().sum();
    if need >= room {
        return mins.iter().map(|m| m * room / need).collect();
    }
    // Those whose share is under their minimum take it, the others split
    // what is left.
    let mut fixed = vec![false; sizes.len()];
    loop {
        let left = room - mins.iter().zip(&fixed).filter(|(_, f)| **f).map(|(m, _)| m).sum::<f32>();
        let sum = sizes.iter().zip(&fixed).filter(|(_, f)| !**f).map(|(s, _)| *s as f64).sum::<f64>().max(1.0);
        let share = |i: usize| (sizes[i] as f64 / sum) as f32 * left;
        let Some(small) = (0..sizes.len()).find(|&i| !fixed[i] && share(i) < mins[i]) else {
            return (0..sizes.len()).map(|i| if fixed[i] { mins[i] } else { share(i) }).collect();
        };
        fixed[small] = true;
    }
}

/// Paints the strip: the type clicked, and the one under the pointer.
/// `stale` totals are another folder's: faded, and not to pick from.
pub fn show(ui: &mut Ui, rect: Rect, totals: &Totals, on: Option<u8>, stale: bool) -> (Option<u8>, Option<u8>) {
    const GAP: f32 = 2.0;
    let mut order: Vec<usize> = (0..Category::COUNT).filter(|&i| totals[i] > 0).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(totals[i]));
    if order.is_empty() {
        return (None, None);
    }
    let sum: u64 = totals.iter().sum();
    let label = semi(text::LIST);
    let names: Vec<f32> = order.iter().map(|&i| text_width(ui.ctx(), t().categories[i], label.clone())).collect();
    let mins: Vec<f32> = names.iter().map(|w| w + 14.0).collect();
    let sizes: Vec<u64> = order.iter().map(|&i| totals[i]).collect();
    let widths = widths(&sizes, &mins, rect.width() - GAP * (order.len() - 1) as f32);

    let mut p = ui.painter().clone();
    if stale {
        p.multiply_opacity(0.45);
    }
    let ppp = p.pixels_per_point();
    let snap = |x: f32| (x * ppp).round() / ppp;
    let (mut clicked, mut hovered) = (None, None);
    let mut x = rect.min.x;
    for (k, &i) in order.iter().enumerate() {
        let r = Rect::from_min_max(pos2(snap(x), rect.min.y), pos2(snap(x + widths[k]), rect.max.y));
        x += widths[k] + GAP;
        let resp = ui.interact(r, ui.scope_id().with(("type", i)), Sense::click());
        // egui tracks hover under any sense: stale totals must not light up.
        let hot = !stale && resp.hovered();
        let lit = ui.ctx().animate_bool_with_time(resp.id, hot, motion::HOVER);
        let c = pal().category[i];
        let c = if on.is_some_and(|o| o as usize != i) && !hot { skin::dimmed(c) } else { crate::theme::mix(egui::Color32::WHITE, 0.10 * lit, c) };
        let mut mesh = Mesh::default();
        skin::tile(&mut mesh, r, 4.0, 1.0 / ppp, c);
        p.add(Shape::mesh(mesh));
        if on == Some(i as u8) {
            skin::ring(&p, r, 1.0);
        }
        let name = t().categories[i];
        let size = fmt::bytes(totals[i]);
        let sw = text_width(ui.ctx(), &size, font(text::SMALL));
        let (whole, cy) = (names[k] + 7.0 + sw + 20.0 <= r.width(), r.center().y);
        let tw = if whole { names[k] + 7.0 + sw } else { names[k] };
        // From the left where there is room, centred on a small one.
        let tx = if r.width() > tw + 30.0 { r.min.x + 9.0 } else { (r.center().x - tw * 0.5).max(r.min.x + 2.0) };
        let tp = p.with_clip_rect(r.intersect(p.clip_rect()));
        let put = |x: f32, s: &str, f: egui::FontId, k: f32| {
            let h = ui.ctx().fonts_mut(|fonts| fonts.row_height(&f));
            skin::tile_text(&tp, Align2::LEFT_CENTER.anchor_size(pos2(x, cy), vec2(0.0, h)).min, s, f, k);
        };
        put(tx, name, label.clone(), 1.0);
        if whole {
            put(tx + names[k] + 7.0, &size, font(text::SMALL), skin::quiet());
        }
        if stale {
            continue;
        }
        if hot {
            hovered = Some(i as u8);
        }
        if resp.clicked() {
            clicked = Some(i as u8);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_ui(|ui| hint(ui, name, &format!("{size}, {}", fmt::percent(totals[i], sum))));
    }
    (clicked, hovered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_keeps_room_for_its_name() {
        let mins = [50.0, 70.0, 60.0, 80.0];
        let w = widths(&[1_000_000, 10_000, 10, 1], &mins, 600.0);
        assert!((w.iter().sum::<f32>() - 600.0).abs() < 0.1);
        assert!(w.iter().zip(mins).all(|(w, m)| *w >= m - 0.01), "{w:?}");
        assert!(w[0] > 380.0, "the biggest takes what is left: {w:?}");
        // Bytes decide where all have room.
        let w = widths(&[300, 200, 100], &[10.0; 3], 600.0);
        assert!((w[0] - 300.0).abs() < 0.1 && (w[2] - 100.0).abs() < 0.1, "{w:?}");
        // No room for all: none is left out.
        let w = widths(&[5, 5], &[100.0, 300.0], 200.0);
        assert_eq!(w, [50.0, 150.0]);
    }
}
