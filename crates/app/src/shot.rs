//! `--shot <file.png>` (the `shot` feature): runs the app without a window
//! for `--wait` seconds of real time, then writes its last frame, rendered
//! by the same CPU rasterizer as the window. For captures on a machine
//! without a display. `--size WxH`, `--ppp <scale>` and `--hover X,Y` (in
//! points) set the frame, `--drives` which ones are listed and `--tree
//! <file>` what a made-up one holds.
//!
//! `--play "<step>;..."` plays a scene once the result shows, on a clock of
//! its own: `wait:S`, `move:X,Y[:S]`, `click`, `rclick`, `type:TEXT`,
//! `key:NAME`. `--frames <dir>` keeps every frame of it, `FPS` a second,
//! with the pointer drawn on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Color32, Event, Key, LayerId, Order, PointerButton, Pos2, RawInput, Rect, Shape, Stroke, ViewportId, ViewportInfo, pos2, vec2};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use fatshame_scan::{Engine, Entry, NodeId, Scan, Tree, flags};

use crate::Args;
use crate::drives::Drive;
use crate::settings::Settings;

pub struct Shot {
    pub out: std::path::PathBuf,
    pub size: (f32, f32),
    pub ppp: f32,
    pub wait: f32,
    pub hover: Option<Pos2>,
    /// A left click there, halfway through `wait` and once the result shows.
    pub click: Option<Pos2>,
    /// From then too, the pointer glides from the first point to the second
    /// in `SWEEP_FRAMES` equal steps, a step a frame, so every run crosses
    /// the same points.
    pub sweep: Option<(Pos2, Pos2)>,
    pub play: Vec<Step>,
    /// Where every frame of `play` goes, as `0001.png` on.
    pub frames: Option<PathBuf>,
}

/// A step of `--play`.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Wait(f64),
    /// The pointer glides there in so many seconds.
    Move(Pos2, f64),
    Click(PointerButton),
    Type(String),
    Key(Key),
}

const FPS: f64 = 50.0;

const SWEEP_FRAMES: usize = 90;

/// A drive of `--drives`: `path|name|label|GB|free GB`.
pub fn drive(s: &str) -> Option<Drive> {
    let part: Vec<&str> = s.split('|').collect();
    let [path, name, label, total, free] = part[..] else { return None };
    let gb = |s: &str| s.parse::<u64>().ok().map(|n| n << 30);
    Some(Drive { path: path.into(), name: name.into(), label: label.into(), fs: "NTFS".into(), total: gb(total)?, free: gb(free)? })
}

/// A time in seconds: finite, not negative, an hour at most.
pub fn secs(s: &str) -> Option<f64> {
    s.parse().ok().filter(|s| (0.0..=3600.0).contains(s))
}

/// The steps of `--play`.
pub fn steps(s: &str) -> Result<Vec<Step>, String> {
    let step = |s: &str| {
        let (what, rest) = s.split_once(':').unwrap_or((s, ""));
        Some(match what {
            "wait" => Step::Wait(secs(rest)?),
            "move" => {
                let (at, time) = rest.split_once(':').unwrap_or((rest, "0.6"));
                let (x, y) = at.split_once(',')?;
                Step::Move(pos2(x.parse().ok()?, y.parse().ok()?), secs(time)?)
            }
            "click" => Step::Click(PointerButton::Primary),
            "rclick" => Step::Click(PointerButton::Secondary),
            "type" => Step::Type(rest.into()),
            "key" => Step::Key(Key::from_name(rest)?),
            _ => return None,
        })
    };
    s.split(';').map(str::trim).filter(|s| !s.is_empty()).map(|s| step(s).ok_or_else(|| format!("no such step, or a time out of 0 to 3600 s: {s}"))).collect()
}

/// What each frame of `steps` is told, and where the pointer is.
fn script(steps: &[Step]) -> Vec<(Vec<Event>, Pos2)> {
    const TYPING: usize = 5;
    let none = egui::Modifiers::default();
    let count = |secs: f64| (secs * FPS).round().max(1.0) as usize;
    let mut at = pos2(-50.0, -50.0);
    let mut out = Vec::new();
    for step in steps {
        match step {
            Step::Wait(secs) => out.extend((0..count(*secs)).map(|_| (vec![], at))),
            Step::Move(to, secs) => {
                let (from, n) = (at, count(*secs));
                for i in 1..=n {
                    let k = i as f32 / n as f32;
                    at = from + (*to - from) * (k * k * (3.0 - 2.0 * k));
                    out.push((vec![Event::PointerMoved(at)], at));
                }
            }
            Step::Click(button) => {
                for pressed in [true, false] {
                    out.push((vec![Event::PointerButton { pos: at, button: *button, pressed, modifiers: none }], at));
                    out.extend((0..3).map(|_| (vec![], at)));
                }
            }
            Step::Type(text) => {
                for c in text.chars() {
                    out.push((vec![Event::Text(c.into())], at));
                    out.extend((1..TYPING).map(|_| (vec![], at)));
                }
            }
            Step::Key(key) => {
                let key = |pressed| Event::Key { key: *key, physical_key: None, pressed, repeat: false, modifiers: none };
                out.push((vec![key(true)], at));
                out.push((vec![key(false)], at));
            }
        }
    }
    out
}

/// The system's arrow, which no frame of ours holds.
fn pointer(ctx: &egui::Context, at: Pos2) {
    let p = ctx.layer_painter(LayerId::new(Order::Debug, egui::Id::unique("pointer")));
    let part = |points: &[(f32, f32)]| points.iter().map(|&(x, y)| at + vec2(x, y)).collect::<Vec<_>>();
    let head = part(&[(0.0, 0.0), (0.0, 16.5), (3.9, 13.0), (11.8, 11.8)]);
    let tail = part(&[(3.4, 11.5), (6.6, 19.0), (9.3, 17.9), (6.1, 10.4)]);
    for shape in [&head, &tail] {
        p.add(Shape::convex_polygon(shape.clone(), Color32::WHITE, Stroke::new(2.6, Color32::WHITE)));
    }
    for shape in [head, tail] {
        p.add(Shape::convex_polygon(shape, Color32::from_gray(16), Stroke::NONE));
    }
}

fn play(ctx: &egui::Context, app: &mut crate::app::App, shot: &Shot) -> Result<(), String> {
    let (w, h) = shot.size;
    let (pw, ph) = ((w * shot.ppp).round() as usize, (h * shot.ppp).round() as usize);
    let mut render = EguiSoftwareRender::new(ColorFieldOrder::Rgba);
    let mut pixels = vec![[0u8; 4]; pw * ph];
    if let Some(dir) = &shot.frames {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut n = 0u32;
    let mut frame = |app: &mut crate::app::App, events: Vec<Event>, at: Option<Pos2>, file: Option<PathBuf>| {
        let began = Instant::now();
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
            time: Some(f64::from(n) / FPS),
            predicted_dt: 1.0 / FPS as f32,
            focused: true,
            events,
            ..Default::default()
        };
        n += 1;
        raw.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo { native_pixels_per_point: Some(shot.ppp), focused: Some(true), ..Default::default() },
        );
        let mut out = ctx.run_ui(raw, |ui| {
            app.frame(ui);
            if let Some(at) = at {
                pointer(ui.ctx(), at);
            }
        });
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        render.render(&mut BufferMutRef::new(&mut pixels, pw, ph), &prims, &out.textures_delta, out.pixels_per_point);
        out.textures_delta.clear();
        if let Some(file) = file {
            write_png(&file, &pixels, pw, ph)?;
        }
        // The threads that search and sum work on the real clock.
        std::thread::sleep(Duration::from_secs_f64(1.0 / FPS).saturating_sub(began.elapsed()));
        Ok::<(), String>(())
    };
    let start = Instant::now();
    while app.focus().is_none() {
        frame(app, vec![], None, None)?;
        if start.elapsed() > Duration::from_secs(60) {
            return Err("the result never showed: nothing was played".into());
        }
    }
    // Fades end, and what is summed off the frame comes in.
    for _ in 0..50 {
        frame(app, vec![], None, None)?;
    }
    let script = script(&shot.play);
    for (i, (events, at)) in script.into_iter().enumerate() {
        let file = shot.frames.as_ref().map(|d| d.join(format!("{:04}.png", i + 1)));
        frame(app, events, file.is_some().then_some(at), file)?;
    }
    frame(app, vec![], None, Some(shot.out.clone()))
}

/// A made-up drive for captures, from a text file. `root` and `seconds` come
/// first, then `path | size | files` lines: `Videos/coast.mov | 18.2G` is a
/// file, `Photos/DSC_#.jpg | 9G | 1400` that many of them, `#` a running
/// number and `*` a random one. A folder with one of them in its name comes
/// again for every eight items in it.
pub fn listing(file: &Path) -> Result<Scan, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("//"));
    let mut head = |name: &str| lines.next().and_then(|l| l.strip_prefix(name)).map(|v| v.trim().to_owned()).ok_or(format!("no {name} line"));
    let mut tree = Tree::new(head("root")?);
    let seconds = secs(&head("seconds")?).ok_or("seconds is not a number from 0 to 3600")?;
    let mut dirs: HashMap<String, NodeId> = HashMap::new();
    let mut rng = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    for line in lines {
        let part: Vec<&str> = line.split('|').map(str::trim).collect();
        let (path, size, files) = match part[..] {
            [path, size] => (path, size, 1),
            [path, size, files] => (path, size, files.parse::<usize>().map_err(|_| format!("how many files? {line}"))?),
            _ => return Err(format!("not path | size | files: {line}")),
        };
        let total = size_of(size).ok_or_else(|| format!("no such size: {line}"))?;
        // A few big ones and many small, adding up to the size asked.
        let shares: Vec<f64> = (0..files).map(|_| (-((next() % 1_000_000 + 1) as f64 / 1_000_001.0).ln()).powi(2) + 0.02).collect();
        let sum: f64 = shares.iter().sum();
        let names: Vec<&str> = path.split('/').collect();
        let (last, above) = names.split_last().expect("split gives one part at least");
        let mut made: Vec<(usize, String)> = above.iter().map(|_| (usize::MAX, String::new())).collect();
        for (i, share) in shares.iter().enumerate() {
            let (mut parent, mut whole) = (tree.root(), String::new());
            for (k, name) in above.iter().enumerate() {
                // One folder on for every eight items under it.
                let nth = if name.contains(['#', '*']) { i >> (3 * (above.len() - k)) } else { 0 };
                if made[k].0 != nth {
                    made[k] = (nth, fill(name, nth, &mut next));
                }
                whole.push('/');
                whole.push_str(&made[k].1);
                parent = match dirs.get(&whole) {
                    Some(&id) => id,
                    None => {
                        let id = tree.push(parent, &made[k].1, Entry { flags: flags::DIR, ..Default::default() });
                        dirs.insert(whole.clone(), id);
                        id
                    }
                };
            }
            let size = (total * share / sum) as u64;
            let modified = 1_690_000_000 + (next() % 90_000_000) as u32;
            tree.push(parent, &fill(last, i, &mut next), Entry { flags: 0, size, alloc: size.div_ceil(4096) * 4096, modified });
        }
    }
    tree.finish();
    Ok(Scan { tree, engine: Engine::Mft, elapsed: Duration::from_secs_f64(seconds), denied: 0 })
}

/// `name` with its marks replaced: `#` by the `nth` number, `*` at random.
fn fill(name: &str, nth: usize, next: &mut impl FnMut() -> u64) -> String {
    let name = name.replace('#', &format!("{:04}", nth + 1));
    if name.contains('*') { name.replace('*', &format!("{:08x}", next() as u32)) } else { name }
}

/// "18.2G" in bytes.
fn size_of(s: &str) -> Option<f64> {
    let units = [('K', 10), ('M', 20), ('G', 30)];
    let (unit, shift) = units.into_iter().find(|u| s.ends_with(u.0))?;
    s.strip_suffix(unit)?.parse::<f64>().ok().map(|n| n * f64::from(1u32 << shift))
}

pub fn run(args: Args, shot: Shot, settings: Settings) -> Result<(), String> {
    let ctx = egui::Context::default();
    crate::theme::fonts::install(&ctx);
    let mut app = crate::app::App::new(&ctx, args, settings, false);
    if !shot.play.is_empty() {
        return play(&ctx, &mut app, &shot);
    }
    let (w, h) = shot.size;
    let (pw, ph) = ((w * shot.ppp).round() as usize, (h * shot.ppp).round() as usize);
    let mut render = EguiSoftwareRender::new(ColorFieldOrder::Rgba);
    let mut pixels = vec![[0u8; 4]; pw * ph];
    let start = Instant::now();
    let until = Duration::from_secs_f32(shot.wait);
    let half = Duration::from_secs_f32(shot.wait * 0.5);
    // When the click and the sweep start: half way, once the result shows.
    let mut act_at: Option<Duration> = None;
    let mut acted = 0usize;
    let mut before = None;
    let mut times: Vec<(f64, f64)> = Vec::new();
    let wants = shot.click.is_some() || shot.sweep.is_some();
    let mut done;
    loop {
        let now = start.elapsed();
        if act_at.is_none() && now >= half && app.focus().is_some() {
            act_at = Some(now);
            before = app.focus();
        }
        let acting = act_at.is_some();
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
            time: Some(now.as_secs_f64()),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            ..Default::default()
        };
        raw.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo { native_pixels_per_point: Some(shot.ppp), focused: Some(true), ..Default::default() },
        );
        // The pointer moves there once: egui shows tooltips once it rests.
        if let Some(p) = shot.hover.filter(|_| times.is_empty()) {
            raw.events.push(Event::PointerMoved(pos2(p.x, p.y)));
        }
        if let Some((a, b)) = shot.sweep.filter(|_| acting && acted <= SWEEP_FRAMES) {
            let k = acted as f32 / SWEEP_FRAMES as f32;
            raw.events.push(Event::PointerMoved(a + (b - a) * k));
        }
        if let Some(p) = shot.click.filter(|_| acting && acted == 0) {
            raw.events.push(Event::PointerMoved(p));
            for pressed in [true, false] {
                raw.events.push(Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
        }
        let frame = Instant::now();
        let mut out = ctx.run_ui(raw, |ui| app.frame(ui));
        let t_ui = frame.elapsed();
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let t_tess = frame.elapsed();
        let mut target = BufferMutRef::new(&mut pixels, pw, ph);
        render.render(&mut target, &prims, &out.textures_delta, out.pixels_per_point);
        out.textures_delta.clear();
        times.push((now.as_secs_f64(), frame.elapsed().as_secs_f64() * 1000.0));
        if acting {
            acted += 1;
        }
        if std::env::var_os("FATSHAME_TRACE").is_some() {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            let verts: usize = prims.iter().map(|p| match &p.primitive { egui::epaint::Primitive::Mesh(m) => m.vertices.len(), _ => 0 }).sum();
            eprintln!("t {:.2} ui {:.1} tess {:.1} raster {:.1} verts {verts}", now.as_secs_f64(), ms(t_ui), ms(t_tess - t_ui), ms(frame.elapsed() - t_tess));
        }
        // A click or sweep asked for runs whole, a click with half a second
        // of zoom after it, even past `wait`; a scan that never ends gives up.
        done = match act_at {
            None => !wants,
            Some(at) => (shot.sweep.is_none() || acted > SWEEP_FRAMES) && (shot.click.is_none() || now >= at + Duration::from_millis(500)),
        };
        if now >= until && (done || now >= until + Duration::from_secs(60)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    // The frame cost, whole frames (UI, tessellation, raster), for the record.
    let worst = times.iter().skip(5).map(|t| t.1).fold(0.0, f64::max);
    let avg = times.iter().skip(5).map(|t| t.1).sum::<f64>() / times.len().saturating_sub(5).max(1) as f64;
    eprintln!("frames {} avg {avg:.1} ms worst {worst:.1} ms", times.len());
    let c = act_at.map_or(f64::MAX, |t| t.as_secs_f64());
    if shot.sweep.is_some() {
        let moving: Vec<f64> = times.iter().filter(|t| t.0 >= c).take(SWEEP_FRAMES + 1).map(|t| t.1).collect();
        let avg = moving.iter().sum::<f64>() / moving.len().max(1) as f64;
        let worst = moving.iter().copied().fold(0.0, f64::max);
        eprintln!("sweep {} frames avg {avg:.1} ms worst {worst:.1} ms", moving.len());
    }
    if shot.click.is_some() {
        // The frames of the half second after the click: the zoom.
        let after: Vec<f64> = times.iter().filter(|t| t.0 >= c && t.0 < c + 0.5).map(|t| t.1).collect();
        let avg = after.iter().sum::<f64>() / after.len().max(1) as f64;
        let worst = after.iter().copied().fold(0.0, f64::max);
        let path = |p: &Option<std::path::PathBuf>| p.as_ref().map_or("-".into(), |p| p.display().to_string());
        eprintln!("after click {} frames avg {avg:.1} ms worst {worst:.1} ms, focus {} -> {}", after.len(), path(&before), path(&app.focus()));
    }
    write_png(&shot.out, &pixels, pw, ph)?;
    if !done {
        return Err(match act_at {
            None => "the result never showed: no click or sweep was played".into(),
            Some(_) => "the click or sweep was cut short".into(),
        });
    }
    Ok(())
}

fn write_png(path: &Path, pixels: &[[u8; 4]], w: usize, h: usize) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    // The canvas holds premultiplied colours over an opaque background.
    let bytes: Vec<u8> = pixels.iter().flat_map(|&[r, g, b, _]| [r, g, b, 255]).collect();
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_adds_up_to_what_it_says() {
        let file = std::env::temp_dir().join(format!("fatshame-listing-{}", std::process::id()));
        std::fs::write(&file, "// made up\nroot C:\\\nseconds 1.5\nVideos/a.mov | 2G\nPhotos/roll #/*.jpg | 1G | 20\n").unwrap();
        let scan = listing(&file);
        std::fs::remove_file(&file).unwrap();
        let tree = scan.unwrap().tree;
        let root = tree.node(tree.root());
        // Twenty photos, eight a folder: three of them, beside their parent and Videos.
        assert_eq!((root.files, root.dirs), (21, 5));
        assert!(root.size.abs_diff(3 << 30) < 100, "{}", root.size);
        assert_eq!(tree.path(tree.root()), Path::new("C:\\"));
    }

    #[test]
    fn a_scene_is_read_and_ends_where_it_says() {
        let steps = steps("move:10,20:0.1; click; type:ab; key:Backspace; wait:0.1").unwrap();
        assert_eq!(steps[1], Step::Click(PointerButton::Primary));
        let frames = script(&steps);
        assert_eq!(frames.len(), 5 + 8 + 10 + 2 + 5);
        assert_eq!(frames.last().unwrap().1, pos2(10.0, 20.0));
        assert!(super::steps("jump").is_err());
    }

    /// Endless or negative, a scene would fill the memory and a scan panic.
    #[test]
    fn a_time_out_of_reach_is_refused() {
        for bad in ["inf", "NaN", "-1", "1e12"] {
            assert!(steps(&format!("wait:{bad}")).is_err(), "wait:{bad}");
            assert!(steps(&format!("move:1,1:{bad}")).is_err(), "move for {bad}");
            let file = std::env::temp_dir().join(format!("fatshame-seconds-{bad}-{}", std::process::id()));
            std::fs::write(&file, format!("root C:\nseconds {bad}\na | 1G\n")).unwrap();
            let scan = listing(&file);
            std::fs::remove_file(&file).unwrap();
            assert!(scan.is_err(), "seconds {bad}");
        }
        assert_eq!(steps("wait:0").unwrap(), [Step::Wait(0.0)]);
    }
}
