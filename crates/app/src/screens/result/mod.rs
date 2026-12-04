//! Result: header, tree table on the left, treemap or file types on the right.

mod extensions;
mod layout;
mod table;
mod treemap;

use egui::{Align2, CornerRadius, Frame, Margin, Panel, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::{Engine, NONE, NodeId};

use crate::app::Action;
use crate::i18n::t;
use crate::job::Loaded;
use crate::theme::{PALETTE as P, icons, motion, radius, space, text};
use crate::widgets::{self, ButtonKind, font, semi};
use crate::{Args, fmt, shell};

use table::{Table, TableEvent};
use treemap::{MapEvent, MapView};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Map,
    Types,
}

pub struct ResultView {
    loaded: Box<Loaded>,
    ext_cats: Vec<u8>,
    table: Table,
    map: MapView,
    selected: Option<NodeId>,
    focus: NodeId,
    tab: Tab,
    born: f64,
}

const HEADER_H: f32 = 72.0;

impl ResultView {
    pub fn new(loaded: Box<Loaded>, now: f64) -> ResultView {
        let tree = &loaded.scan.tree;
        let table = Table::new(tree);
        let ext_cats = extensions::categories(&loaded.exts);
        ResultView {
            table,
            ext_cats,
            map: MapView::default(),
            selected: Some(tree.root()),
            focus: tree.root(),
            tab: Tab::Map,
            born: now,
            loaded,
        }
    }

    /// The hidden capture flags: `--zoom`, `--select` (paths below the
    /// scanned root) and `--tab types`.
    pub fn apply_args(&mut self, args: &Args) {
        if let Some(id) = args.zoom.as_deref().and_then(|p| self.find(p)) {
            self.focus = id;
            self.selected = Some(id);
            self.table.reveal(&self.loaded.scan.tree, id);
        }
        if let Some(id) = args.select.as_deref().and_then(|p| self.find(p)) {
            self.selected = Some(id);
            self.table.reveal(&self.loaded.scan.tree, id);
        }
        if args.tab.as_deref() == Some("types") {
            self.tab = Tab::Types;
        }
    }

    fn find(&self, rel: &str) -> Option<NodeId> {
        let tree = &self.loaded.scan.tree;
        let mut at = tree.root();
        for part in rel.split(['/', '\\']).filter(|s| !s.is_empty()) {
            at = *tree.children(at).iter().find(|&&k| tree.name(k) == part)?;
        }
        Some(at)
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        let full = ui.max_rect();
        let header = Rect::from_min_size(full.min, vec2(full.width(), HEADER_H));
        let mut hui = ui.new_child(UiBuilder::new().max_rect(header));
        if let Some(a) = self.header(&mut hui) {
            action = Some(a);
        }

        let enter = widgets::entrance(ui, self.born, 0.0);
        let body = Rect::from_min_max(pos2(full.min.x, header.max.y), full.max);
        let mut bui = ui.new_child(UiBuilder::new().max_rect(body.translate(vec2(0.0, (1.0 - enter) * 8.0))));
        bui.set_opacity(enter);

        let card = Frame::new()
            .fill(P.bg_card)
            .stroke(Stroke::new(1.0, P.border))
            .corner_radius(CornerRadius::same(radius::LG))
            .inner_margin(Margin::same(8));
        let mut table_event = None;
        let mut map_event = None;
        Panel::left("tree")
            .resizable(true)
            .default_size(body.width() * 0.5)
            .size_range(320.0..=body.width() - 340.0)
            .frame(Frame::new().inner_margin(Margin { left: 16, right: 6, top: 0, bottom: 16 }))
            .show(&mut bui, |ui| {
                card.show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    table_event = self.table.show(ui, &self.loaded.scan.tree, self.selected);
                });
            });
        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin { left: 6, right: 16, top: 0, bottom: 16 }))
            .show(&mut bui, |ui| {
                card.show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    self.tabs(ui);
                    ui.add_space(6.0);
                    let tree = &self.loaded.scan.tree;
                    match self.tab {
                        Tab::Map => {
                            map_event = self.map.show(ui, tree, &self.loaded.cats, self.focus, self.selected);
                        }
                        Tab::Types => {
                            let total = tree.node(tree.root()).alloc;
                            extensions::show(ui, &self.loaded.exts, &self.ext_cats, total);
                        }
                    }
                });
            });

        let tree = &self.loaded.scan.tree;
        match table_event {
            Some(TableEvent::Select(id)) => self.selected = Some(id),
            Some(TableEvent::Zoom(id)) => {
                self.focus = id;
                self.selected = Some(id);
                self.tab = Tab::Map;
            }
            Some(TableEvent::Reveal(id)) => shell::reveal(&tree.path(id), tree.node(id).is_dir()),
            Some(TableEvent::Copy(id)) => ui.ctx().copy_text(tree.path(id).display().to_string()),
            None => {}
        }
        match map_event {
            Some(MapEvent::Select(id)) => {
                self.selected = Some(id);
                self.table.reveal(tree, id);
            }
            Some(MapEvent::Zoom(id)) => {
                self.focus = id;
                self.selected = Some(id);
                self.table.reveal(tree, id);
            }
            Some(MapEvent::Reveal(id)) => shell::reveal(&tree.path(id), tree.node(id).is_dir()),
            Some(MapEvent::Copy(id)) => ui.ctx().copy_text(tree.path(id).display().to_string()),
            None => {}
        }
        // Backspace or the back mouse button: up one level.
        let up = ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.pointer.button_clicked(egui::PointerButton::Extra1));
        if up && !ui.ctx().egui_wants_keyboard_input() {
            let parent = tree.node(self.focus).parent;
            if parent != NONE {
                self.focus = parent;
            }
        }
        action
    }

    fn header(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        let r = ui.max_rect().shrink2(vec2(space::LG, 0.0));
        let cy = r.center().y;
        let scan = &self.loaded.scan;
        let tree = &scan.tree;

        // Back to the drives.
        let mut left = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_max(pos2(r.min.x, cy - 17.0), pos2(r.min.x + 200.0, cy + 17.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let back = widgets::button(&mut left, ButtonKind::Ghost, t().back, Some(icons::back));
        if back.clicked() {
            action = Some(Action::Home);
        }

        // Right side, right to left: rescan, time, engine, denied, total.
        let right_rect = Rect::from_min_max(pos2(r.max.x - 640.0, cy - 17.0), pos2(r.max.x, cy + 17.0));
        let mut right = ui.new_child(UiBuilder::new().max_rect(right_rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if widgets::button(&mut right, ButtonKind::Primary, t().rescan, Some(icons::refresh)).clicked() {
            action = Some(Action::Scan(tree.root_path().to_path_buf()));
        }
        right.add_space(space::SM);
        let time = t().scanned_in.replace("{time}", &fmt::duration(scan.elapsed));
        widgets::chip(&mut right, &time, P.fg_muted, None);
        let (engine, icon): (&str, Option<widgets::Icon>) = match scan.engine {
            Engine::Ntfs | Engine::Mft => (t().engine_fast, Some(icons::bolt)),
            _ => (t().engine_walk, None),
        };
        widgets::chip(&mut right, engine, if icon.is_some() { P.accent } else { P.fg_muted }, icon);
        if scan.denied > 0 {
            widgets::info_dot(&mut right, t().denied_hint);
            widgets::chip(&mut right, &t().denied.replace("{n}", &fmt::count(scan.denied)), P.warning, None);
        }
        right.add_space(space::MD);
        let root = tree.node(tree.root());
        let total = fmt::bytes(root.alloc);
        let tw = widgets::text_width(&right, &total, semi(text::HERO - 4.0));
        let (tr, _) = right.allocate_exact_size(vec2(tw, 40.0), Sense::hover());
        widgets::heavy(right.painter(), pos2(tr.max.x, cy - 6.0), Align2::RIGHT_CENTER, &total, text::HERO - 4.0, P.fg);
        let files = format!("{} {}", fmt::count(root.files as u64), t().files.to_lowercase());
        right.painter().text(pos2(tr.max.x, cy + 16.0), Align2::RIGHT_CENTER, files, font(text::SMALL), P.fg_subtle);
        let right_min = right.min_rect().min.x;

        // The breadcrumb of the treemap's focus, between the two.
        let crumbs_rect = Rect::from_min_max(pos2(back.rect.max.x + space::LG, cy - 16.0), pos2(right_min - space::LG, cy + 16.0));
        if let Some(id) = self.breadcrumb(ui, crumbs_rect) {
            self.focus = id;
            self.selected = Some(id);
            self.tab = Tab::Map;
        }
        action
    }

    fn breadcrumb(&self, ui: &mut Ui, rect: Rect) -> Option<NodeId> {
        if rect.width() < 80.0 {
            return None;
        }
        let tree = &self.loaded.scan.tree;
        let mut chain = vec![self.focus];
        let mut at = self.focus;
        while tree.node(at).parent != NONE {
            at = tree.node(at).parent;
            chain.push(at);
        }
        chain.reverse();
        let p = ui.painter().with_clip_rect(rect);
        p.rect(rect, CornerRadius::same(radius::MD), P.bg_card, Stroke::new(1.0, P.border), StrokeKind::Inside);
        // Fit from the end: the deepest crumbs matter most.
        let f = font(text::BODY);
        let widths: Vec<f32> = chain
            .iter()
            .map(|&id| widgets::text_width(ui, &crumb_name(tree, id), f.clone()) + 16.0 + 18.0)
            .collect();
        let mut start = chain.len();
        let mut used = 12.0;
        while start > 0 && used + widths[start - 1] < rect.width() {
            used += widths[start - 1];
            start -= 1;
        }
        let mut x = rect.min.x + 10.0;
        let mut clicked = None;
        for (k, &id) in chain.iter().enumerate().skip(start.min(chain.len() - 1)) {
            let name = crumb_name(tree, id);
            let w = widths[k] - 18.0;
            let cr = Rect::from_min_size(pos2(x, rect.min.y + 4.0), vec2(w, rect.height() - 8.0));
            let resp = ui.interact(cr, ui.scope_id().with(("crumb", k)), Sense::click());
            let last = k + 1 == chain.len();
            let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && !last, motion::HOVER);
            if hover > 0.0 {
                p.rect_filled(cr, CornerRadius::same(radius::SM), widgets::with_alpha(P.bg_card_hover, hover));
            }
            let color = if last { P.fg } else { P.fg_muted };
            p.text(pos2(cr.min.x + 8.0, cr.center().y), Align2::LEFT_CENTER, name, if last { semi(text::BODY) } else { f.clone() }, color);
            if !last {
                icons::chevron(&p, pos2(cr.max.x + 9.0, cr.center().y), 8.0, 0.0, P.fg_subtle);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    clicked = Some(id);
                }
            }
            x += widths[k];
        }
        clicked
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let p = ui.painter().clone();
        let seg = Rect::from_min_size(row.min, vec2(220.0, 34.0));
        p.rect_filled(seg, CornerRadius::same(radius::MD), P.bg_muted);
        let half = seg.width() / 2.0;
        let target = if self.tab == Tab::Map { 0.0 } else { 1.0 };
        let t_anim = ui.ctx().animate_value_with_time(ui.scope_id().with("tab-pill"), target, motion::HOVER * 1.5);
        let pill = Rect::from_min_size(pos2(seg.min.x + 3.0 + t_anim * half, seg.min.y + 3.0), vec2(half - 6.0, seg.height() - 6.0));
        p.rect_filled(pill, CornerRadius::same(radius::MD - 2), P.bg_elevated);
        for (i, (tab, label)) in [(Tab::Map, t().tab_map), (Tab::Types, t().tab_ext)].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(seg.min.x + i as f32 * half, seg.min.y), vec2(half, seg.height()));
            let resp = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
            let color = if self.tab == tab { P.fg } else if resp.hovered() { P.fg_muted } else { P.fg_subtle };
            p.text(r.center(), Align2::CENTER_CENTER, label, semi(text::BODY), color);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.tab = tab;
            }
        }
        if self.tab == Tab::Map {
            let dot = Rect::from_center_size(pos2(row.max.x - 12.0, row.center().y), vec2(16.0, 16.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(dot));
            widgets::info_dot(&mut child, t().map_hint);
        }
    }
}

fn crumb_name(tree: &fatshame_scan::Tree, id: NodeId) -> String {
    if id == tree.root() { tree.root_path().display().to_string() } else { tree.name(id).to_owned() }
}
