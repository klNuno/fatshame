//! The egui style mapping of the tokens.
//! Adapted from accshift (MIT), https://github.com/klNuno/accshift

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style, TextStyle, Visuals,
};

use super::{fonts, radius, text, PALETTE as P};

pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(map);
}

fn map(style: &mut Style) {
    let mut v = Visuals::dark();
    let r_md = CornerRadius::same(radius::MD);
    v.panel_fill = P.bg;
    v.window_fill = P.bg_elevated;
    v.window_stroke = Stroke::new(1.0, P.border);
    v.window_corner_radius = CornerRadius::same(radius::LG);
    v.menu_corner_radius = r_md;
    v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(82) };
    v.popup_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(82) };
    v.extreme_bg_color = P.bg;
    v.faint_bg_color = P.bg_muted;
    v.hyperlink_color = P.accent;
    v.warn_fg_color = P.warning;
    v.error_fg_color = P.danger;
    v.selection.bg_fill = P.selection;
    v.selection.stroke = Stroke::new(1.0, P.fg);
    v.override_text_color = None;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = P.bg_card;
    w.noninteractive.weak_bg_fill = P.bg_card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, P.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, P.fg_muted);
    w.noninteractive.corner_radius = r_md;
    for (state, fill, fg) in [
        (&mut w.inactive, P.bg_muted, P.fg),
        (&mut w.hovered, P.bg_card_hover, P.fg),
        (&mut w.active, P.bg_elevated, P.fg),
        (&mut w.open, P.bg_card_hover, P.fg),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, P.border);
        state.fg_stroke = Stroke::new(1.0, fg);
        state.corner_radius = r_md;
        state.expansion = 0.0;
    }
    style.visuals = v;

    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 6.0);
    s.button_padding = egui::vec2(12.0, 6.0);
    s.menu_margin = Margin::same(6);
    s.window_margin = Margin::same(12);
    s.interact_size.y = 28.0;
    s.tooltip_width = 420.0;
    s.scroll.bar_width = 8.0;
    s.scroll.floating = true;

    style.interaction.tooltip_delay = 0.25;
    style.interaction.selectable_labels = false;
    style.animation_time = super::motion::HOVER;

    let prop = FontFamily::Proportional;
    style.text_styles = [
        (TextStyle::Small, FontId::new(text::SMALL, prop.clone())),
        (TextStyle::Body, FontId::new(text::BODY, prop.clone())),
        (TextStyle::Button, FontId::new(text::BODY, fonts::semibold())),
        (TextStyle::Heading, FontId::new(text::TITLE, fonts::semibold())),
        (TextStyle::Monospace, FontId::new(text::BODY, FontFamily::Monospace)),
    ]
    .into();
}
