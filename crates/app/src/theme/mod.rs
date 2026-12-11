//! Design tokens: a night sky of glass. A deep indigo backdrop with two soft
//! glows, translucent glass panels over it, and glossy colour for the data.

pub mod fonts;
pub mod icons;
pub mod style;

use egui::Color32;

use crate::category::Category;

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// White at `a` of 255, premultiplied: the glass layers.
const fn white(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}

/// `rgb` at `a` of 255, premultiplied: tinted glass.
const fn tint(rgb: u32, a: u8) -> Color32 {
    let a32 = a as u32;
    Color32::from_rgba_premultiplied(
        (((rgb >> 16) & 0xff) * a32 / 255) as u8,
        (((rgb >> 8) & 0xff) * a32 / 255) as u8,
        ((rgb & 0xff) * a32 / 255) as u8,
        a,
    )
}

pub struct Palette {
    /// The backdrop, top and bottom of its gradient.
    pub sky_top: Color32,
    pub sky_bottom: Color32,
    /// The two glows behind the glass: violet up left, blue down right.
    pub glow_a: Color32,
    pub glow_b: Color32,
    /// A glass panel at rest, hovered, and lit (the current drive, a pressed tab).
    pub glass: Color32,
    pub glass_hover: Color32,
    pub glass_lit: Color32,
    pub glass_edge: Color32,
    pub glass_edge_hover: Color32,
    /// The sheen across the top of a glass panel.
    pub sheen: Color32,
    /// Menus and tooltips: glass that must stay readable over anything.
    pub popup: Color32,
    pub fg: Color32,
    pub fg_muted: Color32,
    pub fg_subtle: Color32,
    /// The text shadow under labels drawn on colour.
    pub ink: Color32,
    pub accent: Color32,
    pub accent_light: Color32,
    pub accent_deep: Color32,
    pub accent_fg: Color32,
    pub warning: Color32,
    pub danger: Color32,
    /// The empty part of a gauge.
    pub track: Color32,
    /// The liquid in a drive sphere.
    pub liquid: Color32,
    pub liquid_full: Color32,
    /// The title bar, Aero glass: its tint at the top and at the bottom, the
    /// gloss on its upper half, the light along its lower edge and the
    /// streak of sky light across it.
    pub aero_top: Color32,
    pub aero_bottom: Color32,
    pub aero_gloss: Color32,
    pub aero_rim: Color32,
    pub aero_streak: Color32,
    /// The caption buttons: their glass, the glow of a hovered one, the close
    /// button's red and its glow.
    pub caption: Color32,
    pub caption_glow: Color32,
    pub close: Color32,
    pub close_glow: Color32,
}

pub const PALETTE: Palette = Palette {
    sky_top: hex(0x1c1458),
    sky_bottom: hex(0x060a24),
    glow_a: hex(0x7c3aed),
    glow_b: hex(0x1d6fe8),
    glass: white(14),
    glass_hover: white(24),
    glass_lit: white(36),
    glass_edge: white(34),
    glass_edge_hover: white(70),
    sheen: white(16),
    popup: hex(0x231b62),
    fg: hex(0xf7f5ff),
    fg_muted: hex(0xc6c1ea),
    fg_subtle: hex(0x928cc0),
    ink: Color32::from_rgba_premultiplied(6, 4, 30, 150),
    accent: hex(0x8b5cf6),
    accent_light: hex(0xc9b0ff),
    accent_deep: hex(0x5b2fd6),
    accent_fg: hex(0xffffff),
    warning: hex(0xffc53d),
    danger: hex(0xff6b86),
    track: white(22),
    liquid: hex(0x4b8bff),
    liquid_full: hex(0xff7a59),
    aero_top: tint(0x8fd8ff, 92),
    aero_bottom: tint(0x3d6ee8, 46),
    aero_gloss: white(60),
    aero_rim: tint(0xb4ecff, 120),
    aero_streak: hex(0x7fe6ff),
    caption: tint(0x16245e, 170),
    caption_glow: hex(0x63dcff),
    close: hex(0xc9372f),
    close_glow: hex(0xffa070),
};

/// One glossy colour per file category.
pub const CATEGORY: [Color32; Category::COUNT] = [
    hex(0xff4f9a), // video
    hex(0x22c3ee), // image
    hex(0xffb42e), // audio
    hex(0xa45cff), // archive
    hex(0x3f7cff), // code
    hex(0x35d58a), // executable
    hex(0xff8a4c), // document
    hex(0x6d7ad8), // system
    hex(0x8f8ab6), // other
];

/// Corner radii, in points.
pub mod radius {
    pub const SM: u8 = 6;
    pub const MD: u8 = 10;
    pub const LG: u8 = 16;
}

/// Motion timings, in seconds.
pub mod motion {
    pub const ENTRANCE: f32 = 0.32;
    pub const ZOOM: f32 = 0.38;
    pub const HOVER: f32 = 0.12;
}

/// Text sizes, in points.
pub mod text {
    pub const SMALL: f32 = 12.0;
    pub const BODY: f32 = 13.5;
    pub const LABEL: f32 = 15.0;
    pub const TITLE: f32 = 20.0;
    pub const HERO: f32 = 32.0;
    pub const GIANT: f32 = 54.0;
}

/// `color-mix(in srgb, a p, b)` for two opaque colours.
pub fn mix(a: Color32, p: f32, b: Color32) -> Color32 {
    let q = 1.0 - p;
    let ch = |x: u8, y: u8| (x as f32 * p + y as f32 * q).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// An opaque colour lifted toward white by `k`.
pub fn lighter(c: Color32, k: f32) -> Color32 {
    mix(Color32::WHITE, k, c)
}

/// An opaque colour pulled toward the night by `k`.
pub fn deeper(c: Color32, k: f32) -> Color32 {
    mix(PALETTE.sky_bottom, k, c)
}
