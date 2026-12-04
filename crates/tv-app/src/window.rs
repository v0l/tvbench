use std::sync::Arc;

use anyhow::Result;
use tv_render::showcase::showcase;
use tv_render::{Gpu, Renderer};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

struct Live {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    window: Arc<Window>,
}

struct App {
    live: Option<Live>,
    failed: Option<anyhow::Error>,
}

impl App {
    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title("tvbench")
                    .with_inner_size(LogicalSize::new(1280.0, 720.0)),
            )?,
        );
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
        let renderer = Renderer::new(gpu)?;
        self.live = Some(Live {
            surface,
            config,
            renderer,
            window,
        });
        Ok(())
    }
}

impl ApplicationHandler for App {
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
                    .configure(&live.renderer.gpu.device, &live.config);
                live.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let frame = match live.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    wgpu::CurrentSurfaceTexture::Outdated => {
                        live.surface
                            .configure(&live.renderer.gpu.device, &live.config);
                        live.window.request_redraw();
                        return;
                    }
                    _ => {
                        live.window.request_redraw();
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                let p = showcase(
                    &mut live.renderer,
                    live.config.width as f32,
                    live.config.height as f32,
                );
                if let Err(e) = live
                    .renderer
                    .render_to(&p, Some((&view, live.config.format)))
                {
                    log::error!("render: {e}");
                }
                live.renderer.gpu.queue.present(frame);
            }
            _ => {}
        }
    }
}

pub fn run() -> Result<()> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        live: None,
        failed: None,
    };
    event_loop.run_app(&mut app)?;
    match app.failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
