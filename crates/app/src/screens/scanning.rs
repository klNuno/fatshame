//! Scanning: live counters while the scan runs on its thread, and cancel.

use std::path::Path;
use std::sync::atomic::Ordering;

use egui::{Align2, CornerRadius, Rect, Ui, UiBuilder, pos2, vec2};

use crate::app::Action;
use crate::fmt;
use crate::i18n::t;
use crate::job::Job;
use crate::theme::{CATEGORY, PALETTE as P, icons, text};
use crate::widgets::{self, ButtonKind, font};

pub struct State {
    pub job: Job,
    /// The counters as shown: they ease toward the real ones.
    shown: [f64; 3],
    /// Cancel was asked: the screen stays until the scan thread ends, so a
    /// new scan never runs beside the old one.
    stopping: bool,
}

impl State {
    pub fn new(job: Job) -> State {
        State { job, shown: [0.0; 3], stopping: false }
    }
}

const COLS: usize = 28;
const ROWS: usize = 4;

pub fn show(ui: &mut Ui, s: &mut State) -> Option<Action> {
    let p = &s.job.progress;
    let real = [
        p.files.load(Ordering::Relaxed) as f64,
        p.dirs.load(Ordering::Relaxed) as f64,
        p.bytes.load(Ordering::Relaxed) as f64,
    ];
    let dt = ui.input(|i| i.stable_dt).min(0.1) as f64;
    let k = 1.0 - (-dt * 10.0).exp();
    for (shown, real) in s.shown.iter_mut().zip(real) {
        *shown += (real - *shown) * k;
        if (real - *shown).abs() < 1.0 {
            *shown = real;
        }
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));

    let full = ui.max_rect();
    let c = full.center();
    let painter = ui.painter().clone();
    let now = ui.input(|i| i.time) as f32;

    // A mosaic of small tiles in the category colours: a wave runs through it
    // while the scan fills the tree.
    let cell = 14.0;
    let gap = 4.0;
    let mw = COLS as f32 * (cell + gap) - gap;
    let top = c.y - 170.0;
    for r in 0..ROWS {
        for col in 0..COLS {
            let i = r * COLS + col;
            let phase = col as f32 * 0.32 + r as f32 * 0.55 - now * 3.2;
            let lit = (phase.sin() * 0.5 + 0.5).powf(3.0);
            let color = CATEGORY[(i * 7 + r) % (CATEGORY.len() - 1)];
            let x = c.x - mw * 0.5 + col as f32 * (cell + gap);
            let y = top + r as f32 * (cell + gap);
            let rect = Rect::from_min_size(pos2(x, y), vec2(cell, cell));
            painter.rect_filled(rect, CornerRadius::same(3), P.bg_muted);
            painter.rect_filled(rect, CornerRadius::same(3), widgets::with_alpha(color, 0.12 + 0.88 * lit));
        }
    }

    // The file count, big.
    let files_y = top + ROWS as f32 * (cell + gap) + 28.0;
    let files = fmt::count(s.shown[0].round() as u64);
    widgets::heavy(&painter, pos2(c.x, files_y), Align2::CENTER_TOP, &files, text::GIANT + 8.0, P.fg);
    painter.text(pos2(c.x, files_y + 74.0), Align2::CENTER_TOP, t().files, font(text::LABEL), P.fg_muted);

    // Folders, size, time.
    let stats = [
        (t().folders, fmt::count(s.shown[1].round() as u64)),
        (t().size, fmt::bytes(s.shown[2].round() as u64)),
        (t().elapsed, fmt::duration(s.job.elapsed())),
    ];
    let sw = 170.0;
    let sy = files_y + 118.0;
    for (i, (label, value)) in stats.iter().enumerate() {
        let x = c.x + (i as f32 - 1.0) * sw;
        widgets::heavy(&painter, pos2(x, sy), Align2::CENTER_TOP, value, text::TITLE + 2.0, P.fg);
        painter.text(pos2(x, sy + 30.0), Align2::CENTER_TOP, *label, font(text::SMALL + 0.5), P.fg_subtle);
    }
    let path = s.job.path.display().to_string();
    painter.text(
        pos2(c.x, sy + 74.0),
        Align2::CENTER_TOP,
        format!("{} {}", t().scanning, path),
        font(text::BODY),
        P.fg_muted,
    );

    let bw = 120.0;
    let r = Rect::from_center_size(pos2(c.x, sy + 132.0), vec2(bw, 34.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Center)));
    if s.stopping {
        child.disable();
    }
    let label = if s.stopping { t().stopping } else { t().cancel };
    let cancel = widgets::button(&mut child, ButtonKind::Ghost, label, Some(icons::close));
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if !s.stopping && (cancel.clicked() || esc) {
        s.job.cancel();
        s.stopping = true;
    }
    // The app moves on once the thread ended (`Outcome::Cancelled`).
    None
}

pub fn failed(ui: &mut Ui, path: &Path, message: &str) -> Option<Action> {
    let c = ui.max_rect().center();
    let p = ui.painter().clone();
    widgets::heavy(&p, c - vec2(0.0, 60.0), Align2::CENTER_BOTTOM, t().scan_failed, text::HERO, P.fg);
    p.text(c - vec2(0.0, 40.0), Align2::CENTER_TOP, path.display().to_string(), font(text::LABEL), P.fg_muted);
    p.text(c - vec2(0.0, 14.0), Align2::CENTER_TOP, message, font(text::BODY), P.danger);
    let r = Rect::from_center_size(c + vec2(0.0, 40.0), vec2(140.0, 34.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Center)));
    if widgets::button(&mut child, ButtonKind::Ghost, t().back, Some(icons::back)).clicked() {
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
}
