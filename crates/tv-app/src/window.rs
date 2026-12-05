use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_render::Gpu;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WKey, NamedKey};
use winit::window::{CursorIcon, Fullscreen, Window, WindowId};

struct Live {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    stage: Stage,
    window: Arc<Window>,
    last: Instant,
}

struct Shell {
    live: Option<Live>,
    app: App,
    failed: Option<anyhow::Error>,
    kiosk: bool,
}

fn map_key(k: &WKey) -> Option<Key> {
    match k {
        WKey::Named(NamedKey::ArrowUp) => Some(Key::Up),
        WKey::Named(NamedKey::ArrowDown) => Some(Key::Down),
        WKey::Named(NamedKey::ArrowLeft) => Some(Key::Left),
        WKey::Named(NamedKey::ArrowRight) => Some(Key::Right),
        WKey::Named(NamedKey::Enter) => Some(Key::Select),
        WKey::Named(NamedKey::Escape) | WKey::Named(NamedKey::Backspace) => Some(Key::Back),
        _ => None,
    }
}

impl Shell {
    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let mut attrs = Window::default_attributes()
            .with_title("tvbench")
            .with_inner_size(LogicalSize::new(1280.0, 720.0));
        if self.kiosk {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(event_loop.create_window(attrs)?);
        if self.kiosk {
            window.set_cursor_visible(false);
        } else {
            window.set_cursor(CursorIcon::Default);
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone())?;
        let gpu = Arc::new(Gpu::with_instance(instance, Some(&surface))?);
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| anyhow::anyhow!("surface not supported"))?;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.format = config.format.remove_srgb_suffix();
        config.view_formats = vec![];
        surface.configure(&gpu.device, &config);
        let mut stage = Stage::with_gpu(gpu.clone())?;
        if std::env::var("TVBENCH_PLAYER").as_deref() != Ok("mpv") {
            self.app.use_lumina(gpu, &mut stage);
        }
        self.live = Some(Live {
            surface,
            config,
            stage,
            window,
            last: Instant::now(),
        });
        Ok(())
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.live.is_none()
            && let Err(e) = self.init(event_loop)
        {
            self.failed = Some(e);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(live) = &mut self.live else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                live.config.width = size.width.max(1);
                live.config.height = size.height.max(1);
                live.surface
                    .configure(&live.stage.r.gpu.device, &live.config);
                live.window.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if std::env::var("TVBENCH_TRACE").is_ok() {
                    eprintln!(
                        "key {:?} down={} repeat={} text={:?}",
                        event.logical_key, down, event.repeat, event.text
                    );
                }
                if down && self.app.in_search() {
                    if let WKey::Named(NamedKey::Backspace) = &event.logical_key {
                        self.app.backspace();
                        return;
                    }
                    if let Some(t) = &event.text
                        && t.chars().all(|c| {
                            c.is_ascii_alphanumeric()
                                || c == ' '
                                || (self.app.in_setup() && c.is_ascii_graphic())
                        })
                        && !t.is_empty()
                    {
                        self.app.type_text(t);
                        return;
                    }
                }
                if let Some(k) = map_key(&event.logical_key) {
                    if down {
                        self.app.key_down(k);
                    } else {
                        self.app.key_up(k);
                    }
                }
                live.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = now.duration_since(live.last).as_secs_f32().min(0.1);
                live.last = now;
                self.app.step(dt);
                let frame = match live.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    wgpu::CurrentSurfaceTexture::Outdated => {
                        live.surface
                            .configure(&live.stage.r.gpu.device, &live.config);
                        live.window.request_redraw();
                        return;
                    }
                    _ => {
                        live.window.request_redraw();
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                let p = self.app.paint(
                    &mut live.stage,
                    live.config.width as f32,
                    live.config.height as f32,
                );
                if let Err(e) = live
                    .stage
                    .r
                    .render_to(&p, Some((&view, live.config.format)))
                {
                    log::error!("render: {e}");
                }
                live.stage.r.gpu.queue.present(frame);
                self.app.note_frame(now.elapsed().as_secs_f32() * 1000.0);
                if self.app.quit {
                    event_loop.exit();
                    return;
                }
                live.window.request_redraw();
            }
            _ => {}
        }
    }
}

pub fn run() -> Result<()> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut shell = Shell {
        live: None,
        app: App::from_config(),
        failed: None,
        kiosk: std::env::var("TVBENCH_KIOSK").is_ok(),
    };
    event_loop.run_app(&mut shell)?;
    match shell.failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
