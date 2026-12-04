//! The tree table: virtualized rows, expand and collapse, sortable columns.

use egui::{Align2, CornerRadius, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use fatshame_scan::{NodeId, Tree, flags};

use crate::fmt;
use crate::i18n::t;
use crate::theme::{PALETTE as P, icons, text};
use crate::widgets::{self, font, semi};

pub const ROW_H: f32 = 26.0;
const HEAD_H: f32 = 32.0;
const INDENT: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Alloc,
    Files,
    Modified,
}

#[derive(Clone, Copy)]
pub struct Row {
    pub id: NodeId,
    pub depth: u16,
}

pub struct Table {
    /// One bit per node: expanded.
    open: Vec<u64>,
    pub rows: Vec<Row>,
    pub sort: SortKey,
    pub desc: bool,
    scroll_to: Option<usize>,
    view_h: f32,
    offset: f32,
    menu_target: Option<NodeId>,
    scratch: Vec<NodeId>,
}

pub enum TableEvent {
    Select(NodeId),
    Zoom(NodeId),
    Reveal(NodeId),
    Copy(NodeId),
}

struct Cols {
    name: (f32, f32),
    share: Option<(f32, f32)>,
    size: Option<(f32, f32)>,
    alloc: (f32, f32),
    files: Option<(f32, f32)>,
    modified: Option<(f32, f32)>,
}

impl Cols {
    fn new(r: Rect) -> Cols {
        let w = r.width();
        let mut x = r.max.x - 6.0;
        let mut take = |width: f32, show: bool| {
            if !show {
                return None;
            }
            x -= width;
            Some((x, x + width))
        };
        let modified = take(92.0, w > 760.0);
        let files = take(80.0, w > 640.0);
        let size = take(80.0, w > 560.0);
        let alloc = take(86.0, true).unwrap_or_default();
        let share = take(118.0, w > 420.0);
        Cols { name: (r.min.x, x - 8.0), share, size, alloc, files, modified }
    }
}

impl Table {
    pub fn new(tree: &Tree) -> Table {
        let mut table = Table {
            open: vec![0; tree.len().div_ceil(64)],
            rows: Vec::new(),
            sort: SortKey::Alloc,
            desc: true,
            scroll_to: None,
            view_h: 400.0,
            offset: 0.0,
            menu_target: None,
            scratch: Vec::new(),
        };
        table.set_open(tree.root(), true);
        table.rebuild(tree);
        table
    }

    pub fn is_open(&self, id: NodeId) -> bool {
        self.open[id as usize / 64] & (1 << (id % 64)) != 0
    }

    fn set_open(&mut self, id: NodeId, open: bool) {
        let (w, b) = (id as usize / 64, 1u64 << (id % 64));
        if open { self.open[w] |= b } else { self.open[w] &= !b }
    }

    pub fn toggle(&mut self, tree: &Tree, id: NodeId) {
        let open = !self.is_open(id);
        self.set_open(id, open);
        self.rebuild(tree);
    }

    /// Opens every ancestor of `id` and scrolls its row into view.
    pub fn reveal(&mut self, tree: &Tree, id: NodeId) {
        let mut at = tree.node(id).parent;
        let mut changed = false;
        while at != fatshame_scan::NONE {
            if !self.is_open(at) {
                self.set_open(at, true);
                changed = true;
            }
            at = tree.node(at).parent;
        }
        if changed {
            self.rebuild(tree);
        }
        self.scroll_to = self.rows.iter().position(|r| r.id == id);
    }

    /// The flat list of visible rows, depth first.
    pub fn rebuild(&mut self, tree: &Tree) {
        self.rows.clear();
        let mut stack: Vec<(NodeId, u16)> = vec![(tree.root(), 0)];
        while let Some((id, depth)) = stack.pop() {
            self.rows.push(Row { id, depth });
            if !self.is_open(id) {
                continue;
            }
            let kids = tree.children(id);
            if self.sort == SortKey::Alloc && self.desc {
                stack.extend(kids.iter().rev().map(|&k| (k, depth + 1)));
            } else {
                self.scratch.clear();
                self.scratch.extend_from_slice(kids);
                sort(tree, &mut self.scratch, self.sort, self.desc);
                stack.extend(self.scratch.iter().rev().map(|&k| (k, depth + 1)));
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, tree: &Tree, selected: Option<NodeId>) -> Option<TableEvent> {
        let full = ui.available_rect_before_wrap();
        let cols = Cols::new(full);
        let mut event = None;

        // Header.
        let head = Rect::from_min_size(full.min, vec2(full.width(), HEAD_H));
        ui.allocate_rect(head, Sense::hover());
        let p = ui.painter().clone();
        p.line_segment([pos2(head.min.x, head.max.y), pos2(head.max.x, head.max.y)], (1.0, P.border));
        let mut header = |ui: &mut Ui, span: (f32, f32), label: &str, key: SortKey, right: bool| {
            let r = Rect::from_x_y_ranges(span.0..=span.1, head.y_range());
            let resp = ui.interact(r, ui.scope_id().with(("sort", label)), Sense::click());
            let active = self.sort == key;
            let color = if active { P.fg } else if resp.hovered() { P.fg_muted } else { P.fg_subtle };
            let (pos, align) = if right { (pos2(r.max.x - 4.0, r.center().y), Align2::RIGHT_CENTER) } else { (pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER) };
            let tr = p.text(pos, align, label, semi(text::SMALL), color);
            if active {
                let x = if right { tr.min.x - 9.0 } else { tr.max.x + 9.0 };
                let open = if self.desc { 1.0 } else { -1.0 };
                icons::chevron(&p, pos2(x, r.center().y), 7.0, open, P.fg_muted);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if active {
                    self.desc = !self.desc;
                } else {
                    self.sort = key;
                    self.desc = key != SortKey::Name;
                }
                return true;
            }
            false
        };
        let mut resort = header(ui, cols.name, t().col_name, SortKey::Name, false);
        if let Some(c) = cols.share {
            resort |= header(ui, c, t().col_percent, SortKey::Alloc, true);
        }
        if let Some(c) = cols.size {
            resort |= header(ui, c, t().col_size, SortKey::Size, true);
        }
        resort |= header(ui, cols.alloc, t().col_alloc, SortKey::Alloc, true);
        if let Some(c) = cols.files {
            resort |= header(ui, c, t().col_files, SortKey::Files, true);
        }
        if let Some(c) = cols.modified {
            resort |= header(ui, c, t().col_modified, SortKey::Modified, true);
        }
        if resort {
            self.rebuild(tree);
        }

        // Rows.
        let body_h = full.height() - HEAD_H;
        self.view_h = body_h;
        let mut area = ScrollArea::vertical().id_salt("tree").auto_shrink([false, false]).max_height(body_h);
        if let Some(i) = self.scroll_to.take() {
            area = area.vertical_scroll_offset((i as f32 * ROW_H - body_h * 0.4).max(0.0));
        }
        let spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut toggle = None;
        let out = area.show_rows(ui, ROW_H, self.rows.len(), |ui, range| {
            let root_metric = tree.node(tree.root()).alloc.max(1);
            for i in range {
                let row = self.rows[i];
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let node = tree.node(row.id);
                let is_sel = selected == Some(row.id);
                let p = ui.painter();
                if is_sel {
                    p.rect_filled(rect, CornerRadius::same(4), P.selection);
                } else if resp.hovered() {
                    p.rect_filled(rect, CornerRadius::same(4), P.bg_card_hover);
                }
                let cy = rect.center().y;
                let x0 = cols.name.0 + 6.0 + row.depth as f32 * INDENT;
                // Chevron.
                if node.is_dir() && !tree.children(row.id).is_empty() {
                    let chev = Rect::from_center_size(pos2(x0 + 7.0, cy), vec2(16.0, ROW_H));
                    let open = ui.ctx().animate_bool_with_time(ui.scope_id().with(("open", row.id)), self.is_open(row.id), 0.12);
                    let c_resp = ui.interact(chev, ui.scope_id().with(("chev", row.id)), Sense::click());
                    let color = if c_resp.hovered() { P.fg } else { P.fg_subtle };
                    icons::chevron(p, chev.center(), 9.0, open, color);
                    if c_resp.clicked() {
                        toggle = Some(row.id);
                    }
                }
                let icon_r = Rect::from_center_size(pos2(x0 + 24.0, cy), vec2(15.0, 15.0));
                if node.is_dir() {
                    icons::folder(p, icon_r, P.folder);
                } else {
                    icons::file(p, icon_r, P.fg_subtle);
                }
                let name_color = if node.flags & (flags::DENIED | flags::SYNTHETIC) != 0 { P.fg_subtle } else { P.fg };
                let name_clip = Rect::from_x_y_ranges(x0 + 36.0..=cols.name.1, rect.y_range());
                let name = if row.depth == 0 { tree.root_path().display().to_string() } else { tree.name(row.id).to_owned() };
                p.with_clip_rect(name_clip.intersect(p.clip_rect())).text(
                    pos2(x0 + 36.0, cy),
                    Align2::LEFT_CENTER,
                    name,
                    if row.depth == 0 { semi(text::BODY) } else { font(text::BODY) },
                    name_color,
                );
                let parent_metric = if node.parent == fatshame_scan::NONE { root_metric } else { tree.node(node.parent).alloc.max(1) };
                if let Some((a, b)) = cols.share {
                    let frac = node.alloc as f32 / parent_metric as f32;
                    let bar = Rect::from_min_size(pos2(a + 4.0, cy - 3.5), vec2(58.0, 7.0));
                    let fill = if is_sel { P.accent } else { P.bar };
                    widgets::bar(p, bar, frac, fill, P.bar_track);
                    p.text(pos2(b - 4.0, cy), Align2::RIGHT_CENTER, fmt::percent(node.alloc, parent_metric), font(text::SMALL), P.fg_muted);
                }
                let right = |span: (f32, f32), s: String, color| {
                    p.text(pos2(span.1 - 4.0, cy), Align2::RIGHT_CENTER, s, font(text::BODY - 0.5), color);
                };
                if let Some(c) = cols.size {
                    right(c, fmt::bytes(node.size), P.fg_muted);
                }
                right(cols.alloc, fmt::bytes(node.alloc), P.fg);
                if let Some(c) = cols.files {
                    right(c, if node.is_dir() { fmt::count(node.files as u64) } else { String::new() }, P.fg_muted);
                }
                if let Some(c) = cols.modified {
                    right(c, fmt::date(node.modified), P.fg_subtle);
                }

                if resp.clicked() {
                    event = Some(TableEvent::Select(row.id));
                }
                if resp.double_clicked() && node.is_dir() {
                    event = Some(TableEvent::Zoom(row.id));
                    toggle = Some(row.id);
                }
                if resp.secondary_clicked() {
                    self.menu_target = Some(row.id);
                    event = Some(TableEvent::Select(row.id));
                }
                if self.menu_target == Some(row.id) {
                    resp.context_menu(|ui| {
                        if node.is_dir() && ui.button(t().zoom_in).clicked() {
                            event = Some(TableEvent::Zoom(row.id));
                        }
                        if ui.button(t().open_in_files).clicked() {
                            event = Some(TableEvent::Reveal(row.id));
                        }
                        if ui.button(t().copy_path).clicked() {
                            event = Some(TableEvent::Copy(row.id));
                        }
                    });
                }
            }
        });
        self.offset = out.state.clamped_offset().y;
        ui.spacing_mut().item_spacing.y = spacing;
        if let Some(id) = toggle {
            self.toggle(tree, id);
        }

        // Keyboard: arrows move and open, Enter zooms.
        if let Some(sel) = selected
            && !ui.ctx().egui_wants_keyboard_input()
            && let Some(pos) = self.rows.iter().position(|r| r.id == sel)
        {
            let (up, down, left, right, enter) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            let node = tree.node(sel);
            if up && pos > 0 {
                event = Some(TableEvent::Select(self.rows[pos - 1].id));
                self.scroll_into_view(pos - 1);
            } else if down && pos + 1 < self.rows.len() {
                event = Some(TableEvent::Select(self.rows[pos + 1].id));
                self.scroll_into_view(pos + 1);
            } else if node.is_dir() && ((right && !self.is_open(sel)) || (left && self.is_open(sel))) {
                self.toggle(tree, sel);
            } else if left && node.parent != fatshame_scan::NONE {
                event = Some(TableEvent::Select(node.parent));
                if let Some(pp) = self.rows.iter().position(|r| r.id == node.parent) {
                    self.scroll_into_view(pp);
                }
            } else if enter && node.is_dir() {
                event = Some(TableEvent::Zoom(sel));
            }
        }
        event
    }

    /// Scrolls only when the row is out of the viewport.
    fn scroll_into_view(&mut self, row: usize) {
        let top = row as f32 * ROW_H;
        if top < self.offset || top + ROW_H > self.offset + self.view_h {
            self.scroll_to = Some(row);
        }
    }
}

fn sort(tree: &Tree, ids: &mut [NodeId], key: SortKey, desc: bool) {
    match key {
        SortKey::Name => ids.sort_unstable_by(|&a, &b| {
            let lower = |id| tree.name(id).bytes().map(|b: u8| b.to_ascii_lowercase());
            lower(a).cmp(lower(b))
        }),
        SortKey::Size => ids.sort_unstable_by_key(|&a| tree.node(a).size),
        SortKey::Alloc => ids.sort_unstable_by_key(|&a| tree.node(a).alloc),
        SortKey::Files => ids.sort_unstable_by_key(|&a| tree.node(a).files),
        SortKey::Modified => ids.sort_unstable_by_key(|&a| tree.node(a).modified),
    }
    if desc {
        ids.reverse();
    }
}
