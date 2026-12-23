//! `--shot <file.png>` (the `shot` feature): runs the app without a window
//! for `--wait` seconds of real time, then writes its last frame, rendered
//! by the same CPU rasterizer as the window. For captures on a machine
//! without a display. `--size WxH`, `--ppp <scale>` and `--hover X,Y` (in
//! points) set the frame, `--drives` which ones are listed.

use std::path::Path;
use std::time::{Duration, Instant};

use egui::{Event, Pos2, RawInput, Rect, ViewportId, ViewportInfo, pos2, vec2};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};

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
}

const SWEEP_FRAMES: usize = 90;

/// A drive of `--drives`: `path|name|label|GB|free GB`.
pub fn drive(s: &str) -> Option<Drive> {
    let part: Vec<&str> = s.split('|').collect();
    let [path, name, label, total, free] = part[..] else { return None };
    let gb = |s: &str| s.parse::<u64>().ok().map(|n| n << 30);
    Some(Drive { path: path.into(), name: name.into(), label: label.into(), fs: "NTFS".into(), total: gb(total)?, free: gb(free)? })
}

pub fn run(args: Args, shot: Shot, settings: Settings) -> Result<(), String> {
    let ctx = egui::Context::default();
    crate::theme::fonts::install(&ctx);
    let mut app = crate::app::App::new(&ctx, args, settings, false);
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
        let out = ctx.run_ui(raw, |ui| app.frame(ui));
        let t_ui = frame.elapsed();
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let t_tess = frame.elapsed();
        let mut target = BufferMutRef::new(&mut pixels, pw, ph);
        render.render(&mut target, &prims, &out.textures_delta, out.pixels_per_point);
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
