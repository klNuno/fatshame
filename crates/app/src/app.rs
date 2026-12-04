//! The app: which screen is up, and the moves between them.

use std::path::PathBuf;

use egui::{CentralPanel, Frame, Ui};

use crate::Args;
use crate::drives::{self, Drive};
use crate::job::{Job, Outcome};
use crate::screens::{self, result::ResultView};
use crate::theme::PALETTE as P;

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
    /// Start again elevated (Windows UAC), then quit.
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
        };
        app.offer_elevate = (cfg!(windows) && !app.admin) || args.show_elevate;
        if let Some(n) = args.demo {
            app.screen = Screen::Scanning(Box::new(screens::scanning::State::new(Job::demo(n, ctx.clone()))));
        } else if let Some(path) = args.scan.clone() {
            app.start(path, ctx);
        }
        app.pending = Some(args);
        app
    }

    fn start(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.screen = Screen::Scanning(Box::new(screens::scanning::State::new(Job::start(path, ctx.clone()))));
    }

    fn act(&mut self, action: Action, ui: &Ui) {
        match action {
            Action::Scan(path) => self.start(path, ui.ctx()),
            Action::Elevate => {
                // Refused at the UAC prompt: stay as is, no error.
                if crate::shell::relaunch_elevated() {
                    std::process::exit(0);
                }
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
        CentralPanel::default().frame(Frame::new().fill(P.bg)).show(ui, |ui| {
            action = match &mut self.screen {
                Screen::Home => screens::home::show(ui, &self.drives, self.admin, self.offer_elevate, self.home_born),
                Screen::Scanning(state) => screens::scanning::show(ui, state),
                Screen::Result(view) => view.show(ui),
                Screen::Failed { path, message } => screens::scanning::failed(ui, path, message),
            };
        });
        if let Some(action) = action {
            self.act(action, ui);
        }
    }
}
