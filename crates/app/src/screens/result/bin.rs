//! Moving an item to the trash: the question first, then the move, then
//! what went wrong if something did.

use std::time::Duration;

use egui::{Color32, Frame, Id, Key, Modal, RichText, Ui, vec2};
use fatshame_scan::{NodeId, Tree, flags};

use crate::category::Weight;
use crate::i18n::{files, t};
use crate::theme::{icons, pal, text};
use crate::trash::{self, Move, Moved};
use crate::widgets::{button, button_width, semi};
use crate::fmt;

#[derive(Default)]
pub enum Bin {
    #[default]
    Shut,
    Ask(NodeId),
    Busy(NodeId, Move),
    Stuck(NodeId, Stuck),
}

/// It did not go: what to say.
#[derive(Clone)]
pub struct Stuck {
    title: &'static str,
    why: String,
}

impl Stuck {
    fn stayed(why: impl Into<String>) -> Stuck {
        Stuck { title: t().trash_failed, why: why.into() }
    }

    /// A move that failed. Windows may destroy what no bin
    /// can hold, one file after the other; elsewhere a folder goes in one
    /// piece or not at all.
    fn midway(is_dir: bool, why: String) -> Stuck {
        if !cfg!(windows) || !is_dir {
            return Stuck::stayed(if why.is_empty() { t().trash_no_reason.to_owned() } else { why });
        }
        Stuck { title: t().trash_stopped, why: format!("{} {why}", t().trash_partly).trim_end().to_owned() }
    }
}

/// Why `id` is not to be moved, if so.
pub fn refusal(tree: &Tree, id: NodeId) -> Option<&'static str> {
    if id == tree.root() {
        return Some(t().trash_root);
    }
    let kept = tree.node(id).flags & flags::SYNTHETIC != 0 || trash::protected(&tree.path(id));
    kept.then_some(t().trash_protected)
}

impl Bin {
    pub fn shut(&self) -> bool {
        matches!(self, Bin::Shut)
    }

    pub fn ask(&mut self, tree: &Tree, id: NodeId) {
        *self = match refusal(tree, id) {
            Some(why) => Bin::Stuck(id, Stuck::stayed(why)),
            None => Bin::Ask(id),
        };
    }

    /// Shows the dialog. The node returned has left the disk.
    pub fn show(&mut self, ui: &mut Ui, tree: &Tree) -> Option<NodeId> {
        let mut gone = None;
        if let Bin::Busy(id, job) = self
            && let Some(moved) = job.take()
        {
            let (id, is_dir) = (*id, tree.node(*id).is_dir());
            let stayed = |why: &str| Bin::Stuck(id, Stuck::stayed(why));
            *self = match moved {
                Moved::Done => {
                    gone = Some(id);
                    Bin::Shut
                }
                Moved::Cancelled if !is_dir => Bin::Shut,
                Moved::Cancelled => Bin::Stuck(id, Stuck { title: t().trash_stopped, why: t().trash_cancelled.to_owned() }),
                Moved::Changed => stayed(t().trash_changed),
                Moved::Kept => stayed(t().trash_protected),
                Moved::BadName => stayed(t().trash_no_name),
                Moved::Failed(why) => Bin::Stuck(id, Stuck::midway(is_dir, why)),
            };
        }
        let (id, busy) = match self {
            Bin::Shut => return gone,
            Bin::Ask(id) | Bin::Stuck(id, _) => (*id, false),
            Bin::Busy(id, _) => (*id, true),
        };
        if busy {
            // Nothing else wakes the page when the move ends.
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        let stuck = if let Bin::Stuck(_, stuck) = self { Some(stuck.clone()) } else { None };
        let p = pal();
        let frame = Frame::popup(ui.style()).inner_margin(22).corner_radius(p.radius + 4.0);
        let backdrop = if crate::theme::og() { Color32::from_rgba_unmultiplied(10, 50, 90, 90) } else { Color32::from_black_alpha(150) };
        let (mut yes, mut no) = (false, false);
        let modal = Modal::new(Id::unique("trash")).backdrop_color(backdrop).frame(frame).show(ui.ctx(), |ui| {
            let width = 420.0f32.min(ui.ctx().viewport_rect().width() - 90.0);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(RichText::new(stuck.as_ref().map_or(t().trash_ask, |s| s.title)).font(semi(text::TITLE)).color(p.fg));
            ui.add_space(6.0);
            let node = tree.node(id);
            let mut size = fmt::bytes(Weight::of(tree).get(tree, id));
            if node.is_dir() {
                size = format!("{size}, {}", files(u64::from(node.files)));
            }
            ui.label(RichText::new(tree.name(id)).font(semi(text::LABEL)).color(p.fg));
            ui.label(RichText::new(tree.path(id).display().to_string()).size(text::LIST).color(p.muted));
            ui.label(RichText::new(size).size(text::BODY).color(p.fg));
            ui.add_space(8.0);
            let note = stuck.as_ref().map_or(t().trash_note, |s| &s.why);
            ui.label(RichText::new(note).size(text::BODY).color(if stuck.is_some() { p.danger } else { p.muted }));
            ui.add_space(14.0);
            // The buttons, on the right.
            let go = if busy { t().trash_busy } else { t().trash };
            let shut = if stuck.is_some() { t().close } else { t().cancel };
            let wide = button_width(ui.ctx(), shut, false) + if stuck.is_none() { 8.0 + button_width(ui.ctx(), go, true) } else { 0.0 };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                ui.add_space((width - wide - 8.0).max(0.0));
                if busy {
                    ui.disable();
                }
                no = button(ui, shut, None, None).clicked();
                if stuck.is_none() {
                    yes = button(ui, go, Some(icons::trash), Some(p.danger)).clicked();
                }
            });
        });
        // Not `Enter`: a stray key must not move anything.
        let out = modal.backdrop_response.clicked() || ui.input(|i| i.key_pressed(Key::Escape));
        if busy {
            return gone;
        }
        if yes {
            let node = tree.node(id);
            *self = Bin::Busy(id, Move::start(tree.path(id), node.is_dir()));
        } else if no || out {
            *self = Bin::Shut;
        }
        gone
    }
}

/// The menu's entry, off and saying why where the item stays.
pub fn entry(ui: &mut Ui, tree: &Tree, id: NodeId) -> bool {
    let why = refusal(tree, id);
    let resp = ui.add_enabled(why.is_none(), egui::Button::new(t().trash));
    let resp = match why {
        Some(why) => resp.on_disabled_hover_text(why),
        None => resp,
    };
    resp.clicked()
}
