//! `--shot <file.png>` (the `shot` feature): runs the app without a window
//! for `--wait` seconds of real time, then writes its last frame, rendered
//! by the same CPU rasterizer as the window. For captures on a machine
//! without a display. `--size WxH`, `--ppp <scale>` and `--hover X,Y` (in
//! points) set the frame.

use std::path::Path;
use std::time::{Duration, Instant};

use egui::{Event, Pos2, RawInput, Rect, ViewportId, ViewportInfo, pos2, vec2};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};

use crate::Args;

pub struct Shot {
    pub out: std::path::PathBuf,
    pub size: (f32, f32),
    pub ppp: f32,
    pub wait: f32,
    pub hover: Option<Pos2>,
    /// A left click there, halfway through `wait`.
    pub click: Option<Pos2>,
}

pub fn run(args: Args, shot: Shot) -> Result<(), String> {
    let ctx = egui::Context::default();
    crate::theme::fonts::install(&ctx);
    crate::theme::style::apply(&ctx);
    let mut app = crate::app::App::new(&ctx, args);
    let (w, h) = shot.size;
    let (pw, ph) = ((w * shot.ppp).round() as usize, (h * shot.ppp).round() as usize);
    let mut render = EguiSoftwareRender::new(ColorFieldOrder::Rgba);
    let mut pixels = vec![[0u8; 4]; pw * ph];
    let start = Instant::now();
    let until = Duration::from_secs_f32(shot.wait);
    let click_at = Duration::from_secs_f32(shot.wait * 0.5);
    let mut clicked = false;
    let mut times: Vec<(f64, f64)> = Vec::new();
    loop {
        let now = start.elapsed();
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
        if let Some(p) = shot.click.filter(|_| !clicked && now >= click_at) {
            clicked = true;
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
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut target = BufferMutRef::new(&mut pixels, pw, ph);
        render.render(&mut target, &prims, &out.textures_delta, out.pixels_per_point);
        times.push((now.as_secs_f64(), frame.elapsed().as_secs_f64() * 1000.0));
        if now >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    // The frame cost, whole frames (UI, tessellation, raster), for the record.
    let worst = times.iter().skip(5).map(|t| t.1).fold(0.0, f64::max);
    let avg = times.iter().skip(5).map(|t| t.1).sum::<f64>() / times.len().saturating_sub(5).max(1) as f64;
    eprintln!("frames {} avg {avg:.1} ms worst {worst:.1} ms", times.len());
    write_png(&shot.out, &pixels, pw, ph)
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
