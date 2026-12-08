//! The egui style mapping of the tokens: menus, tooltips and text styles.

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style, TextStyle, Visuals,
};

use super::{PALETTE as P, fonts, radius, text};

pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(map);
}

fn map(style: &mut Style) {
    let mut v = Visuals::dark();
    let r_md = CornerRadius::same(radius::MD);
    v.panel_fill = P.sky_bottom;
    v.window_fill = P.popup;
    v.window_stroke = Stroke::new(1.0, P.glass_edge);
    v.window_corner_radius = CornerRadius::same(radius::LG);
    v.menu_corner_radius = r_md;
    let shadow = Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(110) };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;
    v.extreme_bg_color = P.sky_bottom;
    v.faint_bg_color = P.glass;
    v.hyperlink_color = P.accent_light;
    v.warn_fg_color = P.warning;
    v.error_fg_color = P.danger;
    v.selection.bg_fill = P.accent_deep;
    v.selection.stroke = Stroke::new(1.0, P.fg);
    v.override_text_color = None;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = P.popup;
    w.noninteractive.weak_bg_fill = P.popup;
    w.noninteractive.bg_stroke = Stroke::new(1.0, P.glass_edge);
    w.noninteractive.fg_stroke = Stroke::new(1.0, P.fg_muted);
    w.noninteractive.corner_radius = r_md;
    for (state, fill, fg) in [
        (&mut w.inactive, Color32::TRANSPARENT, P.fg),
        (&mut w.hovered, P.glass_lit, P.fg),
        (&mut w.active, P.glass_lit, P.fg),
        (&mut w.open, P.glass_hover, P.fg),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0, fg);
        state.corner_radius = CornerRadius::same(radius::SM);
        state.expansion = 0.0;
    }
    style.visuals = v;

    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 4.0);
    s.button_padding = egui::vec2(12.0, 7.0);
    s.menu_margin = Margin::same(6);
    s.window_margin = Margin::same(12);
    s.interact_size.y = 30.0;
    s.tooltip_width = 420.0;
    s.scroll.bar_width = 6.0;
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
