//! The app: which screen is up, and the moves between them.

use std::path::PathBuf;

use egui::{CentralPanel, Frame, Rect, Ui, UiBuilder, pos2};

use crate::Args;
use crate::drives::{self, Drive};
use crate::job::{Job, Outcome};
use crate::screens::{self, result::ResultView};
use crate::gloss;
use crate::theme::PALETTE as P;
use crate::screens::sidebar::{self, Sidebar};
use crate::screens::titlebar::{self, Bar, BarAction, Chrome};

pub enum Screen {
    Home,
    Scanning(Box<screens::scanning::State>),
    Result(Box<ResultView>),
    Failed { path: PathBuf, message: String },
}

/// What a screen asks the app to do.
pub enum Action {
    Scan(PathBuf),
    Home,
    /// Ask for the access a full scan needs: start again elevated (Windows
    /// UAC), or open the Full Disk Access settings (macOS).
    Elevate,
}

pub struct App {
    screen: Screen,
    pub drives: Vec<Drive>,
    pub admin: bool,
    /// The "restart as administrator" offer shows on the home screen.
    pub offer_elevate: bool,
    /// When the home screen last appeared, for its entrance.
    pub home_born: f64,
    /// Command line picks applied to the first result.
    pending: Option<Args>,
    chrome: Chrome,
}

impl App {
    pub fn new(ctx: &egui::Context, args: Args) -> App {
        let mut app = App {
            screen: Screen::Home,
            drives: drives::list(),
            admin: drives::is_admin(),
            offer_elevate: false,
            home_born: 0.0,
            pending: None,
            chrome: args.chrome.unwrap_or_else(Chrome::native),
        };
        app.offer_elevate = drives::needs_access(app.admin) || args.show_elevate;
        if let Some(n) = args.demo {
            app.screen = Screen::Scanning(Box::new(screens::scanning::State::new(Job::demo(n, ctx.clone()))));
        } else if let Some(path) = args.scan.clone() {
            app.start(path, ctx);
        }
        app.pending = Some(args);
        app
    }

    fn start(&mut self, path: PathBuf, ctx: &egui::Context) {
        let expected = self.drives.iter().find(|d| d.path == path).map(|d| d.total.saturating_sub(d.free));
        let mut job = Job::start(path, ctx.clone());
        job.expected = expected;
        self.screen = Screen::Scanning(Box::new(screens::scanning::State::new(job)));
    }

    fn act(&mut self, action: Action, ui: &Ui) {
        match action {
            Action::Scan(path) => self.start(path, ui.ctx()),
            Action::Elevate => {
                if cfg!(target_os = "macos") {
                    crate::shell::open_full_disk_access();
                } else if crate::shell::relaunch_elevated() {
                    std::process::exit(0);
                }
                // Refused at the UAC prompt: stay as is, no error.
            }
            Action::Home => {
                self.drives = drives::list();
                self.home_born = ui.input(|i| i.time);
                self.screen = Screen::Home;
            }
        }
    }
}

impl App {
    /// The folder the result shows, once a scan is done.
    #[cfg_attr(not(feature = "shot"), allow(dead_code))]
    pub fn focus(&self) -> Option<std::path::PathBuf> {
        match &self.screen {
            Screen::Result(view) => Some(view.focus_path()),
            _ => None,
        }
    }

    /// One frame of the whole window.
    pub fn frame(&mut self, ui: &mut Ui) {
        // A finished scan moves to its result.
        if let Screen::Scanning(state) = &mut self.screen
            && let Some(outcome) = state.job.take()
        {
            let path = state.job.path.clone();
            self.screen = match outcome {
                Outcome::Cancelled => {
                    self.drives = drives::list();
                    self.home_born = ui.input(|i| i.time);
                    Screen::Home
                }
                Outcome::Done(loaded) => {
                    let tree = &loaded.scan.tree;
                    eprintln!("loaded {} nodes, tree heap {} MB", tree.len(), tree.heap_bytes() >> 20);
                    let mut view = ResultView::new(loaded, ui.input(|i| i.time));
                    if let Some(args) = self.pending.take() {
                        view.apply_args(&args);
                    }
                    Screen::Result(Box::new(view))
                }
                Outcome::Failed(message) => Screen::Failed { path, message },
            };
        }

        let mut action = None;
        let chrome = self.chrome;
        CentralPanel::default().frame(Frame::new()).show(ui, |ui| {
            let window = ui.max_rect();
            gloss::sky(ui.painter(), window);
            let top = Rect::from_min_max(window.min, pos2(window.max.x, window.min.y + chrome.height()));
            let full = Rect::from_min_max(pos2(window.min.x, top.max.y), window.max);
            let side = Rect::from_min_max(full.min, pos2(full.min.x + sidebar::WIDTH, full.max.y));
            let main = Rect::from_min_max(pos2(side.max.x, full.min.y), full.max);
            let (active, busy) = match &self.screen {
                Screen::Home => (None, false),
                Screen::Scanning(state) => (Some(state.job.path.as_path()), true),
                Screen::Result(view) => (Some(view.root()), false),
                Screen::Failed { path, .. } => (Some(path.as_path()), false),
            };
            let bar = Sidebar { drives: &self.drives, admin: self.admin, offer_elevate: self.offer_elevate, active, busy };
            // Each side clips to its own rect: egui merges shapes sharing a
            // clip rect into one primitive, and the sky must stay apart from
            // what changes above it.
            let mut sui = ui.new_child(UiBuilder::new().max_rect(side).id_salt("sidebar"));
            sui.set_clip_rect(side);
            let side_action = sidebar::show(&mut sui, side, &bar);
            let mut mui = ui.new_child(UiBuilder::new().max_rect(main).id_salt("main"));
            mui.set_clip_rect(main);
            let shown = match &mut self.screen {
                Screen::Home => screens::home::show(&mut mui, &self.drives, self.admin, self.home_born),
                Screen::Scanning(state) => screens::scanning::show(&mut mui, state),
                Screen::Result(view) => view.show(&mut mui),
                Screen::Failed { path, message } => screens::scanning::failed(&mut mui, path, message),
            };
            action = shown.or(side_action);

            let can_home = !busy && !matches!(self.screen, Screen::Home);
            let mut tui = ui.new_child(UiBuilder::new().max_rect(top).id_salt("titlebar"));
            tui.set_clip_rect(top);
            if let Some(BarAction::Home) = titlebar::show(&mut tui, top, &Bar { chrome, can_home }) {
                action = Some(Action::Home);
            }
            if !crate::window::system_edge() && !ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
                // No system frame draws the window's edge: a dark line
                // around it, and the glass catching light inside that.
                let p = ui.painter();
                p.rect_stroke(window, 0.0, egui::Stroke::new(1.0, P.ink), egui::StrokeKind::Inside);
                p.rect_stroke(window.shrink(1.0), 0.0, egui::Stroke::new(1.0, P.glass_edge), egui::StrokeKind::Inside);
            }
        });
        if let Some(action) = action {
            self.act(action, ui);
        }
    }
}
