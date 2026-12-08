//! Result: where you are and what it weighs on top, the bubbles of the
//! focus folder with the explorer beside them, the file types along the bottom.

mod bubbles;
mod extensions;
mod explorer;

use std::sync::{Arc, mpsc};

use egui::{Align2, CornerRadius, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::{Engine, NONE, NodeId};

use crate::app::Action;
use crate::category::{self, Category};
use crate::gloss;
use crate::i18n::t;
use crate::job::Loaded;
use crate::theme::{CATEGORY, PALETTE as P, icons, motion, text};
use crate::widgets::{self, ButtonKind, font, semi};
use crate::{Args, fmt, shell};

use bubbles::{MapEvent, MapView, crumb};
use explorer::Explorer;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Bubbles,
    Types,
}

pub struct ResultView {
    loaded: Arc<Loaded>,
    ext_cats: Vec<u8>,
    map: MapView,
    explorer: Explorer,
    selected: Option<NodeId>,
    focus: NodeId,
    tab: Tab,
    born: f64,
    /// The row the explorer's pointer was on last frame: its bubble gets a ring.
    list_hot: Option<NodeId>,
    /// The category the legend's pointer is on: only its bubbles stay lit.
    dim: Option<u8>,
    legend: Option<(NodeId, [u64; Category::COUNT])>,
    /// Sums the legend of big folders off the frame.
    legends: Option<Legends>,
}

const LIST_W: f32 = 330.0;

/// Folders up to this many nodes get their legend within the frame.
const LEGEND_SYNC: u32 = 50_000;

impl ResultView {
    pub fn new(loaded: Box<Loaded>, now: f64) -> ResultView {
        let tree = &loaded.scan.tree;
        let ext_cats = extensions::categories(&loaded.exts);
        ResultView {
            ext_cats,
            map: MapView::default(),
            explorer: Explorer::default(),
            selected: None,
            focus: tree.root(),
            tab: Tab::Bubbles,
            born: now,
            list_hot: None,
            dim: None,
            legend: None,
            legends: None,
            loaded: Arc::from(loaded),
        }
    }

    /// The folder in view, for the capture harness.
    #[cfg_attr(not(feature = "shot"), allow(dead_code))]
    pub fn focus_path(&self) -> std::path::PathBuf {
        self.loaded.scan.tree.path(self.focus)
    }

    pub fn root(&self) -> &std::path::Path {
        self.loaded.scan.tree.root_path()
    }

    /// The hidden capture flags: `--zoom`, `--select` (paths below the
    /// scanned root) and `--tab types`.
    pub fn apply_args(&mut self, args: &Args) {
        if let Some(id) = args.zoom.as_deref().and_then(|p| self.find(p)) {
            self.focus = id;
        }
        if let Some(id) = args.select.as_deref().and_then(|p| self.find(p)) {
            self.selected = Some(id);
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
        let full = ui.max_rect().shrink2(vec2(10.0, 0.0));
        let full = Rect::from_min_max(pos2(full.min.x, full.min.y + 10.0), pos2(full.max.x - 4.0, full.max.y - 10.0));
        let bar = Rect::from_min_size(full.min, vec2(full.width(), 40.0));
        let mut action = self.top_bar(ui, bar);

        let enter = widgets::entrance(ui, self.born, 0.0);
        let summary = Rect::from_min_size(pos2(full.min.x, bar.max.y + 14.0), vec2(full.width(), 52.0));
        self.summary(ui, summary, enter);

        let body = Rect::from_min_max(pos2(full.min.x, summary.max.y + 10.0), full.max);
        let body = body.translate(vec2(0.0, (1.0 - enter) * 10.0));
        let mut bui = ui.new_child(UiBuilder::new().max_rect(body));
        bui.set_opacity(enter);
        let event = match self.tab {
            Tab::Bubbles => self.bubbles_tab(&mut bui, body),
            Tab::Types => {
                let tree = &self.loaded.scan.tree;
                extensions::show(&mut bui, body, &self.loaded.exts, &self.ext_cats, tree.node(tree.root()).alloc);
                None
            }
        };

        let tree = &self.loaded.scan.tree;
        match event {
            Some(MapEvent::Select(id)) => self.selected = Some(id),
            Some(MapEvent::Zoom(id)) => {
                self.focus = id;
                self.selected = None;
            }
            Some(MapEvent::Reveal(id)) => shell::reveal(&tree.path(id), tree.node(id).is_dir()),
            Some(MapEvent::Copy(id)) => shell::copy_path(ui.ctx(), &tree.path(id)),
            None => {}
        }
        // Backspace or the back mouse button: up one level.
        let up = ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.pointer.button_clicked(egui::PointerButton::Extra1));
        if up && !ui.ctx().egui_wants_keyboard_input() {
            self.go_up();
        }
        if action.is_none() && ui.input(|i| i.key_pressed(egui::Key::F5)) {
            action = Some(Action::Scan(self.root().to_path_buf()));
        }
        action
    }

    fn go_up(&mut self) {
        let parent = self.loaded.scan.tree.node(self.focus).parent;
        if parent != NONE {
            self.selected = Some(self.focus);
            self.focus = parent;
        }
    }

    fn bubbles_tab(&mut self, ui: &mut Ui, body: Rect) -> Option<MapEvent> {
        let legend_h = 44.0;
        let main = Rect::from_min_max(body.min, pos2(body.max.x, body.max.y - legend_h - 10.0));
        let legend = Rect::from_min_max(pos2(body.min.x, main.max.y + 10.0), body.max);
        self.dim = self.legend(ui, legend);
        // The explorer sits beside the map, or under it in a narrow window.
        let (map_rect, list_rect) = if main.width() >= 620.0 {
            let w = (main.width() * 0.36).clamp(240.0, LIST_W);
            (Rect::from_min_max(main.min, pos2(main.max.x - w - 12.0, main.max.y)), Rect::from_min_max(pos2(main.max.x - w, main.min.y), main.max))
        } else {
            let h = (main.height() * 0.42).max(150.0);
            (Rect::from_min_max(main.min, pos2(main.max.x, main.max.y - h - 10.0)), Rect::from_min_max(pos2(main.min.x, main.max.y - h), main.max))
        };
        let tree = &self.loaded.scan.tree;
        let cats = &self.loaded.cats;
        let (map_event, map_hot) = self.map.show(ui, map_rect, tree, cats, self.focus, self.selected, self.list_hot, self.dim);
        let (list_event, list_hot) = self.explorer.show(ui, list_rect, tree, cats, self.focus, self.selected, map_hot);
        // The map drew before the explorer: one more frame lights the
        // bubble of a row newly under the pointer, or puts out the last.
        if list_hot != self.list_hot {
            ui.ctx().request_repaint();
        }
        self.list_hot = list_hot;
        map_event.or(list_event)
    }

    /// The category legend for the focus; returns the category hovered.
    fn legend(&mut self, ui: &mut Ui, rect: Rect) -> Option<u8> {
        let tree = &self.loaded.scan.tree;
        if self.legend.map(|(f, _)| f) != Some(self.focus) {
            let node = tree.node(self.focus);
            if node.files + node.dirs < LEGEND_SYNC {
                self.legend = Some((self.focus, category::totals(tree, &self.loaded.cats, self.focus)));
            } else {
                // A million nodes take milliseconds to sum: off the frame, so
                // the zoom stays smooth; the last legend shows meanwhile.
                let (loaded, ctx) = (&self.loaded, ui.ctx());
                let legends = self.legends.get_or_insert_with(|| Legends::new(loaded.clone(), ctx.clone()));
                if let Some(totals) = legends.get(self.focus) {
                    self.legend = Some((self.focus, totals));
                }
            }
        }
        // Another folder's legend, until this one's is summed: shown faded,
        // and not to pick from, as it would light the wrong bubbles.
        let stale = self.legend.is_some_and(|(f, _)| f != self.focus);
        let totals = self.legend.map(|(_, t)| t).unwrap_or_default();
        let sum: u64 = totals.iter().sum::<u64>().max(1);
        let mut order: Vec<usize> = (0..Category::COUNT).filter(|&i| totals[i] > 0).collect();
        order.sort_by(|&a, &b| totals[b].cmp(&totals[a]));
        let mut p = ui.painter().clone();
        if stale {
            p.multiply_opacity(0.45);
        }
        let mut x = rect.min.x;
        let mut hovered = None;
        for i in order {
            let name = t().categories[i];
            let size = fmt::bytes(totals[i]);
            let w1 = widgets::text_width(ui, name, semi(text::SMALL + 0.5));
            let w2 = widgets::text_width(ui, &size, font(text::SMALL + 0.5));
            let w = 38.0 + w1 + 8.0 + w2 + 16.0;
            if x + w > rect.max.x {
                break;
            }
            let item = Rect::from_min_size(pos2(x, rect.min.y), vec2(w, rect.height()));
            let r = ui.interact(item, ui.scope_id().with(("legend", i)), Sense::hover());
            // egui tracks hover under any sense: a stale legend must not light up.
            let hot = !stale && r.hovered();
            let hover = ui.ctx().animate_bool_with_time(r.id, hot, motion::HOVER);
            gloss::glass(
                &p,
                item,
                rect.height() * 0.5,
                widgets::gloss_mix(P.glass, P.glass_lit, hover),
                widgets::gloss_mix(P.glass_edge, P.glass_edge_hover, hover),
            );
            let cy = item.center().y;
            gloss::dot(&p, pos2(item.min.x + 22.0, cy), 9.0, CATEGORY[i]);
            p.text(pos2(item.min.x + 38.0, cy), Align2::LEFT_CENTER, name, semi(text::SMALL + 0.5), P.fg);
            p.text(pos2(item.min.x + 38.0 + w1 + 8.0, cy), Align2::LEFT_CENTER, size, font(text::SMALL + 0.5), P.fg_muted);
            if hot {
                hovered = Some(i as u8);
            }
            if !stale {
                let _ = r.on_hover_text(fmt::percent(totals[i], sum));
            }
            x += w + 8.0;
        }
        hovered
    }

    fn top_bar(&mut self, ui: &mut Ui, bar: Rect) -> Option<Action> {
        let mut action = None;
        let at_root = self.focus == self.loaded.scan.tree.root();

        let up_rect = Rect::from_min_size(bar.min + vec2(0.0, 2.0), vec2(36.0, 36.0));
        let mut up = ui.new_child(UiBuilder::new().max_rect(up_rect));
        if at_root {
            up.disable();
        }
        if widgets::round_button(&mut up, icons::back, t().up).clicked() {
            self.go_up();
        }

        // Right side, right to left: rescan, then the bubbles or types switch.
        let right_rect = Rect::from_min_max(pos2(bar.max.x - 420.0, bar.min.y), bar.max);
        let mut right = ui.new_child(UiBuilder::new().max_rect(right_rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if widgets::button(&mut right, ButtonKind::Primary, t().rescan, Some(icons::refresh)).clicked() {
            action = Some(Action::Scan(self.root().to_path_buf()));
        }
        right.add_space(10.0);
        let (seg, _) = right.allocate_exact_size(vec2(196.0, 36.0), Sense::hover());
        self.tabs(ui, seg);

        let crumbs = Rect::from_min_max(pos2(up_rect.max.x + 10.0, bar.min.y + 2.0), pos2(seg.min.x - 12.0, bar.max.y - 2.0));
        if let Some(id) = self.breadcrumb(ui, crumbs) {
            self.selected = None;
            self.focus = id;
            self.tab = Tab::Bubbles;
        }
        action
    }

    fn summary(&self, ui: &mut Ui, rect: Rect, enter: f32) {
        let scan = &self.loaded.scan;
        let tree = &scan.tree;
        let node = tree.node(self.focus);
        let weight = category::Weight::of(tree).get(tree, self.focus);
        let mut p = ui.painter().clone();
        p.set_opacity(enter);
        let cy = rect.center().y;
        let name = crumb(tree, self.focus);
        let name = widgets::fit(ui, &name, &semi(text::HERO), rect.width() * 0.4);
        let nr = widgets::heavy(&p, pos2(rect.min.x + 4.0, cy), Align2::LEFT_CENTER, &name, text::HERO, P.fg);
        let sr = widgets::heavy(&p, pos2(nr.max.x + 16.0, cy), Align2::LEFT_CENTER, &fmt::bytes(weight), text::HERO, P.accent_light);

        let chips = Rect::from_min_max(pos2(sr.max.x + 20.0, cy - 14.0), pos2(rect.max.x, cy + 14.0));
        let mut row = ui.new_child(UiBuilder::new().max_rect(chips).layout(egui::Layout::left_to_right(egui::Align::Center)));
        row.set_opacity(enter);
        row.spacing_mut().item_spacing.x = 8.0;
        // Most telling first; a chip that does not fit is left out whole,
        // except the locked folders warning, which shrinks to its count.
        let fits = |row: &Ui, s: &str, icon: bool| widgets::chip_width(row, s, icon) + 8.0 <= row.available_width();
        let denied = (scan.denied > 0).then(|| t().denied.replace("{n}", &fmt::count(scan.denied)));
        let short = fmt::count(scan.denied);
        let reserve = if denied.is_some() { widgets::chip_width(&row, &short, true) + 8.0 } else { 0.0 };
        let counts = format!("{}, {}", crate::i18n::files(node.files as u64), crate::i18n::folders(node.dirs as u64));
        if widgets::chip_width(&row, &counts, false) + 8.0 + reserve <= row.available_width() {
            widgets::chip(&mut row, &counts, P.fg_muted, None);
        }
        if let Some(denied) = &denied {
            if widgets::chip_width(&row, denied, true) + 38.0 <= row.available_width() {
                widgets::chip(&mut row, denied, P.warning, Some(icons::lock));
                widgets::info_dot(&mut row, t().denied_hint);
            } else {
                widgets::chip(&mut row, &short, P.warning, Some(icons::lock)).on_hover_text(format!("{denied}\n{}", t().denied_hint));
            }
        }
        let (engine, icon): (&str, Option<widgets::Icon>) = match scan.engine {
            Engine::Ntfs | Engine::Mft => (t().engine_fast, Some(icons::bolt)),
            _ => (t().engine_walk, None),
        };
        if fits(&row, engine, icon.is_some()) {
            widgets::chip(&mut row, engine, if icon.is_some() { P.accent_light } else { P.fg_muted }, icon);
        }
        let time = t().scanned_in.replace("{time}", &fmt::duration(scan.elapsed));
        if fits(&row, &time, false) {
            widgets::chip(&mut row, &time, P.fg_muted, None);
        }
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
        gloss::glass(&p, rect, rect.height() * 0.5, P.glass, P.glass_edge);
        // Fit from the end: the deepest crumbs matter most.
        let f = font(text::BODY);
        let widths: Vec<f32> = chain.iter().map(|&id| widgets::text_width(ui, &crumb(tree, id), f.clone()) + 16.0 + 18.0).collect();
        let mut start = chain.len();
        let mut used = 28.0;
        while start > 0 && used + widths[start - 1] < rect.width() {
            used += widths[start - 1];
            start -= 1;
        }
        let mut x = rect.min.x + 12.0;
        icons::drive(&p, Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0)), P.fg_muted, P.accent_light);
        x += 22.0;
        let mut clicked = None;
        for (k, &id) in chain.iter().enumerate().skip(start.min(chain.len() - 1)) {
            let last = k + 1 == chain.len();
            // Every crumb stays inside the bar: one too long is cut, so it
            // never covers the switch beside it. The last one is where we are.
            let room = rect.max.x - 10.0 - x;
            let cf = if last { semi(text::BODY) } else { f.clone() };
            let name = widgets::fit(ui, &crumb(tree, id), &cf, room - 16.0);
            let w = (widths[k] - 18.0).min(room);
            if w < 24.0 {
                break;
            }
            let cr = Rect::from_min_size(pos2(x, rect.min.y + 5.0), vec2(w, rect.height() - 10.0));
            let resp = ui.interact(cr, ui.scope_id().with(("crumb", k)), if last { Sense::hover() } else { Sense::click() });
            let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && !last, motion::HOVER);
            if hover > 0.0 {
                p.rect_filled(cr, CornerRadius::same(255), widgets::with_alpha(P.glass_lit, hover));
            }
            let color = if last { P.fg } else { P.fg_muted };
            p.text(pos2(cr.min.x + 8.0, cr.center().y), Align2::LEFT_CENTER, name, cf, color);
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

    fn tabs(&mut self, ui: &mut Ui, seg: Rect) {
        let p = ui.painter().clone();
        gloss::glass(&p, seg, seg.height() * 0.5, P.glass, P.glass_edge);
        let half = seg.width() / 2.0;
        let target = if self.tab == Tab::Bubbles { 0.0 } else { 1.0 };
        let k = ui.ctx().animate_value_with_time(ui.scope_id().with("tab-pill"), target, motion::HOVER * 1.5);
        let pill = Rect::from_min_size(pos2(seg.min.x + 3.0 + k * half, seg.min.y + 3.0), vec2(half - 6.0, seg.height() - 6.0));
        widgets::glossy_pill(&p, pill, P.accent_deep, 0.0);
        for (i, (tab, label)) in [(Tab::Bubbles, t().tab_map), (Tab::Types, t().tab_ext)].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(seg.min.x + i as f32 * half, seg.min.y), vec2(half, seg.height()));
            let resp = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
            let color = if self.tab == tab || resp.hovered() { P.fg } else { P.fg_muted };
            p.text(r.center(), Align2::CENTER_CENTER, label, semi(text::BODY), color);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.tab = tab;
            }
        }
    }
}

type Totals = [u64; Category::COUNT];

/// One thread that sums legends, the last folder asked first: zooms in a
/// row queue no work for the folders passed through.
struct Legends {
    ask: mpsc::Sender<NodeId>,
    got: mpsc::Receiver<(NodeId, Totals)>,
    asked: Option<NodeId>,
}

impl Legends {
    fn new(loaded: Arc<Loaded>, ctx: egui::Context) -> Legends {
        let (ask, asks) = mpsc::channel::<NodeId>();
        let (give, got) = mpsc::channel();
        // It ends with the result view, when `ask` drops.
        std::thread::spawn(move || {
            while let Ok(mut id) = asks.recv() {
                while let Ok(later) = asks.try_recv() {
                    id = later;
                }
                if give.send((id, category::totals(&loaded.scan.tree, &loaded.cats, id))).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Legends { ask, got, asked: None }
    }

    /// The totals of `id` once summed; asks for them the first time.
    fn get(&mut self, id: NodeId) -> Option<Totals> {
        if self.asked != Some(id) {
            let _ = self.ask.send(id);
            self.asked = Some(id);
        }
        let totals = self.got.try_iter().filter(|r| r.0 == id).last().map(|r| r.1);
        if totals.is_some() {
            // Asked again if the view comes back here after another folder.
            self.asked = None;
        }
        totals
    }
}
