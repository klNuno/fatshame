//! Result: where you are and what it weighs on top, the map of the folder in
//! view with the list beside it, the file types along the bottom.

mod bin;
mod explorer;
mod list;
mod map;
mod strip;

use std::path::Path;
use std::sync::Arc;

use egui::{Align2, CursorIcon, FontId, Id, Popup, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::{Engine, NONE, NodeId, Tree, flags};

use crate::app::Action;
use crate::category::{self, Category, Totals, Weight};
use crate::find::Worker;
use crate::i18n::{counted, files, folders, t};
use crate::job::Loaded;
use crate::theme::{icons, pal, text};
use crate::widgets::{self, Ruler, font, hint, semi};
use crate::{Args, fmt, shell, skin};

use bin::Bin;
use list::{List, Tab};
use map::{MapView, View, below};

/// What the map or the list asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Select(NodeId),
    Zoom(NodeId),
    Reveal(NodeId),
    Copy(NodeId),
    Trash(NodeId),
    /// Keeps one type, or lets all of them back.
    Type(Option<u8>),
}

pub struct ResultView {
    loaded: Arc<Loaded>,
    map: MapView,
    list: List,
    bin: Bin,
    focus: NodeId,
    selected: Option<NodeId>,
    /// The type picked in the strip, and the one its pointer is on.
    cat: Option<u8>,
    hot_cat: Option<u8>,
    /// The row the list's pointer was on last frame: its tile gets a ring.
    hot: Option<NodeId>,
    /// Counts the changes made to the tree.
    version: u32,
    totals: Option<(NodeId, Totals)>,
    /// Sums the types of big folders off the frame.
    sums: Option<Worker<NodeId, Totals>>,
}

/// Folders up to this many nodes get their types summed within the frame.
const SUM_NOW: u32 = 50_000;

pub const MARGIN: f32 = 8.0;
const PATH_H: f32 = 40.0;
const STRIP_H: f32 = 38.0;

impl ResultView {
    pub fn new(loaded: Box<Loaded>) -> ResultView {
        ResultView {
            focus: loaded.scan.tree.root(),
            loaded: Arc::from(loaded),
            map: MapView::default(),
            list: List::default(),
            bin: Bin::Shut,
            selected: None,
            cat: None,
            hot_cat: None,
            hot: None,
            version: 0,
            totals: None,
            sums: None,
        }
    }

    fn tree(&self) -> &Tree {
        &self.loaded.scan.tree
    }

    /// The folder in view, for the capture harness.
    #[cfg_attr(not(feature = "shot"), allow(dead_code))]
    pub fn focus_path(&self) -> std::path::PathBuf {
        self.tree().path(self.focus)
    }

    pub fn root(&self) -> &Path {
        self.tree().root_path()
    }

    /// The names from the scanned folder down to the one in view.
    pub fn trail(&self) -> Vec<String> {
        let tree = self.tree();
        let mut names = Vec::new();
        let mut at = self.focus;
        while at != tree.root() {
            names.push(tree.name(at).to_owned());
            at = tree.node(at).parent;
        }
        names.reverse();
        names
    }

    /// Goes down `trail` as far as its folders are there.
    pub fn follow(&mut self, trail: &[String]) {
        let tree = self.tree();
        let mut at = tree.root();
        for name in trail {
            match tree.children(at).iter().find(|&&k| tree.node(k).is_dir() && tree.name(k) == name) {
                Some(&k) => at = k,
                None => break,
            }
        }
        self.go(at);
    }

    /// Back to the scanned folder itself.
    pub fn home(&mut self) {
        self.go(self.tree().root());
    }

    fn go(&mut self, id: NodeId) {
        // What was selected stays so where it still shows.
        if self.selected.is_some_and(|s| !below(self.tree(), s, id)) {
            self.selected = None;
        }
        self.focus = id;
    }

    /// The hidden capture flags: `--zoom` and `--select` (paths below the
    /// scanned root), `--tab biggest`, `--type`, `--find` and `--trash`.
    pub fn apply_args(&mut self, args: &Args) {
        if let Some(id) = args.zoom.as_deref().and_then(|p| self.at(p)) {
            self.focus = id;
        }
        self.selected = args.select.as_deref().and_then(|p| self.at(p));
        if args.tab.as_deref() == Some("biggest") {
            self.list.tab = Tab::Biggest;
        }
        self.cat = args.kind.filter(|&k| (k as usize) < Category::COUNT);
        self.list.text = args.find.clone().unwrap_or_default();
        if let Some(id) = self.selected.filter(|_| args.trash) {
            self.bin.ask(&self.loaded.scan.tree, id);
        }
    }

    fn at(&self, rel: &str) -> Option<NodeId> {
        let tree = self.tree();
        let mut at = tree.root();
        for part in rel.split(['/', '\\']).filter(|s| !s.is_empty()) {
            at = *tree.children(at).iter().find(|&&k| tree.name(k) == part)?;
        }
        Some(at)
    }

    pub fn show(&mut self, ui: &mut Ui, admin: bool, offer_elevate: bool) -> Option<Action> {
        // A key that shuts a menu does nothing else.
        let menu = Popup::is_any_open(ui.ctx());
        let full = ui.max_rect();
        let full = Rect::from_min_max(full.min + vec2(MARGIN, 0.0), full.max - vec2(MARGIN, MARGIN));
        let row = Rect::from_min_size(full.min, vec2(full.width(), PATH_H));
        let mut action = self.path_row(ui, row, admin, offer_elevate);

        let strip = Rect::from_min_max(pos2(full.min.x, full.max.y - STRIP_H), full.max);
        self.types(ui, strip);

        let body = Rect::from_min_max(pos2(full.min.x, row.max.y), pos2(full.max.x, strip.min.y - MARGIN));
        let list_w = (body.width() * 0.28).clamp(240.0, 336.0).round();
        let list = Rect::from_min_max(pos2(body.max.x - list_w, body.min.y), body.max);
        let map = Rect::from_min_max(body.min, pos2(list.min.x - MARGIN, body.max.y));
        let mut view = View {
            focus: self.focus,
            version: self.version,
            selected: self.selected,
            hot: self.hot,
            only: self.hot_cat.or(self.cat),
        };
        let (map_event, map_hot) = self.map.show(ui, map, &self.loaded.scan.tree, &self.loaded.cats, view);
        view.hot = map_hot;
        let (list_event, list_hot) = self.list.show(ui, list, &self.loaded, view, self.cat);
        // The map drew before the list: one more frame lights the tile of a
        // row newly under the pointer, or puts out the last.
        if list_hot != self.hot {
            ui.ctx().request_repaint();
        }
        self.hot = list_hot;

        let mut event = map_event.or(list_event);
        if self.bin.shut() && !menu && !ui.ctx().egui_wants_keyboard_input() {
            let key = |k| ui.input(|i| i.key_pressed(k));
            // Backspace or the back mouse button: up one level.
            if key(egui::Key::Backspace) || ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Extra1)) {
                self.go_up();
            }
            if key(egui::Key::Escape) && self.cat.is_some() {
                event = Some(Event::Type(None));
            }
            if key(egui::Key::Delete) {
                event = event.or(self.selected.map(Event::Trash));
            }
            if key(egui::Key::F5) {
                action = action.or(Some(Action::Rescan));
            }
        }
        if let Some(event) = event {
            self.act(ui, event);
        }
        if let Some(id) = self.bin.show(ui, &self.loaded.scan.tree) {
            self.removed(id);
        }
        action
    }

    fn act(&mut self, ui: &Ui, event: Event) {
        let tree = &self.loaded.scan.tree;
        match event {
            Event::Select(id) => self.selected = Some(id),
            Event::Zoom(id) => self.go(id),
            Event::Reveal(id) => shell::reveal(&tree.path(id), tree.node(id).is_dir()),
            Event::Copy(id) => shell::copy_path(ui.ctx(), &tree.path(id)),
            Event::Trash(id) => self.bin.ask(tree, id),
            Event::Type(cat) => self.cat = cat,
        }
        ui.ctx().request_repaint();
    }

    fn go_up(&mut self) {
        let parent = self.tree().node(self.focus).parent;
        if parent != NONE {
            self.selected = Some(self.focus);
            self.focus = parent;
        }
    }

    /// `id` left the disk: the tree, the sizes and the map without it.
    fn removed(&mut self, id: NodeId) {
        // The threads share the tree; they end before it changes.
        self.sums = None;
        self.list.quit();
        let parent = self.tree().node(id).parent;
        if self.focus == id || below(self.tree(), self.focus, id) {
            self.focus = parent;
        }
        let Some(loaded) = Arc::get_mut(&mut self.loaded) else { return };
        if loaded.scan.tree.remove(id) {
            category::refresh(&loaded.scan.tree, &mut loaded.cats, parent);
        }
        self.selected = None;
        self.hot = None;
        self.totals = None;
        self.version += 1;
        self.list.refresh();
    }

    /// The types of the folder in view.
    fn types(&mut self, ui: &mut Ui, rect: Rect) {
        let tree = &self.loaded.scan.tree;
        if self.totals.map(|(f, _)| f) != Some(self.focus) {
            let node = tree.node(self.focus);
            let now = if node.files.saturating_add(node.dirs) < SUM_NOW {
                category::totals(tree, &self.loaded.cats, self.focus, &|| false)
            } else {
                // A million nodes take milliseconds to sum: off the frame, so
                // the zoom stays smooth; the last totals show meanwhile.
                let sums = self.sums.get_or_insert_with(|| {
                    let loaded = self.loaded.clone();
                    Worker::new(ui.ctx().clone(), move |&id, stop| category::totals(&loaded.scan.tree, &loaded.cats, id, stop))
                });
                sums.get(&self.focus).copied()
            };
            self.totals = now.map(|t| (self.focus, t)).or(self.totals);
        }
        let stale = self.totals.is_some_and(|(f, _)| f != self.focus);
        let totals = self.totals.map(|(_, t)| t).unwrap_or_default();
        let (clicked, hot) = strip::show(ui, rect, &totals, self.cat, stale);
        if hot != self.hot_cat {
            ui.ctx().request_repaint();
        }
        self.hot_cat = hot;
        if clicked.is_some() {
            self.cat = clicked.filter(|_| clicked != self.cat);
        }
    }

    /// Up, where you are, then what it weighs, what was locked and what to
    /// do about it, and scan again.
    fn path_row(&mut self, ui: &mut Ui, row: Rect, admin: bool, offer_elevate: bool) -> Option<Action> {
        let mut action = None;
        let p = pal();
        let cy = row.center().y;
        let icon = |x: f32| Rect::from_min_size(pos2(x, cy - 16.0), vec2(32.0, 32.0));
        let mut up = ui.new_child(UiBuilder::new().max_rect(row).id_salt("up"));
        if self.focus == self.tree().root() {
            up.disable();
        }
        if widgets::icon_button(&mut up, icon(row.min.x), "up", icons::up, t().up, false).clicked() {
            self.go_up();
        }
        if widgets::icon_button(ui, icon(row.max.x - 32.0), "rescan", icons::refresh, t().rescan, false).clicked() {
            action = Some(Action::Rescan);
        }

        let scan = &self.loaded.scan;
        let node = scan.tree.node(self.focus);
        let size = fmt::bytes(Weight::of(&scan.tree).get(&scan.tree, self.focus));
        let count = t().total_in.replace("{files}", &files(u64::from(node.files)));
        let time = t().scanned.replace("{time}", &fmt::duration(scan.elapsed.max(std::time::Duration::from_millis(10))));
        let (strong, quiet) = (semi(text::BODY), font(text::BODY));
        let ctx = ui.ctx().clone();
        let width = |s: &str, f: &FontId| widgets::text_width(&ctx, s, f.clone());
        let denied = (scan.denied > 0).then(|| counted(t().denied, scan.denied));

        // The most that fits beside a readable path, shorter and shorter.
        let room = row.width() - 64.0 - 170.0;
        let tails = [format!(" {count}, {time}"), format!(" {count}"), String::new()];
        let lock_w = |whole: bool| denied.as_ref().map_or(0.0, |s| 40.0 + if whole { width(s, &font(text::LIST)) } else { width(&fmt::count(scan.denied), &font(text::LIST)) });
        let elevate_w = |whole: bool| match offer_elevate {
            true if whole => widgets::button_width(&ctx, t().restart_admin, true) + 10.0,
            true => 42.0,
            false => 0.0,
        };
        let size_w = width(&size, &strong);
        let total = |(lock, elevate, tail): (bool, bool, usize)| lock_w(lock) + elevate_w(elevate) + size_w + width(&tails[tail], &quiet) + 12.0;
        let steps = [(true, true, 0), (true, false, 0), (false, false, 0), (false, false, 1), (false, false, 2)];
        let fit = steps.into_iter().find(|&s| total(s) <= room).unwrap_or((false, false, 2));

        let mut x = row.max.x - 32.0 - 6.0;
        let tail = &tails[fit.2];
        x -= width(tail, &quiet);
        ui.painter().text(pos2(x, cy), Align2::LEFT_CENTER, tail, quiet, p.muted);
        x -= size_w;
        ui.painter().text(pos2(x, cy), Align2::LEFT_CENTER, &size, strong, p.fg);
        let told = Rect::from_min_max(pos2(x, cy - 12.0), pos2(row.max.x - 38.0, cy + 12.0));
        ui.interact(told, Id::unique("total"), Sense::hover()).on_hover_ui(|ui| {
            let title = format!("{size}, {}, {}", files(u64::from(node.files)), folders(u64::from(node.dirs)));
            let why = match scan.engine {
                Engine::Ntfs | Engine::Mft => t().why_fast,
                _ if !cfg!(windows) => t().why_walk_os,
                _ if admin => t().why_walk_fs,
                _ => t().why_walk_admin,
            };
            hint(ui, &title, &format!("{time}. {why}"));
        });
        x -= 8.0;
        if offer_elevate {
            let w = elevate_w(fit.1) - 8.0;
            x -= w;
            let r = Rect::from_min_size(pos2(x, cy - 16.0), vec2(w, 32.0));
            let clicked = if fit.1 {
                let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt("elevate"));
                widgets::button(&mut child, t().restart_admin, Some(icons::shield), None).on_hover_ui(|ui| hint(ui, "", t().admin_hint)).clicked()
            } else {
                widgets::icon_button(ui, r, "elevate", icons::shield, t().restart_admin, true).clicked()
            };
            if clicked {
                action = Some(Action::Elevate);
            }
            x -= 8.0;
        }
        if let Some(denied) = &denied {
            let say = if fit.0 { denied.clone() } else { fmt::count(scan.denied) };
            let w = lock_w(fit.0) - 8.0;
            x -= w;
            let r = Rect::from_min_size(pos2(x, cy - 12.0), vec2(w, 24.0));
            icons::lock(ui.painter(), Rect::from_center_size(pos2(r.min.x + 10.0, cy), vec2(12.0, 12.0)), p.warning);
            ui.painter().text(pos2(r.min.x + 21.0, cy), Align2::LEFT_CENTER, say, font(text::LIST), p.warning);
            ui.interact(r, Id::unique("denied"), Sense::hover()).on_hover_ui(|ui| hint(ui, denied, t().denied_hint));
            x -= 8.0;
        }
        let crumbs = Rect::from_min_max(pos2(row.min.x + 36.0, row.min.y), pos2(x - 8.0, row.max.y));
        if let Some(id) = self.breadcrumb(ui, crumbs) {
            self.go(id);
        }
        action
    }

    /// The folders down to the one in view; the first ones give way when
    /// there is no room.
    fn breadcrumb(&self, ui: &mut Ui, rect: Rect) -> Option<NodeId> {
        const PAD: f32 = 7.0;
        const ARROW: f32 = 12.0;
        let tree = self.tree();
        let mut chain = vec![self.focus];
        while let Some(parent) = chain.last().map(|&at| tree.node(at).parent).filter(|&at| at != NONE) {
            chain.push(parent);
        }
        let (plain, bold) = (font(text::BODY), semi(text::BODY));
        let (mut r_plain, mut r_bold) = (Ruler::new(ui.ctx(), plain.clone()), Ruler::new(ui.ctx(), bold.clone()));
        // From the folder in view up: how many show.
        let (mut shown, mut used) = (0, 0.0);
        for (k, &id) in chain.iter().enumerate() {
            let name = name_of(tree, id);
            let w = if k == 0 { r_bold.width(&name) } else { r_plain.width(&name) + ARROW } + 2.0 * PAD;
            if k > 0 && used + w > rect.width() {
                break;
            }
            used += w;
            shown += 1;
        }
        let p = ui.painter().with_clip_rect(rect);
        let colors = pal();
        let mut x = rect.min.x;
        let mut clicked = None;
        for k in (0..shown).rev() {
            let (id, last) = (chain[k], k == 0);
            let ruler = if last { &mut r_bold } else { &mut r_plain };
            let name = ruler.fit(&name_of(tree, id), rect.max.x - x - 2.0 * PAD);
            let r = Rect::from_min_size(pos2(x, rect.center().y - 13.0), vec2(ruler.width(&name) + 2.0 * PAD, 26.0));
            let resp = ui.interact(r, ui.scope_id().with(("crumb", k)), if last { Sense::hover() } else { Sense::click() });
            let hover = widgets::hover(ui, &resp, resp.hovered() && !last);
            skin::lit(&p, r, 5.0, hover);
            let color = if last || resp.hovered() { colors.fg } else { colors.muted };
            p.text(pos2(r.min.x + PAD, r.center().y), Align2::LEFT_CENTER, name, if last { bold.clone() } else { plain.clone() }, color);
            x = r.max.x;
            if !last {
                icons::chevron(&p, pos2(x + ARROW * 0.5, r.center().y), 8.0, 0.0, colors.subtle);
                x += ARROW;
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    clicked = Some(id);
                }
            }
        }
        clicked
    }
}

/// What a node is called on screen: the scanned folder by its path.
pub fn name_of(tree: &Tree, id: NodeId) -> String {
    if id != tree.root() {
        return tree.name(id).to_owned();
    }
    let path = tree.root_path().display().to_string();
    // A drive's letter needs no backslash.
    if path.len() == 3 && path.ends_with(":\\") { path[..2].to_owned() } else { path }
}

/// The menu of an item, on the map and in the list; its zoom goes to
/// `zoom_to`.
fn menu(ui: &mut Ui, tree: &Tree, target: NodeId, zoom_to: NodeId, focus: NodeId) -> Option<Event> {
    let mut event = None;
    if tree.node(zoom_to).is_dir() && zoom_to != focus && ui.button(t().zoom_in).clicked() {
        event = Some(Event::Zoom(zoom_to));
    }
    if tree.node(target).flags & flags::SYNTHETIC == 0 {
        if ui.button(t().open_in_files).clicked() {
            event = Some(Event::Reveal(target));
        }
        if ui.button(t().copy_path).clicked() {
            event = Some(Event::Copy(target));
        }
    }
    ui.separator();
    if bin::entry(ui, tree, target) {
        event = Some(Event::Trash(target));
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use fatshame_scan::{Entry, Scan};
    use std::time::Duration;

    /// A whole path on this system: the trash refuses any other.
    const ROOT: &str = if cfg!(windows) { "C:\\scan" } else { "/scan" };

    fn view() -> ResultView {
        let mut tree = Tree::new(ROOT);
        let dir = Entry { flags: flags::DIR, ..Default::default() };
        let file = |size| Entry { size, alloc: size, ..Default::default() };
        let films = tree.push(0, "films", dir);
        let old = tree.push(films, "old", dir);
        tree.push(old, "a.mp4", file(4 << 20));
        tree.push(films, "b.mkv", file(1 << 20));
        tree.push(0, "notes.pdf", file(2 << 20));
        tree.finish();
        let cats = category::categorize(&tree, &|| false).unwrap();
        ResultView::new(Box::new(Loaded { scan: Scan { tree, engine: Engine::Walk, elapsed: Duration::ZERO, denied: 0 }, cats }))
    }

    fn frame(ctx: &egui::Context, v: &mut ResultView, events: Vec<egui::Event>) -> (Option<Action>, Vec<String>) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 700.0))), events, ..Default::default() };
        let mut action = None;
        let mut out = ctx.run_ui(input, |ui| action = v.show(ui, false, false));
        out.textures_delta.clear();
        let texts = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_owned()) } else { None });
        (action, texts.collect())
    }

    #[test]
    fn a_new_scan_opens_the_folder_that_was_in_view() {
        let mut v = view();
        v.focus = v.at("films/old").unwrap();
        assert_eq!(v.trail(), ["films", "old"]);
        let mut next = view();
        next.follow(&v.trail());
        assert_eq!(next.focus_path(), Path::new(ROOT).join("films/old"));
        // Its folder gone, the nearest one still there.
        next.follow(&["films".into(), "gone".into(), "old".into()]);
        assert_eq!(next.focus_path(), Path::new(ROOT).join("films"));
    }

    #[test]
    fn what_left_the_disk_leaves_every_part_of_the_page() {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let mut v = view();
        v.focus = v.at("films/old").unwrap();
        v.list.tab = Tab::Biggest;
        v.cat = Some(Category::Video as u8);
        // The search thread runs and holds the tree too.
        frame(&ctx, &mut v, vec![]);
        let old = v.at("films/old").unwrap();
        v.selected = Some(old);
        v.removed(old);
        assert_eq!((v.trail(), v.selected), (vec!["films".to_owned()], None), "still in a folder that is gone");
        assert_eq!(v.tree().node(0).alloc, 3 << 20);
        v.cat = None;
        v.list.tab = Tab::Folders;
        v.home();
        let (_, texts) = frame(&ctx, &mut v, vec![]);
        assert!(texts.iter().any(|s| s == "3.00 MB"), "{texts:?}");
        assert!(!texts.iter().any(|s| s == "old" || s == "a.mp4"), "{texts:?}");
        // Documents weigh more than the video left: the root's colour too.
        assert_eq!(v.loaded.cats[0], Category::Document as u8);
    }

    #[test]
    fn keys_ask_first_and_the_search_field_keeps_its_own() {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let key = |key| vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }];
        let mut v = view();
        v.selected = v.at("notes.pdf");
        frame(&ctx, &mut v, vec![]);
        assert!(matches!(frame(&ctx, &mut v, key(egui::Key::F5)).0, Some(Action::Rescan)));
        // Typing in the field: Delete and Backspace are the text's.
        v.list.text = "x".into();
        ctx.memory_mut(|m| m.request_focus(list::field()));
        frame(&ctx, &mut v, vec![]);
        frame(&ctx, &mut v, key(egui::Key::Delete));
        assert!(v.bin.shut(), "Delete in the search field asked to move a file");
        ctx.memory_mut(|m| m.surrender_focus(list::field()));
        v.list.text.clear();
        frame(&ctx, &mut v, vec![]);
        frame(&ctx, &mut v, key(egui::Key::Delete));
        assert!(matches!(v.bin, Bin::Ask(id) if Some(id) == v.at("notes.pdf")), "a move without a question");
        frame(&ctx, &mut v, key(egui::Key::Enter));
        assert!(matches!(v.bin, Bin::Ask(_)));
        frame(&ctx, &mut v, key(egui::Key::Escape));
        assert!(v.bin.shut());
        // Escape shuts a menu first, then lets the types back.
        v.cat = Some(0);
        Popup::open_id(&ctx, Id::unique("a menu"));
        frame(&ctx, &mut v, key(egui::Key::Escape));
        assert_eq!(v.cat, Some(0));
        Popup::close_all(&ctx);
        frame(&ctx, &mut v, key(egui::Key::Escape));
        assert_eq!(v.cat, None);
    }
}
