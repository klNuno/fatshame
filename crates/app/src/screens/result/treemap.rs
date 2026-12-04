//! The treemap panel: cached layout and mesh, labels, hover, selection,
//! zoom, the category legend.

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use fatshame_scan::{NodeId, Tree};

use super::layout::{self, HEADER_H, Kind, Tile};
use crate::category::{self, Category};
use crate::fmt;
use crate::i18n::t;
use crate::theme::{self, CATEGORY, PALETTE as P, motion, radius, text};
use crate::widgets::{self, font, semi};

#[derive(Default)]
pub struct MapView {
    key: Option<(NodeId, [i32; 4])>,
    tiles: Vec<Tile>,
    mesh: Arc<Mesh>,
    index: HashMap<NodeId, u32>,
    /// When the current focus appeared, for the zoom fade.
    born: f64,
    last_focus: Option<NodeId>,
    legend: Option<(NodeId, [u64; Category::COUNT])>,
    menu_target: Option<NodeId>,
}

pub enum MapEvent {
    Select(NodeId),
    Zoom(NodeId),
    Reveal(NodeId),
    Copy(NodeId),
}

const LEGEND_H: f32 = 44.0;

impl MapView {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        tree: &Tree,
        cats: &[u8],
        focus: NodeId,
        selected: Option<NodeId>,
    ) -> Option<MapEvent> {
        let full = ui.available_rect_before_wrap();
        let map_rect = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - LEGEND_H));
        let legend_rect = Rect::from_min_max(pos2(full.min.x, map_rect.max.y), full.max);
        let resp = ui.allocate_rect(map_rect, Sense::click());
        let now = ui.input(|i| i.time);

        // Layout: only when the focus or the size changes.
        let key = (
            focus,
            [map_rect.min.x as i32, map_rect.min.y as i32, map_rect.width() as i32, map_rect.height() as i32],
        );
        if self.key != Some(key) {
            layout::layout(tree, cats, focus, map_rect, &mut self.tiles);
            self.mesh = Arc::new(build_mesh(&self.tiles));
            self.index.clear();
            self.index.extend(self.tiles.iter().enumerate().filter(|(_, t)| !matches!(t.kind, Kind::Rest(_))).map(|(i, t)| (t.id, i as u32)));
            self.key = Some(key);
            if self.last_focus != Some(focus) {
                self.born = now;
                self.last_focus = Some(focus);
            }
        }

        let painter = ui.painter_at(map_rect);
        painter.rect_filled(map_rect, CornerRadius::same(radius::MD), P.bg);
        painter.add(egui::Shape::Mesh(self.mesh.clone()));

        // Labels: folder titles and names on big blocks.
        for tile in &self.tiles {
            paint_label(&painter, tree, tile);
        }

        let hover_cat = self.legend_hover(ui, legend_rect, tree, cats, focus);
        if let Some(cat) = hover_cat {
            for tile in &self.tiles {
                if matches!(tile.kind, Kind::File | Kind::Folder | Kind::Rest(_)) && tile.cat != cat {
                    painter.rect_filled(tile.rect, 0.0, Color32::from_black_alpha(190));
                }
            }
        }

        // Hover.
        let pointer = resp.hover_pos();
        let hovered = pointer.and_then(|p| self.hit(p));
        if let Some(i) = hovered {
            let tile = self.tiles[i];
            let r = tile.rect.shrink(0.5);
            if matches!(tile.kind, Kind::Frame { .. }) {
                painter.rect_stroke(r, 0.0, Stroke::new(1.5, P.fg_muted), StrokeKind::Inside);
            } else {
                painter.rect_filled(r, 0.0, Color32::from_white_alpha(30));
                painter.rect_stroke(r, 0.0, Stroke::new(1.5, P.fg), StrokeKind::Inside);
            }
        }

        // Selection: the selected node, or its nearest drawn ancestor.
        if let Some(sel) = selected {
            let mut at = sel;
            loop {
                if let Some(&i) = self.index.get(&at) {
                    let r = self.tiles[i as usize].rect;
                    painter.rect_stroke(r, 0.0, Stroke::new(3.0, P.bg), StrokeKind::Inside);
                    painter.rect_stroke(r.shrink(1.0), 0.0, Stroke::new(2.0, P.fg), StrokeKind::Inside);
                    break;
                }
                let parent = tree.node(at).parent;
                if at == focus || parent == fatshame_scan::NONE {
                    break;
                }
                at = parent;
            }
        }

        // The zoom: the new level fades in.
        let fade = ((now - self.born) / motion::PAGE_ENTRANCE as f64).clamp(0.0, 1.0) as f32;
        if fade < 1.0 {
            painter.rect_filled(map_rect, 0.0, widgets::with_alpha(P.bg, 1.0 - fade));
            ui.ctx().request_repaint();
        }

        let mut event = None;
        if let Some(i) = hovered {
            let tile = self.tiles[i];
            if resp.double_clicked() {
                let target = match tile.kind {
                    Kind::Frame { .. } | Kind::Folder => tile.id,
                    Kind::Rest(_) => tile.id,
                    Kind::File => tree.node(tile.id).parent,
                };
                if target != focus {
                    event = Some(MapEvent::Zoom(target));
                }
            } else if resp.clicked() || resp.secondary_clicked() {
                if !matches!(tile.kind, Kind::Rest(_)) {
                    event = Some(MapEvent::Select(tile.id));
                }
                if resp.secondary_clicked() {
                    self.menu_target = Some(tile.id);
                }
            }
            let resp = resp.clone().on_hover_ui_at_pointer(|ui| tooltip(ui, tree, &tile));
            let _ = resp;
        }
        if let Some(target) = self.menu_target {
            resp.context_menu(|ui| {
                if tree.node(target).is_dir() && target != focus && ui.button(t().zoom_in).clicked() {
                    event = Some(MapEvent::Zoom(target));
                }
                if ui.button(t().open_in_files).clicked() {
                    event = Some(MapEvent::Reveal(target));
                }
                if ui.button(t().copy_path).clicked() {
                    event = Some(MapEvent::Copy(target));
                }
            });
        }
        event
    }

    /// The innermost tile under `p`.
    fn hit(&self, p: Pos2) -> Option<usize> {
        self.tiles.iter().rposition(|t| t.rect.contains(p))
    }

    /// Paints the category legend for the focus, returns the hovered category.
    fn legend_hover(&mut self, ui: &mut Ui, rect: Rect, tree: &Tree, cats: &[u8], focus: NodeId) -> Option<u8> {
        if self.legend.map(|(f, _)| f) != Some(focus) {
            self.legend = Some((focus, category::totals(tree, cats, focus)));
        }
        let totals = self.legend.map(|(_, t)| t).unwrap_or_default();
        let sum: u64 = totals.iter().sum::<u64>().max(1);
        let mut order: Vec<usize> = (0..Category::COUNT).filter(|&i| totals[i] > 0).collect();
        order.sort_by(|&a, &b| totals[b].cmp(&totals[a]));
        let p = ui.painter_at(rect);
        let mut x = rect.min.x + 4.0;
        let y = rect.center().y + 2.0;
        let mut hovered = None;
        for i in order {
            let name = t().categories[i];
            let size = fmt::bytes(totals[i]);
            let w1 = widgets::text_width(ui, name, semi(text::SMALL));
            let w2 = widgets::text_width(ui, &size, font(text::SMALL));
            let w = 14.0 + w1.max(w2) + 18.0;
            if x + w > rect.max.x {
                break;
            }
            let item = Rect::from_min_size(pos2(x - 4.0, rect.min.y + 6.0), vec2(w, rect.height() - 8.0));
            let r = ui.interact(item, ui.scope_id().with(("legend", i)), Sense::hover());
            if r.hovered() {
                hovered = Some(i as u8);
                p.rect_filled(item, CornerRadius::same(radius::SM), P.bg_card_hover);
            }
            let _ = r.on_hover_text(fmt::percent(totals[i], sum));
            p.rect_filled(
                Rect::from_center_size(pos2(x + 5.0, y - 7.0), vec2(10.0, 10.0)),
                CornerRadius::same(3),
                CATEGORY[i],
            );
            p.text(pos2(x + 14.0, y - 7.0), Align2::LEFT_CENTER, name, semi(text::SMALL), P.fg_muted);
            p.text(pos2(x + 14.0, y + 8.0), Align2::LEFT_CENTER, size, font(text::SMALL), P.fg_subtle);
            x += w;
        }
        hovered
    }
}

fn tooltip(ui: &mut Ui, tree: &Tree, tile: &Tile) {
    let (path, bytes, count) = match tile.kind {
        Kind::Rest(n) => (t().small_items.replace("{n}", &fmt::count(n as u64)), None, None),
        _ => {
            let n = tree.node(tile.id);
            let files = n.is_dir().then_some(n.files);
            (tree.path(tile.id).display().to_string(), Some((n.alloc, n.size)), files)
        }
    };
    ui.label(egui::RichText::new(path).color(P.fg).size(text::BODY));
    if let Some((alloc, size)) = bytes {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(fmt::bytes(alloc)).font(semi(text::LABEL)).color(P.fg));
            ui.label(egui::RichText::new(t().on_disk).color(P.fg_subtle).size(text::SMALL));
            if size != alloc {
                ui.label(egui::RichText::new(format!("{} {}", fmt::bytes(size), t().col_size.to_lowercase())).color(P.fg_subtle).size(text::SMALL));
            }
        });
    }
    if let Some(files) = count {
        ui.label(egui::RichText::new(format!("{} {}", fmt::count(files as u64), t().files.to_lowercase())).color(P.fg_muted).size(text::SMALL));
    }
}

fn paint_label(p: &egui::Painter, tree: &Tree, tile: &Tile) {
    let r = tile.rect;
    match tile.kind {
        Kind::Frame { header: true } => {
            let strip = Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + HEADER_H));
            let clip = p.with_clip_rect(strip.shrink2(vec2(4.0, 0.0)).intersect(p.clip_rect()));
            let color = if tile.depth == 0 { P.fg } else { P.fg_muted };
            let name_r = clip.text(
                pos2(strip.min.x + 5.0, strip.center().y),
                Align2::LEFT_CENTER,
                tree.name(tile.id),
                semi(text::SMALL),
                color,
            );
            let size = fmt::bytes(tree.node(tile.id).alloc);
            if name_r.max.x + 60.0 < strip.max.x {
                clip.text(pos2(strip.max.x - 5.0, strip.center().y), Align2::RIGHT_CENTER, size, font(text::SMALL - 1.0), P.fg_subtle);
            }
        }
        Kind::File | Kind::Folder if r.width() >= 56.0 && r.height() >= 30.0 => {
            let clip = p.with_clip_rect(r.shrink(3.0).intersect(p.clip_rect()));
            let ink = Color32::from_rgba_unmultiplied(8, 8, 12, 225);
            clip.text(r.min + vec2(6.0, 5.0), Align2::LEFT_TOP, tree.name(tile.id), semi(text::SMALL), ink);
            if r.height() >= 44.0 {
                let size = fmt::bytes(tree.node(tile.id).alloc);
                clip.text(r.min + vec2(6.0, 21.0), Align2::LEFT_TOP, size, font(text::SMALL - 0.5), ink);
            }
        }
        Kind::Rest(n) if r.width() >= 80.0 && r.height() >= 24.0 => {
            let clip = p.with_clip_rect(r.shrink(3.0).intersect(p.clip_rect()));
            let s = t().small_items.replace("{n}", &fmt::count(n as u64));
            clip.text(r.min + vec2(6.0, 5.0), Align2::LEFT_TOP, s, font(text::SMALL - 0.5), P.fg_subtle);
        }
        _ => {}
    }
}

fn build_mesh(tiles: &[Tile]) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(tiles.len() * 5);
    mesh.reserve_triangles(tiles.len() * 4);
    for tile in tiles {
        let r = if tile.rect.width() > 2.5 && tile.rect.height() > 2.5 { tile.rect.shrink(0.5) } else { tile.rect };
        match tile.kind {
            Kind::Frame { .. } => {
                let fill = if tile.depth % 2 == 0 { P.bg_card } else { P.bg_muted };
                mesh.add_colored_rect(r, fill);
            }
            Kind::File | Kind::Folder => cushion(&mut mesh, r, CATEGORY[tile.cat as usize]),
            Kind::Rest(_) => mesh.add_colored_rect(r, P.bg_elevated),
        }
    }
    mesh
}

fn shade(c: Color32, k: f32) -> Color32 {
    let m = |v: u8| (v as f32 * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

/// A tile lit from the top left: a bright point near the centre, darker
/// corners, the way cushion treemaps read depth.
fn cushion(mesh: &mut Mesh, r: Rect, c: Color32) {
    if r.area() < 60.0 {
        mesh.add_colored_rect(r, shade(c, 0.86));
        return;
    }
    let i = mesh.vertices.len() as u32;
    let center = r.min + r.size() * vec2(0.42, 0.36);
    mesh.colored_vertex(center, theme::mix(Color32::WHITE, 0.10, c));
    mesh.colored_vertex(r.left_top(), shade(c, 0.96));
    mesh.colored_vertex(r.right_top(), shade(c, 0.80));
    mesh.colored_vertex(r.right_bottom(), shade(c, 0.62));
    mesh.colored_vertex(r.left_bottom(), shade(c, 0.78));
    for k in 0..4 {
        mesh.add_triangle(i, i + 1 + k, i + 1 + (k + 1) % 4);
    }
}
