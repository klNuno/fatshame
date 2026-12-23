//! Design tokens of the two themes: the dark base, and OG, Frutiger Aero:
//! a sky and grass wallpaper, frosted white glass and glossy gel colours.

pub mod fonts;
pub mod icons;
pub mod style;

use std::cell::Cell;

use egui::Color32;

use crate::category::Category;

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// `rgb` at `a` of 255, premultiplied.
const fn tint(rgb: u32, a: u8) -> Color32 {
    let k = a as u32;
    Color32::from_rgba_premultiplied(
        (((rgb >> 16) & 0xff) * k / 255) as u8,
        (((rgb >> 8) & 0xff) * k / 255) as u8,
        ((rgb & 0xff) * k / 255) as u8,
        a,
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Base,
    Og,
}

impl Theme {
    pub fn key(self) -> &'static str {
        match self {
            Theme::Base => "base",
            Theme::Og => "og",
        }
    }

    pub fn from_key(s: &str) -> Option<Theme> {
        [Theme::Base, Theme::Og].into_iter().find(|t| t.key() == s)
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Theme::Base => &BASE,
            Theme::Og => &OG,
        }
    }
}

thread_local! {
    /// Only the UI thread paints.
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::Base) };
}

pub fn current() -> Theme {
    CURRENT.get()
}

pub fn og() -> bool {
    current() == Theme::Og
}

/// The colours of the theme in use.
pub fn pal() -> &'static Palette {
    current().palette()
}

/// Paints with `theme`'s looks whatever the one in use.
pub fn painting_as(theme: Theme, paint: impl FnOnce()) {
    let was = CURRENT.replace(theme);
    paint();
    CURRENT.set(was);
}

/// Switches the theme: what is painted next, and egui's own style.
pub fn set(ctx: &egui::Context, theme: Theme) {
    CURRENT.set(theme);
    style::apply(ctx);
    if theme == Theme::Base {
        crate::skin::forget_wallpaper(ctx);
    }
}

pub struct Palette {
    /// Behind everything, where no wallpaper shows.
    pub bg: Color32,
    /// The map and the list lie on it; over frosted glass in OG.
    pub panel: Color32,
    /// The ground of the map, under its tiles.
    pub map: Color32,
    /// A folder on the map, by depth.
    pub folder: [Color32; 3],
    /// Raised or lit: the drive in view, a card, a button at rest.
    pub card: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub subtle: Color32,
    pub accent: Color32,
    /// The row of the folder in view.
    pub row_on: Color32,
    /// The empty part of a gauge, and what fills it.
    pub track: Color32,
    pub gauge: Color32,
    /// How full a drive is: the one in view, the others, and past 90 %.
    pub used: Color32,
    pub used_idle: Color32,
    pub full: Color32,
    pub full_bar: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub popup: Color32,
    pub popup_line: Color32,
    /// Text on a coloured tile, and its light or dark edge.
    pub on_tile: Color32,
    pub on_tile_edge: Color32,
    /// The stripes of what is too small to show.
    pub stripe: [Color32; 2],
    /// The outline of the item pointed at or selected.
    pub ring: Color32,
    /// Panels, and small things on them.
    pub radius: f32,
    pub tile_radius: f32,
    pub category: [Color32; Category::COUNT],
}

pub static BASE: Palette = Palette {
    bg: hex(0x09090b),
    panel: hex(0x131316),
    map: hex(0x131316),
    folder: [hex(0x1c1c1f), hex(0x27272a), hex(0x303033)],
    card: hex(0x1c1c1f),
    hover: hex(0x252528),
    line: hex(0x27272a),
    fg: hex(0xfafafa),
    muted: hex(0xa1a1aa),
    subtle: hex(0x7d7d87),
    accent: hex(0x8b5cf6),
    row_on: tint(0x8b5cf6, 82),
    track: hex(0x27272a),
    gauge: hex(0xa1a1aa),
    used: hex(0x8b5cf6),
    used_idle: hex(0x7d7d87),
    full: hex(0xe5574f),
    full_bar: hex(0xc8443d),
    danger: hex(0xc8443d),
    warning: hex(0xe8b04a),
    popup: hex(0x1c1c1f),
    popup_line: hex(0x3a3a40),
    on_tile: hex(0xffffff),
    on_tile_edge: tint(0x000000, 70),
    stripe: [hex(0x2b2b30), hex(0x212125)],
    ring: hex(0xffffff),
    radius: 6.0,
    tile_radius: 2.0,
    category: [
        hex(0xb4446b), // video
        hex(0x1c7e92), // image
        hex(0x996d1c), // audio
        hex(0x2f62ac), // archive
        hex(0x7e57c1), // code
        hex(0x277a55), // executable
        hex(0xb45b2e), // document
        hex(0x495366), // system
        hex(0x46474d), // other
    ],
};

pub static OG: Palette = Palette {
    bg: hex(0x7cc8f2),
    panel: tint(0xffffff, 148),
    map: tint(0xffffff, 102),
    folder: [tint(0xffffff, 107), tint(0xffffff, 107), tint(0xffffff, 107)],
    card: tint(0xffffff, 168),
    hover: tint(0xffffff, 191),
    line: tint(0xffffff, 217),
    fg: hex(0x0b2f4e),
    muted: hex(0x2c5877),
    subtle: hex(0x426b88),
    accent: hex(0x0a84d6),
    row_on: tint(0xb4e2ff, 204),
    track: tint(0x09426e, 41),
    gauge: hex(0x2f9fe4),
    used: hex(0x52bf23),
    used_idle: hex(0x52bf23),
    full: hex(0xe04a28),
    full_bar: hex(0xe04a28),
    danger: hex(0xc8321a),
    warning: hex(0x9a4b00),
    popup: hex(0xf2f9fe),
    popup_line: hex(0x8fbfdd),
    on_tile: hex(0x03101c),
    on_tile_edge: tint(0xffffff, 150),
    stripe: [tint(0xffffff, 191), tint(0x8cb9d7, 140)],
    ring: hex(0xffffff),
    radius: 7.0,
    tile_radius: 4.0,
    category: [
        hex(0xed4f8d), // video
        hex(0x00bad1), // image
        hex(0xeba42c), // audio
        hex(0x2288e8), // archive
        hex(0xa070ea), // code
        hex(0x45ba50), // executable
        hex(0xf47b31), // document
        hex(0x6a8cab), // system
        hex(0x88949d), // other
    ],
};

/// Motion timings, in seconds.
pub mod motion {
    pub const ZOOM: f32 = 0.26;
    pub const HOVER: f32 = 0.10;
}

/// Text sizes, in points.
pub mod text {
    pub const SMALL: f32 = 12.0;
    pub const LIST: f32 = 12.5;
    pub const BODY: f32 = 13.5;
    pub const LABEL: f32 = 15.0;
    pub const TITLE: f32 = 19.0;
    pub const HERO: f32 = 28.0;
}

/// `color-mix(in srgb, a p, b)` for two opaque colours.
pub fn mix(a: Color32, p: f32, b: Color32) -> Color32 {
    let ch = |x: u8, y: u8| (x as f32 * p + y as f32 * (1.0 - p)).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contrast ratio of two opaque colours (WCAG).
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (x, y) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (x + 0.05) / (y + 0.05)
    }

    #[test]
    fn names_read_on_every_colour_of_both_themes() {
        for p in [&BASE, &OG] {
            for (i, &c) in p.category.iter().enumerate() {
                // OG text lies on gel, at its darkest under the middle.
                let c = if std::ptr::eq(p, &OG) { crate::skin::gel(c, 0.44)[2].1 } else { c };
                let k = contrast(p.on_tile, c);
                assert!(k >= 4.5, "category {i}: {k:.1}");
            }
            assert!(contrast(p.fg, p.popup) >= 7.0 && contrast(p.muted, p.popup) >= 4.5);
        }
        assert!(contrast(BASE.muted, BASE.panel) >= 4.5 && contrast(BASE.subtle, BASE.panel) >= 4.0);
    }
}
