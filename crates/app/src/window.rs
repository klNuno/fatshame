//! Adapted from accshift (MIT), https://github.com/klNuno/accshift
//!
//! The runner: window and input through egui-winit, egui's meshes
//! rasterized on the CPU by the vendored `egui_software_backend`, the frame
//! blitted with softbuffer (a DIB and `BitBlt` on Windows, shared memory on
//! X11). No GPU driver is loaded, so it runs on VMs, over RDP and on old
//! PCs. A frame is drawn only on input, on an animation or when the scan
//! thread asks for one: idle, the process sleeps.

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{ViewportId, ViewportInfo};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use egui_winit::winit;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::window::{Window, WindowId};

use crate::app::App;

/// The shortest gap between two frames while something animates.
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

enum UserEvent {
    /// From egui's repaint callback, possibly on the scan thread.
    Repaint(Instant),
}

pub type Init = Box<dyn FnOnce(&egui::Context) -> App>;

pub fn run(viewport: egui::ViewportBuilder, init: Init) -> Result<(), String> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().map_err(|e| e.to_string())?;
    let ctx = egui::Context::default();
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();
    ctx.set_request_repaint_callback(move |info| {
        if info.viewport_id == ViewportId::ROOT {
            let _ = proxy.send_event(UserEvent::Repaint(Instant::now() + info.delay));
        }
    });
    let mut runner = Runner { ctx, viewport, init: Some(init), live: None, next: None, last: None, error: None };
    event_loop.run_app(&mut runner).map_err(|e| e.to_string())?;
    match runner.error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct Live {
    window: Rc<Window>,
    _context: softbuffer::Context<OwnedDisplayHandle>,
    surface: softbuffer::Surface<OwnedDisplayHandle, Rc<Window>>,
    state: egui_winit::State,
    info: ViewportInfo,
    app: App,
    render: EguiSoftwareRender,
    /// Texture changes not rasterized yet (a minimized window has no pixels).
    textures: egui::TexturesDelta,
    actions: Vec<egui_winit::ActionRequested>,
    /// The next present copies the whole canvas, not only the changed tiles.
    full: bool,
}

struct Runner {
    ctx: egui::Context,
    viewport: egui::ViewportBuilder,
    init: Option<Init>,
    live: Option<Live>,
    /// When the next frame is due, if one is.
    next: Option<Instant>,
    last: Option<Instant>,
    error: Option<String>,
}

impl Runner {
    fn repaint_at(&mut self, when: Instant) {
        let when = match self.last {
            Some(last) => when.max(last + FRAME),
            None => when,
        };
        self.next = Some(self.next.map_or(when, |t| t.min(when)));
    }

    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let window = egui_winit::create_window(&self.ctx, event_loop, &self.viewport).map_err(|e| e.to_string())?;
        // A screen smaller than the default size (a VM, a laptop): fill it.
        if let Some(monitor) = window.current_monitor() {
            let (screen, size) = (monitor.size(), window.outer_size());
            if size.width >= screen.width || size.height + 48 >= screen.height {
                window.set_maximized(true);
            }
        }
        let window = Rc::new(window);
        let context = softbuffer::Context::new(event_loop.owned_display_handle()).map_err(|e| format!("display: {e}"))?;
        let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| format!("surface: {e}"))?;
        let state = egui_winit::State::new(
            self.ctx.clone(),
            ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );
        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &self.ctx, &window, true);
        let init = self.init.take().ok_or("started twice")?;
        let app = init(&self.ctx);
        self.live = Some(Live {
            window,
            _context: context,
            surface,
            state,
            info,
            app,
            render: EguiSoftwareRender::new(ColorFieldOrder::Bgra),
            textures: Default::default(),
            actions: Vec::new(),
            full: true,
        });
        self.repaint_at(Instant::now());
        Ok(())
    }

    fn paint(&mut self) {
        let ctx = self.ctx.clone();
        let Some(live) = &mut self.live else { return };
        self.last = Some(Instant::now());

        egui_winit::update_viewport_info(&mut live.info, &ctx, &live.window, false);
        let mut raw = live.state.take_egui_input(&live.window);
        raw.viewports.insert(ViewportId::ROOT, live.info.clone());
        live.info.events.clear();
        let app = &mut live.app;
        let mut out = ctx.run_ui(raw, |ui| app.frame(ui));
        live.state.handle_platform_output(&live.window, out.platform_output);
        live.textures.append(out.textures_delta);
        let commands = out.viewport_output.remove(&ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);

        let size = live.window.inner_size();
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            let drawn = live.surface.resize(w, h).is_ok()
                && match live.surface.buffer_mut() {
                    Ok(mut buffer) => {
                        let full = std::mem::take(&mut live.full) || buffer.age() != 1;
                        let (w, h) = (w.get() as usize, h.get() as usize);
                        // SAFETY: softbuffer's pixels are `u32`s of 0RGB, the
                        // same bytes as the renderer's `[b, g, r, a]`.
                        let pixels = unsafe { std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast::<[u8; 4]>(), buffer.len()) };
                        live.render.render_to_canvas(w, h, &prims, &live.textures, out.pixels_per_point);
                        live.textures.clear();
                        let mut target = BufferMutRef::new(pixels, w, h);
                        let damage: Vec<softbuffer::Rect> = live
                            .render
                            .copy_canvas_to_buffer(&mut target, full)
                            .into_iter()
                            .filter_map(|[x, y, w, h]| {
                                Some(softbuffer::Rect {
                                    x: x as u32,
                                    y: y as u32,
                                    width: NonZeroU32::new(w as u32)?,
                                    height: NonZeroU32::new(h as u32)?,
                                })
                            })
                            .collect();
                        if damage.is_empty() { true } else { buffer.present_with_damage(&damage).is_ok() }
                    }
                    Err(_) => false,
                };
            if !drawn {
                // Skipped, never fatal: the next frame copies everything.
                live.full = true;
                self.next = Some(Instant::now() + Duration::from_millis(100));
            }
        }
        egui_winit::process_viewport_commands(&ctx, &mut live.info, commands, &live.window, &mut live.actions);
        live.actions.clear();
    }
}

impl ApplicationHandler<UserEvent> for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.live.is_none()
            && let Err(e) = self.start(event_loop)
        {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Repaint(when) => self.repaint_at(when),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(live) = &mut self.live else { return };
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                self.next = None;
                self.paint();
                return;
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Occluded(false) => {
                live.full = true;
            }
            _ => {}
        }
        let response = live.state.on_window_event(&live.window, &event);
        if response.repaint || live.full {
            self.repaint_at(Instant::now());
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, event: winit::event::DeviceEvent) {
        if let (Some(live), winit::event::DeviceEvent::MouseMotion { delta }) = (&mut self.live, event) {
            live.state.on_mouse_motion(delta);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        match (self.next, &self.live) {
            (Some(due), Some(live)) if due <= Instant::now() => {
                self.next = None;
                live.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            (Some(due), Some(_)) => event_loop.set_control_flow(ControlFlow::WaitUntil(due)),
            _ => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(live) = &mut self.live {
            live.textures.clear();
        }
    }
}
