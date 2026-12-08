//! Scanning: a glass sphere fills as the scan reads the disk, with the live
//! counts under it, and cancel.

use std::path::Path;
use std::sync::atomic::Ordering;

use egui::{Align2, Rect, Ui, UiBuilder, pos2, vec2};

use crate::app::Action;
use crate::fmt;
use crate::gloss;
use crate::i18n::t;
use crate::job::Job;
use crate::theme::{PALETTE as P, icons, text};
use crate::widgets::{self, ButtonKind, font};

pub struct State {
    pub job: Job,
    /// The sphere's level as drawn: it follows the scan's fraction within a
    /// few frames, so it never jumps.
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
    let target = fraction.unwrap_or(0.38 + 0.04 * (now as f32 * 0.9).sin());
    s.level += (target - s.level) * (1.0 - (-dt / 0.08).exp());
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));

    // The counts as they are now: they move from the first frame the engine
    // reports, with no easing to trail behind.
    let pr = &s.job.progress;
    let files = pr.files.load(Ordering::Relaxed);
    let dirs = pr.dirs.load(Ordering::Relaxed);
    let bytes = pr.bytes.load(Ordering::Relaxed);

    let full = ui.max_rect();
    let p = ui.painter().clone();
    // Everything under the sphere takes BELOW points: the sphere gets what is
    // left, so the cancel button stays in the window at the smallest size.
    const BELOW: f32 = 286.0;
    let r = ((full.height() - 48.0 - BELOW) * 0.5).clamp(56.0, 190.0).min(full.width() * 0.3);
    let top = full.min.y + ((full.height() - 2.0 * r - BELOW) * 0.45).max(16.0);
    let c = pos2(full.center().x, top + r);
    gloss::sphere(&p, c, r, s.level, P.liquid, now as f32);
    if let Some(f) = fraction {
        let pct = format!("{}", (f * 100.0).floor() as u32);
        let size = r * 0.42;
        let nr = widgets::heavy_on_color(&p, c + vec2(-size * 0.12, 0.0), Align2::CENTER_CENTER, &pct, size, P.fg);
        widgets::heavy_on_color(&p, pos2(nr.max.x + 3.0, nr.min.y + size * 0.2), Align2::LEFT_TOP, "%", size * 0.42, P.fg);
    }

    let y = c.y + r + 34.0;
    widgets::heavy(&p, pos2(c.x, y), Align2::CENTER_TOP, &fmt::count(files), text::GIANT, P.fg);
    p.text(pos2(c.x, y + 64.0), Align2::CENTER_TOP, t().files, font(text::LABEL), P.fg_muted);

    let stats = [(t().folders, fmt::count(dirs)), (t().size, fmt::bytes(bytes)), (t().elapsed, fmt::duration(s.job.elapsed()))];
    let sw = 160.0;
    let sy = y + 104.0;
    for (i, (label, value)) in stats.iter().enumerate() {
        let x = c.x + (i as f32 - 1.0) * sw;
        widgets::heavy(&p, pos2(x, sy), Align2::CENTER_TOP, value, text::TITLE + 2.0, P.fg);
        p.text(pos2(x, sy + 30.0), Align2::CENTER_TOP, *label, font(text::SMALL + 0.5), P.fg_subtle);
    }
    let path = s.job.path.display().to_string();
    p.text(pos2(c.x, sy + 70.0), Align2::CENTER_TOP, format!("{} {}", t().scanning, path), font(text::BODY), P.fg_muted);

    let br = Rect::from_center_size(pos2(c.x, sy + 124.0), vec2(200.0, 36.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(br).layout(egui::Layout::top_down(egui::Align::Center)));
    if s.stopping {
        child.disable();
    }
    let label = if s.stopping { t().stopping } else { t().cancel };
    let cancel = widgets::button(&mut child, ButtonKind::Glass, label, Some(icons::close));
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if !s.stopping && (cancel.clicked() || esc) {
        s.job.cancel();
        s.stopping = true;
    }
    // The app moves on once the thread ended (`Outcome::Cancelled`).
    None
}

pub fn failed(ui: &mut Ui, path: &Path, message: &str) -> Option<Action> {
    let full = ui.max_rect();
    let card = Rect::from_center_size(full.center(), vec2((full.width() - 80.0).min(560.0), 230.0));
    let p = ui.painter().clone();
    gloss::glass(&p, card, widgets::CARD_RADIUS, P.glass, P.glass_edge);
    let x = card.min.x + 28.0;
    widgets::heavy(&p, pos2(x, card.min.y + 28.0), Align2::LEFT_TOP, t().scan_failed, text::TITLE + 4.0, P.fg);
    p.text(pos2(x, card.min.y + 70.0), Align2::LEFT_TOP, path.display().to_string(), font(text::LABEL), P.fg_muted);
    let g = p.layout(message.to_owned(), font(text::BODY), P.danger, card.width() - 56.0);
    p.galley(pos2(x, card.min.y + 100.0), g, P.danger);
    let r = Rect::from_min_size(pos2(x, card.max.y - 64.0), vec2(200.0, 36.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if widgets::button(&mut child, ButtonKind::Glass, t().back, Some(icons::back)).clicked() {
        return Some(Action::Home);
    }
    None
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
        // The smallest window, less the sidebar.
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0 - crate::screens::sidebar::WIDTH, 480.0));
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
