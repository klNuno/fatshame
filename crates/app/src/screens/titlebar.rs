//! The title bar: the mark (back to the drives), a tab for each drive with
//! how full it is, a folder picker, the settings, and on Windows and Linux
//! the caption buttons. They are flat on the base theme and a glass capsule
//! hanging from the top edge in OG. macOS keeps its own traffic lights on
//! the left of the bar.
//!
//! Pressing the bar drags the window, a double click maximizes it. Where
//! the caption buttons are goes to the window layer each frame
//! ([`crate::window::set_caption`]), so its resize edges stay off them and
//! Windows can offer Snap Layouts on the maximize button.

use std::path::{Path, PathBuf};

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Mesh, Painter, PointerButton, Popup, PopupCloseBehavior, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::drives::Drive;
use crate::i18n::{Lang, counted, t};
use crate::settings::Settings;
use crate::skin::{self, alpha, shade};
use crate::theme::{Theme, icons, motion, og, pal, text};
use crate::widgets::{self, Ruler, font, hint, semi};
use crate::fmt;

/// Which frame the window has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chrome {
    /// The app draws the caption buttons (Windows, Linux).
    Caption,
    /// The system's traffic lights sit on the left of the bar (macOS).
    Mac,
}

impl Chrome {
    pub fn native() -> Chrome {
        if cfg!(target_os = "macos") { Chrome::Mac } else { Chrome::Caption }
    }

    /// The bar's height in points. On macOS the traffic lights are centred
    /// in a 28 point title bar.
    pub fn height(self) -> f32 {
        match self {
            Chrome::Caption => 44.0,
            Chrome::Mac => 28.0,
        }
    }

    /// How tall what lies on the bar is.
    fn part(self) -> f32 {
        match self {
            Chrome::Caption => 32.0,
            Chrome::Mac => 22.0,
        }
    }
}

/// The caption buttons: minimize, maximize, close, in points.
const FLAT_W: [f32; 3] = [46.0, 46.0, 46.0];
const GLASS_W: [f32; 3] = [32.0, 32.0, 52.0];
const GLASS_H: f32 = 24.0;
/// Room left of the mark for the macOS traffic lights.
const MAC_LIGHTS: f32 = 78.0;
/// The bar keeps this much free to drag the window by.
const GRIP: f32 = 48.0;

pub struct Bar<'a> {
    pub chrome: Chrome,
    pub drives: &'a [Drive],
    /// What the screen is about: its tab is lit. None on the home screen,
    /// which shows the drives itself.
    pub active: Option<&'a Path>,
    /// A scan runs: nothing here starts another one.
    pub busy: bool,
    pub settings: Settings,
}

/// What the bar asks of the app. Window moves go straight to the window.
#[derive(Debug, PartialEq)]
pub enum BarAction {
    Home,
    Open(PathBuf),
    Pick,
    Set(Settings),
}

pub fn show(ui: &mut Ui, rect: Rect, bar: &Bar) -> Option<BarAction> {
    let (maximized, fullscreen) = ui.input(|i| {
        let v = i.viewport();
        (v.maximized.unwrap_or(false), v.fullscreen.unwrap_or(false))
    });
    let ctx = ui.ctx().clone();
    let p = ui.painter().with_clip_rect(rect);
    skin::title_glass(&p, rect, maximized || fullscreen);

    // The bar itself, under everything on it.
    let drag = ui.interact(rect, Id::unique("titlebar"), Sense::click_and_drag());
    if drag.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() && !fullscreen {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    let ppp = ctx.pixels_per_point();
    let mut right = rect.max.x;
    if bar.chrome == Chrome::Caption {
        let (buttons, max) = caption_buttons(ui, &p, rect, maximized);
        crate::window::set_caption(Some(buttons), Some(max), ppp);
        right = buttons.min.x;
    } else {
        crate::window::set_caption(None, None, ppp);
    }

    let mut action = None;
    let part = bar.chrome.part();
    let gear = Rect::from_center_size(pos2(right - 6.0 - part * 0.5, rect.center().y), vec2(part, part));
    if let Some(settings) = settings(ui, gear, bar.settings) {
        action = Some(BarAction::Set(settings));
    }

    let left = match bar.chrome {
        Chrome::Mac if !fullscreen => MAC_LIGHTS,
        _ => 8.0,
    };
    let (home, x) = mark(ui, &p, rect, left, part, bar.active.is_some() && !bar.busy);
    if home {
        action = Some(BarAction::Home);
    }
    if bar.active.is_some() {
        let room = Rect::from_min_max(pos2(x + 8.0, rect.min.y), pos2(gear.min.x - GRIP, rect.max.y));
        action = tabs(ui, &p, room, part, bar).or(action);
    }
    action
}

struct Tab {
    path: PathBuf,
    name: String,
    /// How full the drive is; a picked folder has none.
    frac: Option<f32>,
    title: String,
    tip: String,
    width: f32,
}

/// The gauge of a tab, and the room around what a tab holds.
const GAUGE: f32 = 62.0;
const PAD: f32 = 10.0;

fn tabs(ui: &mut Ui, p: &Painter, room: Rect, part: f32, bar: &Bar) -> Option<BarAction> {
    let mut action = None;
    let strong = semi(text::BODY);
    let mut ruler = Ruler::new(ui.ctx(), strong.clone());
    let mut all: Vec<Tab> = bar
        .drives
        .iter()
        .map(|d| {
            let used = d.total.saturating_sub(d.free);
            let name = ruler.fit_end(&d.name, 130.0);
            let title = [d.name.as_str(), d.label.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            Tab {
                width: (ruler.width(&name) + GAUGE + 3.0 * PAD).round(),
                path: d.path.clone(),
                name,
                frac: Some(if d.total > 0 { used as f32 / d.total as f32 } else { 0.0 }),
                title,
                tip: t().free_of.replace("{free}", &fmt::bytes(d.free)).replace("{total}", &fmt::bytes(d.total)),
            }
        })
        .collect();
    let mut lit = all.iter().position(|t| Some(t.path.as_path()) == bar.active);
    if let (None, Some(path)) = (lit, bar.active) {
        let whole = path.display().to_string();
        let name = path.file_name().map_or(whole.clone(), |n| n.to_string_lossy().into_owned());
        let name = ruler.fit(&name, 130.0);
        lit = Some(all.len());
        all.push(Tab { width: (ruler.width(&name) + 22.0 + 2.0 * PAD).round(), path: path.to_owned(), name, frac: None, title: whole, tip: String::new() });
    }

    let more = |n: usize| counted(t().more_drives, n as u64);
    let more_w = widgets::text_width(ui.ctx(), &more(all.len()), font(text::LIST)) + 2.0 * PAD;
    let shown = visible(&all.iter().map(|t| t.width).collect::<Vec<_>>(), room.width() - part - 4.0, more_w, lit);
    let mut x = room.min.x;
    let at = |x: f32, w: f32| Rect::from_min_size(pos2(x, room.center().y - part * 0.5), vec2(w, part));
    let cursor = |r: egui::Response| if bar.busy { r } else { r.on_hover_cursor(CursorIcon::PointingHand) };
    for &i in &shown {
        let (tab, on) = (&all[i], Some(i) == lit);
        let r = at(x, tab.width);
        x += tab.width + 4.0;
        let resp = ui.interact(r, Id::unique(("tab", &tab.path)), Sense::click());
        let hover = widgets::hover(ui, &resp, resp.hovered() && !bar.busy);
        paint_tab(p, r, tab, on, hover);
        let resp = cursor(resp).on_hover_ui(|ui| hint(ui, &tab.title, &tab.tip));
        if resp.clicked() && !bar.busy {
            action = Some(BarAction::Open(tab.path.clone()));
        }
    }
    if shown.len() < all.len() {
        let r = at(x, more_w);
        x += more_w + 4.0;
        let resp = ui.interact(r, Id::unique("tabs-more"), Sense::click());
        let hover = widgets::hover(ui, &resp, resp.hovered() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp)));
        skin::lit(p, r, pal().radius, hover * 0.7);
        p.text(r.center(), Align2::CENTER_CENTER, more(all.len() - shown.len()), font(text::LIST), pal().muted);
        Popup::menu(&resp).show(|ui| {
            for (_, tab) in all.iter().enumerate().filter(|(i, _)| !shown.contains(i)) {
                if ui.add_enabled(!bar.busy, egui::Button::new(&tab.title)).clicked() {
                    action = Some(BarAction::Open(tab.path.clone()));
                }
            }
        });
    }
    let mut plus = ui.new_child(egui::UiBuilder::new().max_rect(room).id_salt("plus"));
    if bar.busy {
        plus.disable();
    }
    if widgets::icon_button(&mut plus, at(x, part), "pick", icons::plus, t().pick_folder, false).clicked() {
        action = Some(BarAction::Pick);
    }
    action
}

/// The tabs that show when they are `widths` wide and share `room`: all of
/// them, or as many as fit beside the `more` button, the lit one among them.
fn visible(widths: &[f32], room: f32, more: f32, lit: Option<usize>) -> Vec<usize> {
    const GAP: f32 = 4.0;
    if widths.iter().map(|w| w + GAP).sum::<f32>() <= room {
        return (0..widths.len()).collect();
    }
    let mut left = room - more - GAP - lit.map_or(0.0, |i| widths[i] + GAP);
    let mut out: Vec<usize> = lit.into_iter().collect();
    for (i, w) in widths.iter().enumerate().filter(|&(i, _)| Some(i) != lit) {
        left -= w + GAP;
        if left < 0.0 {
            break;
        }
        out.push(i);
    }
    out.sort_unstable();
    out
}

fn paint_tab(p: &Painter, r: Rect, tab: &Tab, on: bool, hover: f32) {
    let c = pal();
    skin::lit(p, r, c.radius, if on { 1.0 } else { hover * 0.6 });
    let mut x = r.min.x + PAD;
    if tab.frac.is_none() {
        icons::folder(p, Rect::from_center_size(pos2(x + 7.0, r.center().y), vec2(15.0, 15.0)), c.muted);
        x += 22.0;
    }
    p.text(pos2(x, r.center().y), Align2::LEFT_CENTER, &tab.name, semi(text::BODY), if on || hover > 0.5 || og() { c.fg } else { c.muted });
    if let Some(frac) = tab.frac {
        let h = if og() { 8.0 } else { 6.0 };
        let gauge = Rect::from_min_size(pos2(r.max.x - PAD - GAUGE, (r.center().y - h * 0.5).round()), vec2(GAUGE, h));
        skin::gauge(p, gauge, frac, if frac > 0.9 { c.full } else if on { c.used } else { c.used_idle });
    }
}

/// The gear and its panel: the theme and the language.
fn settings(ui: &mut Ui, rect: Rect, now: Settings) -> Option<Settings> {
    let id = Id::unique("settings");
    let open = Popup::is_id_open(ui.ctx(), id);
    let resp = widgets::icon_button(ui, rect, "gear", icons::gear, t().settings, open);
    let mut next = now;
    let popup = Popup::from_toggle_button_response(&resp).id(id).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    popup.align(egui::RectAlign::BOTTOM_END).gap(6.0).frame(egui::Frame::popup(ui.style()).inner_margin(16)).show(|ui| {
        let c = pal();
        ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
        ui.label(egui::RichText::new(t().theme).font(semi(text::BODY)).color(c.fg));
        ui.horizontal(|ui| {
            for (theme, name) in [(Theme::Base, t().theme_base), (Theme::Og, t().theme_og)] {
                if theme_card(ui, theme, name, now.theme == theme) {
                    next.theme = theme;
                }
            }
        });
        ui.add_space(8.0);
        ui.label(egui::RichText::new(t().language).font(semi(text::BODY)).color(c.fg));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (lang, name) in [(Lang::Auto, t().lang_auto), (Lang::En, "English"), (Lang::Fr, "Français")] {
                let on = now.lang == lang;
                let w = (2.0 * CARD.x + 12.0 - 8.0) / 3.0;
                let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                let hover = widgets::hover(ui, &resp, resp.hovered() || resp.has_focus());
                let k = if on { 1.0 } else { 0.4 * hover };
                ui.painter().rect_filled(r, c.radius, alpha(c.row_on, k));
                if on {
                    ui.painter().rect_stroke(r, c.radius, Stroke::new(1.0, c.accent), StrokeKind::Inside);
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, name, font(text::BODY), if on { c.fg } else { c.muted });
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    next.lang = lang;
                }
            }
        });
    });
    (next != now).then_some(next)
}

const CARD: egui::Vec2 = vec2(136.0, 84.0);

fn theme_card(ui: &mut Ui, theme: Theme, name: &str, on: bool) -> bool {
    let c = pal();
    let (r, resp) = ui.allocate_exact_size(CARD + vec2(0.0, 26.0), Sense::click());
    let hover = widgets::hover(ui, &resp, resp.hovered() || resp.has_focus());
    let card = Rect::from_min_size(r.min, CARD);
    let p = ui.painter();
    skin::preview(p, card.shrink(4.0), theme);
    let ring = if on { c.accent } else { alpha(c.muted, 0.35 + 0.5 * hover) };
    p.rect_stroke(card.shrink(1.0), 8.0, Stroke::new(if on { 2.0 } else { 1.0 }, ring), StrokeKind::Inside);
    p.text(pos2(card.center().x, r.max.y - 1.0), Align2::CENTER_BOTTOM, name, if on { semi(text::BODY) } else { font(text::BODY) }, if on { c.fg } else { c.muted });
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The logo and the name; a click goes back to the drives. Returns it and
/// where the mark ends.
fn mark(ui: &mut Ui, p: &Painter, bar: Rect, left: f32, part: f32, can_home: bool) -> (bool, f32) {
    let size = if part < 30.0 { 15.0 } else { 18.0 };
    let strong = semi(text::BODY + 0.5);
    let name_w = widgets::text_width(ui.ctx(), "fatshame", strong.clone());
    let area = Rect::from_min_size(pos2(bar.min.x + left, bar.center().y - part * 0.5), vec2(size + 13.0 + name_w + 6.0, part));
    let resp = ui.interact(area, Id::unique("titlebar-mark"), Sense::click());
    let hover = widgets::hover(ui, &resp, resp.hovered() && can_home);
    skin::lit(p, area, pal().radius, hover * 0.6);
    skin::logo(p, pos2(area.min.x + 4.0, (area.center().y - size * 0.5).round()), size);
    skin::halo_text(p, pos2(area.min.x + size + 13.0, area.center().y), Align2::LEFT_CENTER, "fatshame", strong, pal().fg);
    let clicked = can_home && resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t().back).clicked();
    (clicked, area.max.x)
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// The caption buttons; returns where they are and where the maximize one
/// is.
fn caption_buttons(ui: &mut Ui, p: &Painter, bar: Rect, maximized: bool) -> (Rect, Rect) {
    let ctx = ui.ctx().clone();
    let glass = og();
    let (widths, height) = if glass { (GLASS_W, GLASS_H) } else { (FLAT_W, bar.height()) };
    let margin = match (glass, maximized) {
        (false, _) => 0.0,
        (true, true) => 2.0,
        (true, false) => 8.0,
    };
    let total: f32 = widths.iter().sum();
    let group = Rect::from_min_size(pos2(bar.max.x - margin - total, bar.min.y), vec2(total, height));
    let radius = 7u8;
    if glass {
        // The dark outline around the capsule, each button over it.
        let outline = Rect::from_min_max(pos2(group.min.x - 1.0, group.min.y), pos2(group.max.x + 1.0, group.max.y + 1.0));
        p.rect_filled(outline, CornerRadius { nw: 0, ne: 0, sw: radius + 1, se: radius + 1 }, INK);
    }

    let glyphs = [Glyph::Minimize, if maximized { Glyph::Restore } else { Glyph::Maximize }, Glyph::Close];
    let mut x = group.min.x;
    let mut max_rect = group;
    for (i, glyph) in glyphs.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, group.min.y), vec2(widths[i], height));
        x += widths[i];
        if i == 1 {
            max_rect = r;
        }
        let resp = ui.interact(r, Id::unique(("caption", i)), Sense::click());
        let snap = i == 1 && crate::window::maximize_hover();
        let hover = ctx.animate_bool_with_time(resp.id, resp.hovered() || snap, motion::HOVER);
        let pressed = resp.is_pointer_button_down_on();
        if glass {
            let corners = CornerRadius { nw: 0, ne: 0, sw: if i == 0 { radius } else { 0 }, se: if i == 2 { radius } else { 0 } };
            glass_button(p, r, corners, glyph, hover, pressed);
            if i > 0 {
                // The groove between two buttons.
                p.vline(r.min.x - 0.5, r.y_range(), Stroke::new(1.0, INK));
                p.vline(r.min.x + 0.5, r.y_range(), Stroke::new(1.0, alpha(Color32::WHITE, 0.35)));
            }
        } else {
            flat_button(p, r, glyph, hover, pressed);
        }
        let label = match glyph {
            Glyph::Minimize => t().minimize,
            Glyph::Maximize => t().maximize,
            Glyph::Restore => t().restore,
            Glyph::Close => t().close,
        };
        if resp.on_hover_text(label).clicked() {
            ctx.send_viewport_cmd(match glyph {
                Glyph::Minimize => ViewportCommand::Minimized(true),
                Glyph::Maximize | Glyph::Restore => ViewportCommand::Maximized(!maximized),
                Glyph::Close => ViewportCommand::Close,
            });
        }
    }
    (group, max_rect)
}

/// A button of the base theme: its ground shows under the pointer, red to
/// close.
fn flat_button(p: &Painter, r: Rect, glyph: Glyph, hover: f32, pressed: bool) {
    let c = pal();
    let ground = if glyph == Glyph::Close { Color32::from_rgb(0xc4, 0x2b, 0x1c) } else { c.hover };
    p.rect_filled(r, 0.0, alpha(ground, hover * if pressed { 0.75 } else { 1.0 }));
    let color = crate::theme::mix(c.fg, hover, c.muted);
    // On whole pixels, or its hairlines blur.
    let ppp = p.pixels_per_point();
    let o = pos2((r.center().x * ppp).round() / ppp, (r.center().y * ppp).round() / ppp);
    let line = Stroke::new(1.2, color);
    let at = |x: f32, y: f32| o + vec2(x, y);
    match glyph {
        Glyph::Minimize => {
            p.line_segment([at(-5.0, 0.5), at(5.0, 0.5)], line);
        }
        Glyph::Maximize => {
            p.rect_stroke(Rect::from_min_max(at(-4.5, -4.5), at(4.5, 4.5)), 0.0, line, StrokeKind::Middle);
        }
        Glyph::Restore => {
            p.rect_stroke(Rect::from_min_max(at(-4.5, -2.5), at(2.5, 4.5)), 0.0, line, StrokeKind::Middle);
            p.line_segment([at(-2.5, -4.5), at(4.5, -4.5)], line);
            p.line_segment([at(4.5, -4.5), at(4.5, 2.5)], line);
        }
        Glyph::Close => {
            p.line_segment([at(-4.5, -4.5), at(4.5, 4.5)], line);
            p.line_segment([at(4.5, -4.5), at(-4.5, 4.5)], line);
        }
    }
}

/// The dark blue around the glass buttons and their glyphs.
const INK: Color32 = Color32::from_rgb(0x1c, 0x4a, 0x6e);

/// A button of the glass capsule (red to close): the gloss on its upper
/// half, a glow rising from its bottom when hovered, its rim, its glyph.
fn glass_button(p: &Painter, r: Rect, corners: CornerRadius, glyph: Glyph, hover: f32, pressed: bool) {
    let close = glyph == Glyph::Close;
    let (base, light) = if close {
        (Color32::from_rgb(0xb8, 0x2b, 0x14), Color32::from_rgb(0xff, 0xa0, 0x78))
    } else {
        (Color32::from_rgb(0x5f, 0x9c, 0xc4), Color32::from_rgb(0xc4, 0xf0, 0xff))
    };
    p.rect_filled(r, corners, base);
    let k = 0.45 + 0.55 * hover;
    let mut mesh = Mesh::default();
    skin::glow(&mut mesh, pos2(r.center().x, r.max.y), r.width() * 0.62, r.height() * 0.95, 0.0, alpha(light, 0.85 * k));
    p.with_clip_rect(r.intersect(p.clip_rect())).add(Shape::mesh(mesh));
    let top = Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + (r.height() * 0.46).round()));
    let gloss = if pressed { 0.4 } else { 1.0 };
    let mut mesh = Mesh::default();
    shade(&mut mesh, top, alpha(Color32::WHITE, 0.62 * gloss), alpha(Color32::WHITE, 0.26 * gloss));
    p.add(Shape::mesh(mesh));
    if pressed {
        p.rect_filled(r, corners, alpha(INK, 0.35));
    }
    p.rect_stroke(r, corners, Stroke::new(1.0, alpha(Color32::WHITE, 0.45)), StrokeKind::Inside);
    let c = r.center() + vec2(0.0, 0.5);
    for o in [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.0, 1.0)] {
        glass_glyph(p, c + o, glyph, alpha(INK, 0.8));
    }
    glass_glyph(p, c, glyph, Color32::WHITE);
}

fn glass_glyph(p: &Painter, c: Pos2, glyph: Glyph, color: Color32) {
    let s = Stroke::new(1.6, color);
    match glyph {
        Glyph::Minimize => {
            p.line_segment([c + vec2(-5.0, 3.5), c + vec2(5.0, 3.5)], Stroke::new(2.4, color));
        }
        Glyph::Maximize => {
            let r = Rect::from_center_size(c, vec2(11.0, 8.5));
            p.rect_stroke(r, 0.0, s, StrokeKind::Middle);
            p.hline(r.x_range(), r.min.y + 0.6, Stroke::new(1.6, color));
        }
        Glyph::Restore => {
            let back = Rect::from_min_size(c + vec2(-2.5, -5.5), vec2(8.5, 6.5));
            let front = Rect::from_min_size(c + vec2(-5.5, -1.5), vec2(8.5, 6.5));
            p.line_segment([back.left_top(), back.right_top()], s);
            p.line_segment([back.right_top(), back.right_bottom()], s);
            p.line_segment([back.left_top(), pos2(back.min.x, front.min.y)], s);
            p.line_segment([pos2(front.max.x, back.max.y), back.right_bottom()], s);
            p.rect_stroke(front, 0.0, s, StrokeKind::Middle);
        }
        Glyph::Close => {
            let s = Stroke::new(2.2, color);
            p.line_segment([c + vec2(-4.5, -4.0), c + vec2(4.5, 4.0)], s);
            p.line_segment([c + vec2(4.5, -4.0), c + vec2(-4.5, 4.0)], s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_os_gets_its_frame() {
        let native = Chrome::native();
        if cfg!(target_os = "macos") {
            assert_eq!(native, Chrome::Mac);
        } else {
            assert_eq!(native, Chrome::Caption);
        }
        assert!(Chrome::Mac.height() < Chrome::Caption.height());
    }

    #[test]
    fn the_lit_tab_always_shows() {
        let w = [116.0; 6];
        assert_eq!(visible(&w, 1000.0, 70.0, Some(5)), [0, 1, 2, 3, 4, 5]);
        assert_eq!(visible(&w, 450.0, 70.0, Some(1)), [0, 1, 2]);
        assert_eq!(visible(&w, 450.0, 70.0, Some(5)), [0, 1, 5]);
        // Not even room for one: the lit one, and the rest in the menu.
        assert_eq!(visible(&w, 100.0, 70.0, Some(3)), [3]);
    }

    fn drive(letter: char) -> Drive {
        Drive { path: format!("{letter}:\\").into(), name: format!("{letter}:"), label: "Data".into(), fs: "NTFS".into(), total: 100 << 30, free: 40 << 30 }
    }

    /// Runs the bar with a click at `at`; returns what it asked for and the
    /// texts it drew.
    fn click(at: Pos2, active: Option<&str>, busy: bool, width: f32) -> (Option<BarAction>, Vec<(String, Rect)>) {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let drives: Vec<Drive> = ('C'..='J').map(drive).collect();
        let press = |pressed| egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        let (mut action, mut texts) = (None, Vec::new());
        for events in [vec![], vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, 44.0));
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 480.0))), events, ..Default::default() };
            let bar = Bar { chrome: Chrome::Caption, drives: &drives, active: active.map(Path::new), busy, settings: Settings::default() };
            let mut out = ctx.run_ui(input, |ui| action = show(ui, rect, &bar).or(action.take()));
            out.textures_delta.clear();
            texts = out.shapes.iter().filter_map(|s| if let Shape::Text(t) = &s.shape { Some((t.galley.text().to_owned(), t.visual_bounding_rect())) } else { None }).collect();
        }
        (action, texts)
    }

    /// Clicks the empty part of the bar twice; true when it asked to maximize.
    fn maximizes(gap: f64) -> bool {
        let ctx = crate::window::context();
        crate::theme::fonts::install(&ctx);
        let at = pos2(900.0, 22.0);
        let press = |pressed| egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        let mut asked = false;
        for (time, events) in
            [(0.0, vec![]), (1.0, vec![egui::Event::PointerMoved(at)]), (2.0, vec![press(true), press(false)]), (2.0 + gap, vec![press(true), press(false)])]
        {
            let size = vec2(1280.0, 480.0);
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), time: Some(time), events, ..Default::default() };
            let bar = Bar { chrome: Chrome::Mac, drives: &[], active: None, busy: false, settings: Settings::default() };
            let mut out = ctx.run_ui(input, |ui| {
                show(ui, Rect::from_min_size(Pos2::ZERO, vec2(size.x, 44.0)), &bar);
            });
            out.textures_delta.clear();
            asked |= out.viewport_output.values().any(|v| v.commands.contains(&ViewportCommand::Maximized(true)));
        }
        asked
    }

    #[test]
    fn a_double_click_is_as_slow_as_the_systems() {
        assert!(maximizes(0.1));
        assert!(maximizes(0.4));
        assert!(!maximizes(0.6));
    }

    #[test]
    fn a_tab_opens_its_drive_unless_a_scan_runs() {
        let (_, texts) = click(pos2(700.0, 460.0), Some("C:\\"), false, 1280.0);
        let d = texts.iter().find(|t| t.0 == "D:").expect("a tab for D:").1.center();
        assert_eq!(click(d, Some("C:\\"), false, 1280.0).0, Some(BarAction::Open("D:\\".into())));
        assert_eq!(click(d, Some("C:\\"), true, 1280.0).0, None);
        // The mark leads home, not from home itself.
        assert_eq!(click(pos2(50.0, 22.0), Some("C:\\"), false, 1280.0).0, Some(BarAction::Home));
        assert_eq!(click(pos2(50.0, 22.0), None, false, 1280.0).0, None);
    }

    #[test]
    fn tabs_stay_off_the_buttons_in_the_smallest_window() {
        let (_, texts) = click(pos2(300.0, 460.0), Some("/some/folder/with a long name of its own"), false, 760.0);
        let right = 760.0 - FLAT_W.iter().sum::<f32>() - 32.0;
        assert!(texts.iter().all(|t| t.1.max.x < right - GRIP), "{texts:?}");
        assert!(texts.iter().any(|t| t.0.starts_with("with a long")), "the folder in view has no tab: {texts:?}");
        assert!(texts.iter().any(|t| t.0.ends_with("more")), "{texts:?}");
    }
}
