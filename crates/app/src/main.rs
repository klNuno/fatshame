#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! fatshame: see what fills your disk.

mod app;
mod category;
mod drives;
mod fmt;
mod i18n;
mod job;
mod screens;
mod shell;
mod theme;
mod widgets;
mod window;

use std::path::PathBuf;

/// What the command line asks for. Hidden flags, for captures and benchmarks:
/// `--scan <path>` starts on a scan, `--demo <nodes>` on a synthetic tree,
/// `--lang en|fr` forces the language.
#[derive(Default)]
pub struct Args {
    pub scan: Option<PathBuf>,
    pub demo: Option<usize>,
    pub lang: Option<String>,
    pub select: Option<String>,
    pub zoom: Option<String>,
    pub tab: Option<String>,
    /// Shows the "restart as administrator" offer on any OS, for captures.
    pub show_elevate: bool,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().map(|v| v.to_string_lossy().into_owned());
        match a.to_str() {
            Some("--scan") => args.scan = it.next().map(PathBuf::from),
            Some("--demo") => args.demo = value().and_then(|v| v.parse().ok()),
            Some("--lang") => args.lang = value(),
            Some("--select") => args.select = value(),
            Some("--zoom") => args.zoom = value(),
            Some("--tab") => args.tab = value(),
            Some("--show-elevate") => args.show_elevate = true,
            _ => {}
        }
    }
    args
}

fn main() {
    let args = parse_args();
    i18n::init(args.lang.as_deref());
    let viewport = egui::ViewportBuilder::default()
        .with_title("fatshame")
        .with_app_id("fatshame")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([760.0, 480.0])
        .with_icon(std::sync::Arc::new(egui::IconData {
            rgba: include_bytes!("../assets/icon-64.rgba").to_vec(),
            width: 64,
            height: 64,
        }));
    let started = window::run(
        viewport,
        Box::new(move |ctx| {
            theme::fonts::install(ctx);
            theme::style::apply(ctx);
            app::App::new(ctx, args)
        }),
    );
    if let Err(e) = started {
        eprintln!("fatshame: {e}");
        std::process::exit(1);
    }
}
