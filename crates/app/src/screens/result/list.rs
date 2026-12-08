//! The list beside the bubbles: what the focus folder holds, biggest first,
//! each row with a gauge of its share.

use egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::{NodeId, Tree};

use super::bubbles::{self, MapEvent};
use crate::category::Weight;
use crate::fmt;
use crate::gloss;
use crate::i18n::t;
use crate::theme::{CATEGORY, PALETTE as P, text};
use crate::widgets::{self, font, semi};

const ROW_H: f32 = 46.0;
const HEAD_H: f32 = 44.0;

#[derive(Default)]
pub struct ContentList {
    key: Option<NodeId>,
    rows: Vec<(NodeId, u64)>,
    total: u64,
    menu_target: Option<NodeId>,
}

impl ContentList {
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        tree: &Tree,
        cats: &[u8],
        focus: NodeId,
        selected: Option<NodeId>,
        hot: Option<NodeId>,
    ) -> (Option<MapEvent>, Option<NodeId>) {
        if self.key != Some(focus) {
            let weight = Weight::of(tree);
            self.rows = tree.children(focus).iter().map(|&k| (k, weight.get(tree, k))).collect();
            self.rows.sort_by_key(|k| std::cmp::Reverse(k.1));
            self.total = weight.get(tree, focus);
            self.key = Some(focus);
        }
        let p = ui.painter().clone();
        gloss::glass(&p, rect, widgets::CARD_RADIUS, P.glass, P.glass_edge);
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
        widgets::section(&p, pos2(head.min.x + 16.0, head.center().y + 2.0), t().inside);
        p.text(
            pos2(head.max.x - 16.0, head.center().y + 2.0),
            Align2::RIGHT_CENTER,
            fmt::count(self.rows.len() as u64),
            font(text::SMALL),
            P.fg_subtle,
        );

        let body = Rect::from_min_max(pos2(rect.min.x + 6.0, head.max.y), pos2(rect.max.x - 6.0, rect.max.y - 6.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(body));
        child.set_clip_rect(body);
        child.spacing_mut().item_spacing.y = 2.0;
        let mut event = None;
        let mut hovered = None;
        let max = self.rows.first().map(|r| r.1).unwrap_or(1).max(1);
        ScrollArea::vertical().id_salt(("list", focus)).auto_shrink([false, false]).show_rows(
            &mut child,
            ROW_H,
            self.rows.len(),
            |ui, range| {
                for i in range {
                    let (id, w) = self.rows[i];
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let node = tree.node(id);
                    let cat = cats[id as usize] as usize;
                    let p = ui.painter();
                    let lit = resp.hovered() || hot == Some(id) || selected == Some(id);
                    if lit {
                        p.rect_filled(row, CornerRadius::same(10), P.glass_hover);
                    }
                    let cy = row.center().y - 3.0;
                    gloss::dot(p, pos2(row.min.x + 18.0, cy), 6.5, CATEGORY[cat]);
                    let x = row.min.x + 34.0;
                    let size = fmt::bytes(w);
                    let sw = widgets::text_width(ui, &size, semi(text::BODY)).max(56.0);
                    let name_w = row.max.x - 12.0 - sw - 10.0 - x;
                    let name = widgets::fit(ui, tree.name(id), &semi(text::BODY), name_w);
                    p.text(pos2(x, cy - 8.0), Align2::LEFT_CENTER, name, semi(text::BODY), P.fg);
                    let sub = if node.is_dir() {
                        crate::i18n::files(node.files as u64)
                    } else {
                        t().categories[cat].to_owned()
                    };
                    p.text(pos2(x, cy + 9.0), Align2::LEFT_CENTER, sub, font(text::SMALL), P.fg_subtle);
                    p.text(pos2(row.max.x - 12.0, cy - 8.0), Align2::RIGHT_CENTER, size, semi(text::BODY), P.fg);
                    p.text(
                        pos2(row.max.x - 12.0, cy + 9.0),
                        Align2::RIGHT_CENTER,
                        fmt::percent(w, self.total.max(1)),
                        font(text::SMALL),
                        P.fg_subtle,
                    );
                    // The share of the biggest row, as a slim gauge under the text.
                    let gauge = Rect::from_min_max(pos2(x, row.max.y - 8.0), pos2(row.max.x - 12.0, row.max.y - 5.0));
                    widgets::bar(p, gauge, w as f32 / max as f32, CATEGORY[cat]);
                    if resp.hovered() {
                        hovered = Some(id);
                    }
                    if resp.clicked() {
                        event = Some(if node.is_dir() { MapEvent::Zoom(id) } else { MapEvent::Select(id) });
                    }
                    if resp.secondary_clicked() {
                        self.menu_target = Some(id);
                        event = Some(MapEvent::Select(id));
                    }
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if self.menu_target == Some(id) {
                        resp.context_menu(|ui| {
                            if let Some(e) = bubbles::menu(ui, tree, id, focus) {
                                event = Some(e);
                            }
                        });
                    }
                }
            },
        );
        (event, hovered)
    }
}
