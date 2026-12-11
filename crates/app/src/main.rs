#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! fatshame: see what fills your disk.

mod app;
mod category;
mod drives;
mod fmt;
mod gloss;
mod i18n;
mod job;
mod pack;
mod screens;
mod shell;
#[cfg(feature = "shot")]
mod shot;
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
    /// `--chrome mac|caption`: the title bar of another OS, for captures.
    pub chrome: Option<screens::titlebar::Chrome>,
    #[cfg(feature = "shot")]
    pub shot: Option<shot::Shot>,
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
            Some("--chrome") => {
                use screens::titlebar::Chrome;
                args.chrome = value().and_then(|v| match v.as_str() {
                    "mac" => Some(Chrome::Mac),
                    "caption" => Some(Chrome::Caption),
                    _ => None,
                });
            }
            #[cfg(feature = "shot")]
            Some(flag @ ("--shot" | "--size" | "--ppp" | "--wait" | "--hover" | "--click" | "--sweep")) => {
                let flag = flag.to_string();
                let v = value().unwrap_or_default();
                let s = args.shot.get_or_insert_with(|| shot::Shot {
                    out: "shot.png".into(),
                    size: (1280.0, 800.0),
                    ppp: 1.0,
                    wait: 1.0,
                    hover: None,
                    click: None,
                    sweep: None,
                });
                let pair = |v: &str, sep| v.split_once(sep).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                match flag.as_str() {
                    "--shot" => s.out = v.into(),
                    "--size" => s.size = pair(&v, 'x').unwrap_or(s.size),
                    "--ppp" => s.ppp = v.parse().unwrap_or(s.ppp),
                    "--wait" => s.wait = v.parse().unwrap_or(s.wait),
                    "--click" => s.click = pair(&v, ',').map(|(x, y)| egui::pos2(x, y)),
                    "--sweep" => {
                        let n: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                        s.sweep = (n.len() == 4).then(|| (egui::pos2(n[0], n[1]), egui::pos2(n[2], n[3])));
                    }
                    _ => s.hover = pair(&v, ',').map(|(x, y)| egui::pos2(x, y)),
                }
            }
            _ => {}
        }
    }
    args
}

fn main() {
    let args = parse_args();
    #[cfg(feature = "shot")]
    let mut args = args;
    i18n::init(args.lang.as_deref());
    #[cfg(feature = "shot")]
    if let Some(shot) = args.shot.take() {
        if let Err(e) = shot::run(args, shot) {
            eprintln!("fatshame: {e}");
            std::process::exit(1);
        }
        return;
    }
    let viewport = window::chrome(egui::ViewportBuilder::default())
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
