//! The panel beside the map: a search field, then the folders to open, the
//! biggest files of the folder in view, the files of one type, or what the
//! search found.

use std::sync::Arc;

use egui::{Align2, CursorIcon, Frame, Id, Key, Modifiers, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2};
use fatshame_scan::{NodeId, Tree};

use super::Event;
use super::explorer::{Explorer, ground};
use super::map::View;
use crate::find::{self, Found, Query, Worker};
use crate::i18n::{counted, files, t};
use crate::job::Loaded;
use crate::theme::{icons, og, pal, text};
use crate::widgets::{self, Ruler, font, semi, swatch};
use crate::{fmt, skin};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Folders,
    Biggest,
}

#[derive(Default)]
pub struct List {
    pub tab: Tab,
    pub text: String,
    /// The one extension listed, of the type picked.
    ext: Option<(u8, String)>,
    /// Every extension of the type shows, not one line of them.
    all_exts: bool,
    explorer: Explorer,
    finder: Option<Worker<Query, Found>>,
    /// What the flat list last showed: another query starts at its top.
    shown: Option<Query>,
    menu_target: Option<NodeId>,
    /// The search field had the focus last frame.
    typing: bool,
}

const ROW_H: f32 = 40.0;
const CHIP_H: f32 = 22.0;

/// The id of the search field.
pub fn field() -> Id {
    Id::unique("search")
}

impl List {
    /// Ends the search thread, which shares the tree.
    pub fn quit(&mut self) {
        self.finder = None;
        self.shown = None;
    }

    /// The tree changed.
    pub fn refresh(&mut self) {
        self.explorer.refresh();
        self.menu_target = None;
    }

    /// Paints the panel: what was asked, and the node under the pointer.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, loaded: &Arc<Loaded>, v: View, cat: Option<u8>) -> (Option<Event>, Option<NodeId>) {
        let tree = &loaded.scan.tree;
        let p = pal();
        skin::panel(ui.painter(), rect, p.panel);
        let inner = rect.shrink2(vec2(8.0, 0.0));
        let field = Rect::from_min_size(inner.min + vec2(0.0, 8.0), vec2(inner.width(), 30.0));
        self.search(ui, field, tree, v.focus);

        let mut event = None;
        let mut y = field.max.y + 6.0;
        let text = self.text.trim().to_lowercase();
        if cat.is_none() || self.ext.as_ref().is_some_and(|(c, _)| Some(*c) != cat) {
            self.ext = None;
            self.all_exts = false;
        }
        let line = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), 28.0));
        y = line.max.y + 4.0;
        if cat.is_none() && text.is_empty() {
            self.tabs(ui, line);
            if self.tab == Tab::Folders {
                let body = head(ui, rect, y);
                return self.explorer.show(ui, body, tree, &loaded.cats, v);
            }
        }

        // A flat list, from the search thread.
        let q = Query { focus: v.focus, text, cat, ext: self.ext.as_ref().map(|e| e.1.clone()) };
        let finder = self.finder.get_or_insert_with(|| {
            let loaded = loaded.clone();
            Worker::new(ui.ctx().clone(), move |q, stop| find::find(&loaded.scan.tree, &loaded.cats, q, stop))
        });
        let ready = finder.get(&q).is_some();
        let found = finder.last();
        if cat.is_some() || !q.text.is_empty() {
            let mut x = line.min.x;
            if let Some(c) = cat {
                let chip = Chip { name: t().categories[c as usize], swatch: Some(p.category[c as usize]), cross: true, on: true };
                let r = Rect::from_min_size(pos2(x, line.center().y - 13.0), vec2(chip.width(ui), 26.0));
                if chip.show(ui, r, "type").on_hover_text(t().all_types).clicked() {
                    event = Some(Event::Type(None));
                }
                x = r.max.x + 8.0;
            }
            let say = match found.filter(|_| ready) {
                None => t().searching.to_owned(),
                Some(f) if q.text.is_empty() => format!("{}, {}", files(f.count), fmt::bytes(f.bytes)),
                Some(f) => results(f.count),
            };
            let f = font(text::LIST);
            let say = widgets::fit(ui, &say, &f, line.max.x - x);
            ui.painter().text(pos2(x.max(line.min.x + 4.0), line.center().y), Align2::LEFT_CENTER, say, f, p.muted);
        }
        if let Some(c) = cat {
            y = extensions(ui, inner, y, c, found, &mut self.ext, &mut self.all_exts);
        }
        let body = head(ui, rect, y);
        let fresh = ready && self.shown.as_ref() != Some(&q);
        let (asked, hot) = match found {
            Some(found) => flat(ui, body, loaded, v, found, &q, ready, fresh, &mut self.menu_target),
            None => (None, None),
        };
        if fresh {
            self.shown = Some(q);
        }
        (event.or(asked), hot)
    }

    fn search(&mut self, ui: &mut Ui, r: Rect, tree: &Tree, focus: NodeId) {
        let p = pal();
        let id = field();
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        // Esc empties the field; egui took the focus away before this runs.
        let typing = std::mem::replace(&mut self.typing, focused);
        if !self.text.is_empty() && (focused || typing) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.text.clear();
        }
        let ground = if og() { egui::Color32::from_white_alpha(190) } else { p.card };
        ui.painter().rect_filled(r, p.radius, ground);
        let line = if focused { p.accent } else if og() { skin::alpha(p.popup_line, 0.9) } else { p.line };
        ui.painter().rect_stroke(r, p.radius, Stroke::new(1.0, line), StrokeKind::Inside);
        icons::search(ui.painter(), Rect::from_center_size(pos2(r.min.x + 16.0, r.center().y), vec2(15.0, 15.0)), p.subtle);
        let clear = Rect::from_center_size(pos2(r.max.x - 15.0, r.center().y), vec2(22.0, 22.0));
        let body = Rect::from_min_max(pos2(r.min.x + 30.0, r.min.y), pos2(clear.min.x - 2.0, r.max.y));
        let name = super::name_of(tree, focus);
        let hint = widgets::fit(ui, &t().search.replace("{name}", &name), &font(text::BODY), body.width() - 6.0);
        let edit = TextEdit::singleline(&mut self.text)
            .id(id)
            .font(font(text::BODY))
            .text_color(p.fg)
            .hint_text(egui::RichText::new(hint).font(font(text::BODY)).color(p.subtle))
            .frame(Frame::NONE)
            .margin(egui::Margin::ZERO)
            .min_size(body.size())
            .align(Align2::LEFT_CENTER)
            .desired_width(body.width());
        ui.put(body, edit);
        if !self.text.is_empty() && widgets::icon_button(ui, clear, "clear", icons::close, "", false).clicked() {
            self.text.clear();
        }
    }

    fn tabs(&mut self, ui: &mut Ui, line: Rect) {
        let p = pal();
        let mut x = line.min.x;
        for (tab, name) in [(Tab::Folders, t().tab_folders), (Tab::Biggest, t().tab_biggest)] {
            let f = semi(text::LIST);
            let r = Rect::from_min_size(pos2(x, line.min.y), vec2(widgets::text_width(ui.ctx(), name, f.clone()) + 20.0, line.height()));
            let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
            let on = self.tab == tab;
            let k = widgets::hover(ui, &resp, resp.hovered() || on);
            skin::lit(ui.painter(), r, p.radius, if on { 1.0 } else { k * 0.6 });
            ui.painter().text(r.center(), Align2::CENTER_CENTER, name, f, if on || resp.hovered() { p.fg } else { p.muted });
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.tab = tab;
            }
            x = r.max.x + 4.0;
        }
    }
}

fn results(n: u64) -> String {
    match n {
        0 => t().found_none.to_owned(),
        n => counted(t().found, n),
    }
}

/// The names of the columns, from `y` down; returns the room under them.
fn head(ui: &Ui, rect: Rect, y: f32) -> Rect {
    let (p, t_) = (ui.painter(), pal());
    let cy = y + 11.0;
    p.text(pos2(rect.min.x + 10.0, cy), Align2::LEFT_CENTER, t().name, font(text::SMALL), t_.subtle);
    p.text(pos2(rect.max.x - 10.0, cy), Align2::RIGHT_CENTER, t().size, font(text::SMALL), t_.subtle);
    let line = y + 23.0;
    p.hline(rect.x_range(), line, Stroke::new(1.0, t_.line));
    Rect::from_min_max(pos2(rect.min.x, line + 1.0), pos2(rect.max.x, rect.max.y - 4.0))
}

/// A small button: a type or an extension.
struct Chip<'a> {
    name: &'a str,
    swatch: Option<egui::Color32>,
    cross: bool,
    on: bool,
}

impl Chip<'_> {
    fn width(&self, ui: &Ui) -> f32 {
        let marks = if self.swatch.is_some() { 14.0 } else { 0.0 } + if self.cross { 16.0 } else { 0.0 };
        widgets::text_width(ui.ctx(), self.name, semi(text::SMALL)) + 16.0 + marks
    }

    fn show(&self, ui: &Ui, r: Rect, salt: &str) -> egui::Response {
        let p = pal();
        let resp = ui.interact(r, ui.scope_id().with(("chip", salt)), Sense::click());
        let k = widgets::hover(ui, &resp, resp.hovered());
        if self.on {
            skin::lit(ui.painter(), r, p.radius, 1.0);
        } else {
            let line = if og() { p.popup_line } else { p.line };
            ui.painter().rect_stroke(r, p.radius, Stroke::new(1.0, line), StrokeKind::Inside);
            skin::lit(ui.painter(), r, p.radius, k * 0.7);
        }
        let mut x = r.min.x + 8.0;
        if let Some(c) = self.swatch {
            swatch(ui.painter(), pos2(x + 4.5, r.center().y), 9.0, c);
            x += 14.0;
        }
        ui.painter().text(pos2(x, r.center().y), Align2::LEFT_CENTER, self.name, semi(text::SMALL), if self.on || resp.hovered() { p.fg } else { p.muted });
        if self.cross {
            icons::close(ui.painter(), Rect::from_center_size(pos2(r.max.x - 12.0, r.center().y), vec2(13.0, 13.0)), p.muted);
        }
        resp.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// The extensions of a type, biggest first: one line, all of them once
/// asked. Returns where they end.
fn extensions(ui: &Ui, inner: Rect, y: f32, cat: u8, found: Option<&Found>, on: &mut Option<(u8, String)>, all: &mut bool) -> f32 {
    let Some(found) = found.filter(|f| f.exts.len() > 1) else { return y };
    let (mut x, mut y) = (inner.min.x, y);
    let mut lines = 1;
    for (i, sum) in found.exts.iter().enumerate() {
        let name = if sum.ext.is_empty() { t().no_ext.to_owned() } else { format!(".{}", sum.ext) };
        let picked = on.as_ref().is_some_and(|(_, e)| *e == sum.ext);
        let chip = Chip { name: &name, swatch: None, cross: false, on: picked };
        let w = chip.width(ui).min(inner.width());
        let left = found.exts.len() - i;
        let more = format!("+{left}");
        let more = Chip { name: &more, swatch: None, cross: false, on: false };
        let more_w = more.width(ui);
        // On one line, the last chip leaves room for the count of the rest.
        let room = if *all || left == 1 { inner.max.x } else { inner.max.x - more_w - 4.0 };
        if x + w > room {
            // Eight lines of them, at most.
            if !*all || lines == 8 {
                let r = Rect::from_min_size(pos2(x, y), vec2(more_w, CHIP_H));
                if !*all && more.show(ui, r, "more").clicked() {
                    *all = true;
                }
                break;
            }
            lines += 1;
            (x, y) = (inner.min.x, y + CHIP_H + 4.0);
        }
        let r = Rect::from_min_size(pos2(x, y), vec2(w, CHIP_H));
        let tip = format!("{}, {}", fmt::bytes(sum.bytes), files(sum.files));
        if chip.show(ui, r, &name).on_hover_text(tip).clicked() {
            *on = (!picked).then(|| (cat, sum.ext.clone()));
        }
        x += w + 4.0;
    }
    y + CHIP_H + 4.0
}

/// The items found, each with the folder holding it.
#[allow(clippy::too_many_arguments)]
fn flat(
    ui: &mut Ui,
    body: Rect,
    loaded: &Loaded,
    v: View,
    found: &Found,
    q: &Query,
    ready: bool,
    fresh: bool,
    menu_target: &mut Option<NodeId>,
) -> (Option<Event>, Option<NodeId>) {
    let (tree, p) = (&loaded.scan.tree, pal());
    let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt("flat"));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 0.0;
    if !ready {
        child.multiply_opacity(0.5);
    }
    let mut area = ScrollArea::vertical().id_salt("found").auto_shrink([false, false]);
    if fresh {
        area = area.vertical_scroll_offset(0.0);
    }
    let (mut event, mut hovered) = (None, None);
    let mut names = Ruler::new(ui.ctx(), font(text::BODY - 0.5));
    let mut paths = Ruler::new(ui.ctx(), font(text::SMALL - 0.5));
    let cut = found.count > found.top.len() as u64;
    area.show_rows(&mut child, ROW_H, found.top.len() + usize::from(cut), |ui, range| {
        for i in range {
            let (rr, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
            let cy = rr.center().y;
            let Some(&(id, w)) = found.top.get(i) else {
                let of = if q.text.is_empty() { files(found.count) } else { results(found.count) };
                let s = t().top_of.replace("{n}", &fmt::count(found.top.len() as u64)).replace("{files}", &of);
                ui.painter().text(pos2(rr.min.x + 10.0, cy), Align2::LEFT_CENTER, s, font(text::SMALL), p.subtle);
                continue;
            };
            let node = tree.node(id);
            ground(ui, rr, false, v.selected == Some(id) || resp.hovered() || v.hot == Some(id));
            let mark = pos2(rr.min.x + 14.5, cy - 8.0);
            if node.is_dir() {
                icons::folder(ui.painter(), Rect::from_center_size(mark, vec2(12.0, 12.0)), p.muted);
            } else {
                swatch(ui.painter(), mark, 9.0, p.category[loaded.cats[id as usize] as usize]);
            }
            let x = rr.min.x + 26.0;
            let size = fmt::bytes(w);
            let sw = widgets::text_width(ui.ctx(), &size, font(text::LIST));
            let painter = ui.painter();
            painter.text(pos2(rr.max.x - 10.0, cy - 8.0), Align2::RIGHT_CENTER, size, font(text::LIST), p.muted);
            let name = names.fit(tree.name(id), rr.max.x - 18.0 - sw - x);
            painter.text(pos2(x, cy - 8.0), Align2::LEFT_CENTER, name, font(text::BODY - 0.5), p.fg);
            let folder = paths.fit_end(&folder_of(tree, id), rr.max.x - 10.0 - x);
            painter.text(pos2(x, cy + 9.0), Align2::LEFT_CENTER, folder, font(text::SMALL - 0.5), p.subtle);
            if resp.hovered() {
                hovered = Some(id);
            }
            if resp.double_clicked() {
                event = Some(Event::Zoom(if node.is_dir() { id } else { node.parent }));
            } else if resp.clicked() || resp.secondary_clicked() {
                event = Some(Event::Select(id));
            }
            if resp.secondary_clicked() {
                *menu_target = Some(id);
            }
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            if *menu_target == Some(id) {
                resp.context_menu(|ui| {
                    if let Some(e) = super::menu(ui, tree, id, if node.is_dir() { id } else { node.parent }, v.focus) {
                        event = Some(e);
                    }
                });
            }
        }
    });
    (event, hovered)
}

/// The folder holding `id`, from the scanned one down.
fn folder_of(tree: &Tree, id: NodeId) -> String {
    let parent = tree.node(id).parent;
    if parent == tree.root() || parent == fatshame_scan::NONE {
        return tree.root_path().display().to_string();
    }
    let path = tree.path(parent);
    path.strip_prefix(tree.root_path()).unwrap_or(&path).display().to_string()
}
