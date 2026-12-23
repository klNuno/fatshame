//! egui's own style from the tokens: menus, tooltips, the search field,
//! dialogs and text styles.

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style, TextStyle, Visuals};

use super::{fonts, og, pal, text};

pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(map);
}

fn map(style: &mut Style) {
    let p = pal();
    let mut v = if og() { Visuals::light() } else { Visuals::dark() };
    let round = CornerRadius::same(p.radius as u8);
    v.panel_fill = p.bg;
    v.window_fill = p.popup;
    v.window_stroke = Stroke::new(1.0, p.popup_line);
    v.window_corner_radius = CornerRadius::same(p.radius as u8 + 3);
    v.menu_corner_radius = round;
    let shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(if og() { 60 } else { 120 }) };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;
    v.extreme_bg_color = if og() { Color32::from_white_alpha(200) } else { p.bg };
    v.faint_bg_color = p.card;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent.gamma_multiply(if og() { 0.35 } else { 0.55 });
    v.selection.stroke = Stroke::new(1.0, p.fg);
    v.text_cursor.stroke = Stroke::new(1.5, p.accent);
    v.override_text_color = None;

    let on = if og() { super::hex(0xcfe9fb) } else { super::hex(0x303036) };
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.popup;
    w.noninteractive.weak_bg_fill = p.popup;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.popup_line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.muted);
    w.noninteractive.corner_radius = round;
    for (state, fill) in [(&mut w.inactive, Color32::TRANSPARENT), (&mut w.hovered, on), (&mut w.active, on), (&mut w.open, on)] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0, p.fg);
        state.corner_radius = CornerRadius::same(4);
        state.expansion = 0.0;
    }
    // The scroll bar's handle takes these as its fill.
    w.inactive.bg_fill = p.subtle.gamma_multiply(0.6);
    w.hovered.bg_fill = p.subtle;
    w.active.bg_fill = p.muted;
    style.visuals = v;

    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 4.0);
    s.button_padding = egui::vec2(10.0, 6.0);
    s.menu_margin = Margin::same(5);
    s.window_margin = Margin::same(10);
    s.interact_size.y = 28.0;
    s.tooltip_width = 420.0;
    s.scroll.bar_width = 7.0;
    s.scroll.floating = true;

    style.interaction.tooltip_delay = 0.2;
    style.interaction.selectable_labels = false;
    style.animation_time = super::motion::HOVER;

    let prop = FontFamily::Proportional;
    style.text_styles = [
        (TextStyle::Small, FontId::new(text::SMALL, prop.clone())),
        (TextStyle::Body, FontId::new(text::BODY, prop.clone())),
        (TextStyle::Button, FontId::new(text::BODY, prop.clone())),
        (TextStyle::Heading, FontId::new(text::TITLE, fonts::semibold())),
        (TextStyle::Monospace, FontId::new(text::BODY, FontFamily::Monospace)),
    ]
    .into();
}
