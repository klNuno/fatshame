//! Design tokens: palette, category colours, radii, spacing and motion.
//! Adapted from accshift (MIT), https://github.com/klNuno/accshift
//! (the glass-dark theme of `accshift-theme` and its root tokens).

pub mod fonts;
pub mod icons;
pub mod style;

use egui::Color32;

use crate::category::Category;

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The glass-dark colours, plus the accent and the folder tint.
pub struct Palette {
    pub bg: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_muted: Color32,
    pub bg_elevated: Color32,
    pub fg: Color32,
    pub fg_muted: Color32,
    pub fg_subtle: Color32,
    pub border: Color32,
    pub danger: Color32,
    pub warning: Color32,
    /// Light violet, kept for the primary action and the selection.
    pub accent: Color32,
    pub accent_fg: Color32,
    /// The selected row's fill: the accent at low opacity.
    pub selection: Color32,
    pub folder: Color32,
    /// The size bars of the table, on a card.
    pub bar: Color32,
    pub bar_track: Color32,
}

pub const PALETTE: Palette = Palette {
    bg: hex(0x050508),
    bg_card: hex(0x131318),
    bg_card_hover: hex(0x1b1b22),
    bg_muted: hex(0x17171e),
    bg_elevated: hex(0x2a2a34),
    fg: hex(0xf4f4f6),
    fg_muted: hex(0xaeaeba),
    fg_subtle: hex(0x7c7c88),
    border: hex(0x2c2c36),
    danger: hex(0xef4444),
    warning: hex(0xeab308),
    accent: hex(0xa78bfa),
    accent_fg: hex(0x140f24),
    // color-mix(in srgb, accent 20%, bg-card)
    selection: hex(0x312b45),
    folder: hex(0xe9b949),
    bar: hex(0x8d8d9c),
    bar_track: hex(0x22222b),
};

/// One colour per file category, tuned to sit on the dark background.
pub const CATEGORY: [Color32; Category::COUNT] = [
    hex(0xee6f68), // video
    hex(0x3cc4b0), // image
    hex(0xefb44a), // audio
    hex(0xe27cb3), // archive
    hex(0x58a6ee), // code
    hex(0x96cc5a), // executable
    hex(0xdcc497), // document
    hex(0x8790a6), // system
    hex(0x5f5f70), // other
];

/// Corner radii, in points.
pub mod radius {
    pub const SM: u8 = 4;
    pub const MD: u8 = 8;
    pub const LG: u8 = 12;
}

/// Spacing steps, in points.
pub mod space {
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
}

/// Motion timings, in seconds.
pub mod motion {
    pub const CARD_ENTRANCE: f32 = 0.26;
    pub const PAGE_ENTRANCE: f32 = 0.20;
    pub const HOVER: f32 = 0.12;
}

/// Text sizes, in points.
pub mod text {
    pub const SMALL: f32 = 12.0;
    pub const BODY: f32 = 13.5;
    pub const LABEL: f32 = 15.0;
    pub const TITLE: f32 = 20.0;
    pub const HERO: f32 = 34.0;
    pub const GIANT: f32 = 56.0;
}

/// `color-mix(in srgb, a p, b)` for two opaque colours, as accshift's Rgba::mix.
pub fn mix(a: Color32, p: f32, b: Color32) -> Color32 {
    let q = 1.0 - p;
    let ch = |x: u8, y: u8| (x as f32 * p + y as f32 * q).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}
