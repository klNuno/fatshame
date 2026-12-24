#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! fatshame: see what fills your disk.

mod app;
mod category;
mod drives;
mod find;
mod fmt;
mod i18n;
mod job;
mod screens;
mod settings;
mod shell;
#[cfg(feature = "shot")]
mod shot;
mod skin;
mod subtree;
mod theme;
mod trash;
mod widgets;
mod window;

use std::path::PathBuf;

/// What the command line asks for. Hidden flags, for captures and benchmarks:
/// `--scan <path>` starts on a scan, `--demo <nodes>` on a synthetic tree,
/// `--lang en|fr` and `--theme base|og` override the settings for this run.
#[derive(Default)]
pub struct Args {
    pub scan: Option<PathBuf>,
    pub demo: Option<usize>,
    pub lang: Option<i18n::Lang>,
    pub theme: Option<theme::Theme>,
    /// Paths below the scanned folder: selected, in view.
    pub select: Option<String>,
    pub zoom: Option<String>,
    /// `--tab biggest`, `--find <text>`, `--type <category>`: the list.
    pub tab: Option<String>,
    pub find: Option<String>,
    pub kind: Option<u8>,
    /// Asks whether to move what is selected to the trash.
    pub trash: bool,
    /// Shows the "restart as administrator" offer on any OS, for captures.
    pub show_elevate: bool,
    /// `--chrome mac|caption`: the title bar of another OS, for captures.
    pub chrome: Option<screens::titlebar::Chrome>,
    #[cfg(feature = "shot")]
    pub shot: Option<shot::Shot>,
    /// `--drives "path|name|label|GB|free GB;..."`: stand in for the real ones.
    #[cfg(feature = "shot")]
    pub drives: Vec<drives::Drive>,
    /// `--tree <file>`: a made-up drive to show, see `shot::listing`.
    #[cfg(feature = "shot")]
    pub tree: Option<PathBuf>,
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().map(|v| v.to_string_lossy().into_owned());
        match a.to_str() {
            Some("--scan") => args.scan = it.next().map(PathBuf::from),
            Some("--demo") => args.demo = value().and_then(|v| v.parse().ok()),
            Some("--lang") => args.lang = value().and_then(|v| i18n::Lang::from_key(&v)),
            Some("--theme") => args.theme = value().and_then(|v| theme::Theme::from_key(&v)),
            Some("--select") => args.select = value(),
            Some("--zoom") => args.zoom = value(),
            Some("--tab") => args.tab = value(),
            Some("--find") => args.find = value(),
            Some("--type") => {
                let name = value().unwrap_or_default().to_lowercase();
                args.kind = i18n::EN.categories.iter().position(|c| c.to_lowercase() == name).map(|i| i as u8);
            }
            Some("--trash") => args.trash = true,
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
            Some("--drives") => args.drives = value().unwrap_or_default().split(';').filter_map(shot::drive).collect(),
            #[cfg(feature = "shot")]
            Some("--tree") => args.tree = it.next().map(PathBuf::from),
            #[cfg(feature = "shot")]
            Some(flag @ ("--shot" | "--size" | "--ppp" | "--wait" | "--hover" | "--click" | "--sweep" | "--play" | "--frames")) => {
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
                    play: Vec::new(),
                    frames: None,
                });
                let pair = |v: &str, sep| v.split_once(sep).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                match flag.as_str() {
                    "--shot" => s.out = v.into(),
                    "--size" => s.size = pair(&v, 'x').unwrap_or(s.size),
                    "--ppp" => s.ppp = v.parse().unwrap_or(s.ppp),
                    "--wait" => s.wait = shot::secs(&v).map_or(s.wait, |w| w as f32),
                    "--frames" => s.frames = Some(v.into()),
                    "--play" => match shot::steps(&v) {
                        Ok(steps) => s.play = steps,
                        Err(e) => {
                            eprintln!("fatshame: --play: {e}");
                            std::process::exit(2);
                        }
                    },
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

/// `--scan docs` as a whole path, which the menus hand to other programs.
fn whole(path: PathBuf) -> PathBuf {
    match path.to_str() {
        // The drive, not the folder last open on it.
        Some(drive) if cfg!(windows) && drive.len() == 2 && drive.ends_with(':') => format!("{drive}\\").into(),
        _ => std::path::absolute(&path).unwrap_or(path),
    }
}

fn main() {
    let args = parse_args();
    #[cfg(feature = "shot")]
    let mut args = args;
    let over = |mut s: settings::Settings| {
        s.lang = args.lang.unwrap_or(s.lang);
        s.theme = args.theme.unwrap_or(s.theme);
        s
    };
    #[cfg(feature = "shot")]
    if let Some(shot) = args.shot.take() {
        let settings = over(Default::default());
        if let Err(e) = shot::run(args, shot, settings) {
            eprintln!("fatshame: {e}");
            std::process::exit(1);
        }
        return;
    }
    let settings = over(settings::Settings::load());
    let saves = args.lang.is_none() && args.theme.is_none();
    let args = Args { scan: args.scan.map(whole), ..args };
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
            app::App::new(ctx, args, settings, saves)
        }),
    );
    if let Err(e) = started {
        eprintln!("fatshame: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_starts_on_a_whole_path() {
        assert_eq!(whole("docs".into()), std::env::current_dir().unwrap().join("docs"));
        if cfg!(windows) {
            assert_eq!(whole("C:".into()), PathBuf::from("C:\\"));
        }
    }
}
