//! Where the title bar's caption buttons are, in physical client pixels,
//! for the window layer: the resize band stays off them, and on Windows the
//! maximize button answers as the system's own.

use std::sync::Mutex;

/// `[x, y, width, height]`.
type Area = [f64; 4];

struct Caption {
    buttons: Option<Area>,
    maximize: Option<Area>,
}

static CAPTION: Mutex<Caption> = Mutex::new(Caption { buttons: None, maximize: None });

fn area(rect: egui::Rect, ppp: f32) -> Area {
    let ppp = f64::from(ppp);
    [f64::from(rect.min.x) * ppp, f64::from(rect.min.y) * ppp, f64::from(rect.width()) * ppp, f64::from(rect.height()) * ppp]
}

fn inside((x, y): (f64, f64), [ax, ay, w, h]: Area) -> bool {
    x >= ax && x < ax + w && y >= ay && y < ay + h
}

/// The caption buttons as the title bar drew them this frame, in points.
pub fn set(buttons: Option<egui::Rect>, maximize: Option<egui::Rect>, ppp: f32) {
    let mut c = CAPTION.lock().unwrap_or_else(|e| e.into_inner());
    c.buttons = buttons.map(|r| area(r, ppp));
    c.maximize = maximize.map(|r| area(r, ppp));
}

/// `point`, in physical client pixels, is on a caption button.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn on_buttons(point: (f64, f64)) -> bool {
    CAPTION.lock().unwrap_or_else(|e| e.into_inner()).buttons.is_some_and(|a| inside(point, a))
}

/// `point`, in physical client pixels, is on the maximize button.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn on_maximize(point: (f64, f64)) -> bool {
    CAPTION.lock().unwrap_or_else(|e| e.into_inner()).maximize.is_some_and(|a| inside(point, a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn the_buttons_scale_to_physical_pixels() {
        let buttons = egui::Rect::from_min_size(pos2(100.0, 0.0), vec2(90.0, 24.0));
        let max = egui::Rect::from_min_size(pos2(130.0, 0.0), vec2(30.0, 24.0));
        set(Some(buttons), Some(max), 1.5);
        assert!(on_buttons((150.0, 0.0)));
        assert!(!on_buttons((149.0, 0.0)));
        assert!(on_buttons((284.0, 35.0)));
        assert!(!on_buttons((285.0, 10.0)));
        assert!(on_maximize((195.0, 10.0)));
        assert!(!on_maximize((240.0, 10.0)));
        set(None, None, 1.5);
        assert!(!on_buttons((150.0, 0.0)));
    }
}
