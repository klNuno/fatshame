//! The app: which screen is up, and the moves between them.

use std::path::{Path, PathBuf};

use egui::{CentralPanel, Frame, Rect, Ui, UiBuilder, pos2};

use crate::drives::{self, Drive};
use crate::job::{Job, Outcome};
use crate::screens::home::Home;
use crate::screens::result::ResultView;
use crate::screens::titlebar::{self, Bar, BarAction, Chrome};
use crate::screens::{home, scanning};
use crate::settings::Settings;
use crate::theme::{self, pal};
use crate::{Args, i18n, shell, skin};

enum Screen {
    Home,
    Scanning(Box<scanning::State>),
    /// The result kept in `App::result`.
    Result,
    Failed { path: PathBuf, message: String },
}

/// What a screen asks the app to do.
#[derive(Debug)]
pub enum Action {
    /// Shows a folder: its result when that is the one kept, else a scan.
    Open(PathBuf),
    /// Asks for a folder, then scans it.
    Pick,
    /// Scans the folder of the result again.
    Rescan,
    Home,
    /// Ask for the access a full scan needs: start again elevated (Windows
    /// UAC), or open the Full Disk Access settings (macOS).
    Elevate,
}

pub struct App {
    screen: Screen,
    /// The last result: it stays while the drives show or another scan runs,
    /// until that scan ends.
    result: Option<Box<ResultView>>,
    /// The scan under way started from the result, and goes back there when
    /// cancelled.
    from_result: bool,
    /// The folders to open again once the rescan of the same folder ends.
    trail: Vec<String>,
    drives: Vec<Drive>,
    admin: bool,
    offer_elevate: bool,
    settings: Settings,
    /// Changed settings go to the disk; not from a capture, nor over what
    /// the command line set for this run.
    saves: bool,
    /// Command line picks applied to the first result.
    pending: Option<Args>,
    chrome: Chrome,
}

impl App {
    pub fn new(ctx: &egui::Context, args: Args, settings: Settings, saves: bool) -> App {
        theme::set(ctx, settings.theme);
        i18n::set(settings.lang);
        let admin = drives::is_admin();
        let mut app = App {
            screen: Screen::Home,
            result: None,
            from_result: false,
            trail: Vec::new(),
            drives: drives::list(),
            admin,
            offer_elevate: drives::needs_access(admin) || args.show_elevate,
            settings,
            saves,
            pending: None,
            chrome: args.chrome.unwrap_or_else(Chrome::native),
        };
        #[cfg(feature = "shot")]
        if !args.drives.is_empty() {
            app.drives = args.drives.clone();
        }
        if let Some(n) = args.demo {
            app.screen = Screen::Scanning(Box::new(scanning::State::new(Job::demo(n, ctx.clone()))));
        } else if let Some(path) = args.scan.clone() {
            app.start(path, ctx);
        }
        #[cfg(feature = "shot")]
        if let Some(file) = args.tree.clone() {
            app.screen = Screen::Scanning(Box::new(scanning::State::new(Job::listing(file, ctx.clone()))));
        }
        app.pending = Some(args);
        app
    }

    fn start(&mut self, path: PathBuf, ctx: &egui::Context) {
        let expected = self.drives.iter().find(|d| d.path == path).map(|d| d.total.saturating_sub(d.free));
        let mut job = Job::start(path, ctx.clone());
        job.expected = expected;
        self.from_result = matches!(self.screen, Screen::Result);
        self.screen = Screen::Scanning(Box::new(scanning::State::new(job)));
    }

    fn act(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Open(path) => match &mut self.result {
                Some(result) if result.root() == path => {
                    // The tab of the drive in view leads to its top; from
                    // the drives, the result is as it was left.
                    if matches!(self.screen, Screen::Result) {
                        result.home();
                    }
                    self.screen = Screen::Result;
                }
                _ => {
                    self.trail.clear();
                    self.start(path, ctx);
                }
            },
            Action::Pick => {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.trail.clear();
                    self.start(path, ctx);
                }
            }
            Action::Rescan => {
                if let Some(result) = &self.result {
                    let (path, trail) = (result.root().to_owned(), result.trail());
                    self.trail = trail;
                    self.start(path, ctx);
                }
            }
            Action::Elevate => {
                if cfg!(target_os = "macos") {
                    shell::open_full_disk_access();
                } else if shell::relaunch_elevated(self.root()) {
                    std::process::exit(0);
                }
                // Refused at the UAC prompt: stay as is, no error.
            }
            Action::Home => self.go_home(),
        }
        ctx.request_repaint();
    }

    fn go_home(&mut self) {
        self.drives = drives::list();
        self.screen = Screen::Home;
    }

    /// What the screen is about.
    fn root(&self) -> Option<&Path> {
        match &self.screen {
            Screen::Home => None,
            Screen::Scanning(state) => Some(&state.job.path),
            Screen::Result => self.result.as_ref().map(|r| r.root()),
            Screen::Failed { path, .. } => Some(path),
        }
    }

    /// The folder the result shows, once a scan is done.
    #[cfg_attr(not(feature = "shot"), allow(dead_code))]
    pub fn focus(&self) -> Option<PathBuf> {
        self.result.as_ref().filter(|_| matches!(self.screen, Screen::Result)).map(|r| r.focus_path())
    }

    /// A finished scan moves to its result.
    fn finish(&mut self) {
        let Screen::Scanning(state) = &mut self.screen else { return };
        let Some(outcome) = state.job.take() else { return };
        let path = state.job.path.clone();
        match outcome {
            Outcome::Cancelled if self.from_result => self.screen = Screen::Result,
            Outcome::Cancelled => self.go_home(),
            Outcome::Failed(message) => self.screen = Screen::Failed { path, message },
            Outcome::Done(loaded) => {
                let tree = &loaded.scan.tree;
                eprintln!("loaded {} nodes, tree heap {} MB", tree.len(), tree.heap_bytes() >> 20);
                let mut view = ResultView::new(loaded);
                view.follow(&std::mem::take(&mut self.trail));
                if let Some(args) = self.pending.take() {
                    view.apply_args(&args);
                }
                self.result = Some(Box::new(view));
                self.screen = Screen::Result;
            }
        }
    }

    /// One frame of the whole window.
    pub fn frame(&mut self, ui: &mut Ui) {
        self.finish();
        let mut action = None;
        let mut picked = None;
        CentralPanel::default().frame(Frame::new()).show(ui, |ui| {
            let window = ui.max_rect();
            skin::backdrop(ui.painter(), window);
            let top = Rect::from_min_max(window.min, pos2(window.max.x, window.min.y + self.chrome.height()));
            let main = Rect::from_min_max(pos2(window.min.x, top.max.y), window.max);
            // Each part clips to its own rect: egui merges shapes sharing a
            // clip rect into one primitive, and the backdrop must stay apart
            // from what changes above it.
            let mut mui = ui.new_child(UiBuilder::new().max_rect(main).id_salt("main"));
            mui.set_clip_rect(main);
            action = match &mut self.screen {
                Screen::Home => {
                    let kept = self.result.as_ref().map(|r| r.root());
                    home::show(&mut mui, &Home { drives: &self.drives, admin: self.admin, offer_elevate: self.offer_elevate, kept })
                }
                Screen::Scanning(state) => scanning::show(&mut mui, state),
                Screen::Result => match &mut self.result {
                    Some(result) => result.show(&mut mui, self.admin, self.offer_elevate),
                    None => Some(Action::Home),
                },
                Screen::Failed { path, message } => scanning::failed(&mut mui, path, message),
            };

            let mut tui = ui.new_child(UiBuilder::new().max_rect(top).id_salt("titlebar"));
            tui.set_clip_rect(top);
            let busy = matches!(self.screen, Screen::Scanning(_));
            let bar = Bar { chrome: self.chrome, drives: &self.drives, active: self.root(), busy, settings: self.settings };
            match titlebar::show(&mut tui, top, &bar) {
                Some(BarAction::Home) => action = Some(Action::Home),
                Some(BarAction::Open(path)) => action = Some(Action::Open(path)),
                Some(BarAction::Pick) => action = Some(Action::Pick),
                Some(BarAction::Set(settings)) => picked = Some(settings),
                None => {}
            }
            if !crate::window::system_edge() && !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
                // No system frame draws the window's edge.
                let line = if theme::og() { egui::Color32::from_rgb(0x2f, 0x6f, 0x9c) } else { pal().popup_line };
                ui.painter().rect_stroke(window, 0.0, egui::Stroke::new(1.0, line), egui::StrokeKind::Inside);
            }
        });
        let ctx = ui.ctx().clone();
        if let Some(settings) = picked {
            self.settings = settings;
            theme::set(&ctx, settings.theme);
            i18n::set(settings.lang);
            if self.saves {
                settings.save();
            }
            ctx.request_repaint();
        }
        if let Some(action) = action {
            self.act(action, &ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Runs frames until `ready`, at most ten seconds.
    fn run(app: &mut App, ctx: &egui::Context, ready: impl Fn(&App) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !ready(app) {
            assert!(Instant::now() < end, "the screen never came");
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn shows_result(app: &App) -> bool {
        matches!(app.screen, Screen::Result)
    }

    #[test]
    fn a_result_outlives_home_and_a_rescan_comes_back_to_its_folder() {
        let dir = std::env::temp_dir().join(format!("fatshame-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/b/file"), vec![1u8; 100_000]).unwrap();
        std::fs::write(dir.join("other"), vec![1u8; 100_000]).unwrap();
        let ctx = egui::Context::default();
        theme::fonts::install(&ctx);
        let mut app = App::new(&ctx, Args { scan: Some(dir.clone()), ..Default::default() }, Settings::default(), false);
        run(&mut app, &ctx, shows_result);
        app.result.as_mut().unwrap().follow(&["a".into(), "b".into()]);
        assert_eq!(app.focus(), Some(dir.join("a/b")));

        // Home and back: no scan, the same folder.
        app.act(Action::Home, &ctx);
        app.act(Action::Open(dir.clone()), &ctx);
        assert!(shows_result(&app), "opening the kept result scanned again");
        assert_eq!(app.focus(), Some(dir.join("a/b")));

        // Its own tab: the top, still no scan.
        app.act(Action::Open(dir.clone()), &ctx);
        assert!(shows_result(&app));
        assert_eq!(app.focus(), Some(dir.clone()));

        // A rescan ends where it started from.
        app.result.as_mut().unwrap().follow(&["a".into(), "b".into()]);
        app.act(Action::Rescan, &ctx);
        assert!(!shows_result(&app));
        run(&mut app, &ctx, shows_result);
        assert_eq!(app.focus(), Some(dir.join("a/b")));

        // A cancelled one leaves the result it started from.
        app.act(Action::Rescan, &ctx);
        if let Screen::Scanning(state) = &app.screen {
            state.job.cancel();
        }
        run(&mut app, &ctx, shows_result);
        assert_eq!(app.focus(), Some(dir.join("a/b")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
