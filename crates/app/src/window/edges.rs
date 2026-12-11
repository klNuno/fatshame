//! Adapted from accshift (MIT), https://github.com/klNuno/accshift
//!
//! The resize band along the edges of the borderless window on Linux. No
//! window manager draws one around an undecorated window on Wayland (and
//! many do not on X11), so the runner hit-tests the pointer here, shows the
//! matching cursor and hands a press to the compositor's interactive resize.
//! Windows has its own band in [`super::frame`]; macOS keeps its native
//! frame.

use egui_winit::winit::window::ResizeDirection;

/// The band's width in points.
pub const BAND: f64 = 6.0;

/// The edge or corner at `pointer`, both in the window's physical pixels,
/// with a band `band` physical pixels wide. Corners take the band of both
/// sides.
pub fn hit(pointer: (f64, f64), size: (f64, f64), band: f64) -> Option<ResizeDirection> {
    let (x, y) = pointer;
    let (w, h) = size;
    if x < 0.0 || y < 0.0 || x >= w || y >= h {
        return None;
    }
    let west = x < band;
    let east = x >= w - band;
    let north = y < band;
    let south = y >= h - band;
    Some(match (north, south, west, east) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::NorthEast,
        (_, true, true, _) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::North,
        (_, true, ..) => ResizeDirection::South,
        (.., true, _) => ResizeDirection::West,
        (.., true) => ResizeDirection::East,
        _ => return None,
    })
}

/// The cursor shown over an edge.
pub fn cursor(edge: ResizeDirection) -> egui::CursorIcon {
    use egui::CursorIcon;
    match edge {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_take_both_bands_and_the_middle_is_free() {
        let size = (800.0, 600.0);
        assert_eq!(hit((2.0, 2.0), size, 6.0), Some(ResizeDirection::NorthWest));
        assert_eq!(hit((797.0, 599.0), size, 6.0), Some(ResizeDirection::SouthEast));
        assert_eq!(hit((400.0, 1.0), size, 6.0), Some(ResizeDirection::North));
        assert_eq!(hit((0.0, 300.0), size, 6.0), Some(ResizeDirection::West));
        assert_eq!(hit((400.0, 300.0), size, 6.0), None);
        assert_eq!(hit((800.0, 300.0), size, 6.0), None);
    }
}
