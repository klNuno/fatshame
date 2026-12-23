//! Scanning: the drive's bar fills as the scan reads the disk, with the live
//! counts under it, and cancel.

use std::path::Path;
use std::sync::atomic::Ordering;

use egui::{Align2, Rect, Ui, UiBuilder, pos2, vec2};

use crate::app::Action;
use crate::i18n::t;
use crate::job::Job;
use crate::screens::home;
use crate::theme::{icons, pal, text};
use crate::widgets::{self, Ruler, font, semi};
use crate::{fmt, skin};

pub struct State {
    pub job: Job,
    /// The bar's level as drawn: it follows the scan's fraction within a few
    /// frames, so it never jumps.
    level: f32,
    last: Option<f64>,
    /// Cancel was asked: the screen stays until the scan thread ends, so a
    /// new scan never runs beside the old one.
    stopping: bool,
}

impl State {
    pub fn new(job: Job) -> State {
        State { job, level: 0.0, last: None, stopping: false }
    }
}

pub fn show(ui: &mut Ui, s: &mut State) -> Option<Action> {
    let now = ui.input(|i| i.time);
    let dt = s.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.25)) as f32;
    s.last = Some(now);
    let fraction = s.job.fraction();
    s.level += (fraction.unwrap_or(0.0) - s.level) * (1.0 - (-dt / 0.08).exp());
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));

    // The counts as they are now: they move from the first frame the engine
    // reports, with no easing to trail behind.
    let pr = &s.job.progress;
    let files = pr.files.load(Ordering::Relaxed);
    let dirs = pr.dirs.load(Ordering::Relaxed);
    let bytes = pr.bytes.load(Ordering::Relaxed);

    let c = pal();
    let full = ui.max_rect();
    let side = home::margin(full.width());
    let column = Rect::from_min_max(pos2(full.min.x + side, full.min.y + (full.height() * 0.085).clamp(20.0, 64.0)), pos2(full.max.x - side, full.max.y));
    let p = ui.painter().clone();
    let (before, after) = t().scanning.split_once("{name}").unwrap_or((t().scanning, ""));
    let big = semi(text::HERO);
    let mut ruler = Ruler::new(ui.ctx(), big.clone());
    let path = s.job.path.display().to_string();
    let room = column.width() - ruler.width(before) - ruler.width(after) - 4.0;
    let title = format!("{before}{}{after}", ruler.fit_end(&path, room));
    skin::halo_text(&p, column.min, Align2::LEFT_TOP, &title, big, c.fg);

    let bar = Rect::from_min_size(pos2(column.min.x, column.min.y + 68.0), vec2(column.width(), home::BAR));
    let span = match fraction {
        Some(_) => (0.0, s.level),
        // No way to tell how far: a piece slides along.
        None => {
            let x = (now * 0.45).fract() as f32 * 1.25;
            (x - 0.25, x)
        }
    };
    skin::tank(&p, bar, span, c.used, 0.0);
    if let Some(f) = fraction {
        let says = format!("{} %", (f * 100.0).floor() as u32);
        let size = semi(text::LABEL);
        if bar.width() * s.level > 28.0 + widgets::text_width(ui.ctx(), &says, size.clone()) {
            skin::tank_text(&p, pos2(bar.min.x + 18.0, bar.center().y), Align2::LEFT_CENTER, &says, size);
        }
    }

    // The counts, in columns that keep their place as digits come.
    let stats = [(t().files, fmt::count(files)), (t().folders, fmt::count(dirs)), (t().size, fmt::bytes(bytes)), (t().elapsed, fmt::duration(s.job.elapsed()))];
    let step = (column.width() / stats.len() as f32).min(190.0);
    let y = bar.max.y + 32.0;
    for (i, (label, value)) in stats.iter().enumerate() {
        let x = column.min.x + i as f32 * step;
        skin::halo_text(&p, pos2(x, y), Align2::LEFT_TOP, value, semi(text::TITLE + 3.0), c.fg);
        skin::halo_text(&p, pos2(x, y + 31.0), Align2::LEFT_TOP, label, font(text::BODY), c.muted);
    }

    let below = Rect::from_min_size(pos2(column.min.x, y + 84.0), vec2(column.width(), 36.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(below));
    if s.stopping {
        child.disable();
    }
    let label = if s.stopping { t().stopping } else { t().cancel };
    let cancel = widgets::button(&mut child, label, Some(icons::close), None);
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if !s.stopping && (cancel.clicked() || esc) {
        s.job.cancel();
        s.stopping = true;
    }
    // The app moves on once the thread ended (`Outcome::Cancelled`).
    None
}

pub fn failed(ui: &mut Ui, path: &Path, message: &str) -> Option<Action> {
    let c = pal();
    let full = ui.max_rect();
    let side = home::margin(full.width());
    let card = Rect::from_min_size(full.min + vec2(side, (full.height() * 0.085).clamp(20.0, 64.0)), vec2((full.width() - 2.0 * side).min(620.0), 230.0));
    let p = ui.painter().clone();
    skin::panel(&p, card, c.panel);
    let (x, w) = (card.min.x + 28.0, card.width() - 56.0);
    p.text(pos2(x, card.min.y + 26.0), Align2::LEFT_TOP, t().scan_failed, semi(text::TITLE + 3.0), c.fg);
    let quiet = font(text::LABEL);
    let path = Ruler::new(ui.ctx(), quiet.clone()).fit_end(&path.display().to_string(), w);
    p.text(pos2(x, card.min.y + 66.0), Align2::LEFT_TOP, path, quiet, c.muted);
    p.galley(pos2(x, card.min.y + 98.0), p.layout(message.to_owned(), font(text::BODY), c.danger, w), c.danger);
    let r = Rect::from_min_size(pos2(x, card.max.y - 60.0), vec2(w, 36.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(r));
    widgets::button(&mut child, t().back, None, None).clicked().then_some(Action::Home)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::job::Outcome;

    #[test]
    fn cancel_stays_on_screen_while_the_scan_thread_runs() {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let release = Arc::new(AtomicBool::new(false));
        let r = release.clone();
        let job = Job::spawn("/x".into(), ctx.clone(), move |_| {
            while !r.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Outcome::Failed("scan cancelled".into())
        });
        let mut state = State::new(job);
        let esc = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        let mut action = None;
        let mut out = ctx.run_ui(esc, |ui| action = show(ui, &mut state));
        out.textures_delta.clear();
        assert!(state.job.progress.cancelled(), "Esc did not cancel");
        let left = action.is_some();
        release.store(true, Ordering::SeqCst);
        assert!(!left, "left the scanning screen while its scan thread still runs");
    }

    #[test]
    fn the_counts_show_the_real_values_on_the_first_frame() {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let release = Arc::new(AtomicBool::new(false));
        let r = release.clone();
        let job = Job::spawn("/x".into(), ctx.clone(), move |p| {
            p.files.store(123_456, Ordering::Relaxed);
            while !r.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Outcome::Failed("done".into())
        });
        while job.progress.files.load(Ordering::Relaxed) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut state = State::new(job);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            show(ui, &mut state);
        });
        release.store(true, Ordering::SeqCst);
        let want = fmt::count(123_456);
        let shown = out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text() == want,
            _ => false,
        });
        out.textures_delta.clear();
        assert!(shown, "the first frame does not show {want}");
    }

    #[test]
    fn everything_fits_in_the_smallest_window() {
        let ctx = egui::Context::default();
        crate::theme::fonts::install(&ctx);
        let release = Arc::new(AtomicBool::new(false));
        let r = release.clone();
        let job = Job::spawn("/x".into(), ctx.clone(), move |_| {
            while !r.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Outcome::Failed("done".into())
        });
        let mut state = State::new(job);
        // The smallest window, less the title bar.
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 480.0 - crate::screens::titlebar::Chrome::Caption.height()));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            show(ui, &mut state);
        });
        release.store(true, Ordering::SeqCst);
        let texts: Vec<_> = out.shapes.iter().filter(|s| matches!(s.shape, egui::Shape::Text(_))).map(|s| s.shape.visual_bounding_rect()).collect();
        out.textures_delta.clear();
        assert!(texts.len() > 5);
        for r in texts {
            assert!(screen.contains_rect(r), "{r:?} leaves {screen:?}");
        }
    }
}
