use std::sync::Arc;
use std::time::Instant;

use glass_bench::{Gpu, Key, Painter, Renderer};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

pub trait Demo {
    fn key(&mut self, key: Key);
    fn frame(&mut self, r: &mut Renderer, dt: f32, w: f32, h: f32) -> Painter;
}

struct Live {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    last: Instant,
}

struct Runner<D: Demo> {
    demo: D,
    live: Option<Live>,
}

impl<D: Demo> ApplicationHandler for Runner<D> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let attrs = Window::default_attributes().with_title("glass_bench");
        let window = Arc::new(el.create_window(attrs).unwrap());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).unwrap();
        let gpu = Arc::new(Gpu::with_instance(instance, Some(&surface)).unwrap());
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .unwrap();
        config.format = config.format.remove_srgb_suffix();
        config.view_formats = vec![];
        surface.configure(&gpu.device, &config);
        let renderer = Renderer::new(gpu).unwrap();
        self.live = Some(Live {
            window,
            surface,
            config,
            renderer,
            last: Instant::now(),
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(l) = self.live.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                l.config.width = s.width.max(1);
                l.config.height = s.height.max(1);
                l.surface.configure(&l.renderer.gpu.device, &l.config);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => el.exit(),
                    PhysicalKey::Code(KeyCode::ArrowLeft) => self.demo.key(Key::Left),
                    PhysicalKey::Code(KeyCode::ArrowRight) => self.demo.key(Key::Right),
                    PhysicalKey::Code(KeyCode::ArrowUp) => self.demo.key(Key::Up),
                    PhysicalKey::Code(KeyCode::ArrowDown) => self.demo.key(Key::Down),
                    PhysicalKey::Code(KeyCode::Enter) => self.demo.key(Key::Select),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                let dt = l.last.elapsed().as_secs_f32().min(0.1);
                l.last = Instant::now();
                let p = self.demo.frame(
                    &mut l.renderer,
                    dt,
                    l.config.width as f32,
                    l.config.height as f32,
                );
                if let wgpu::CurrentSurfaceTexture::Success(f)
                | wgpu::CurrentSurfaceTexture::Suboptimal(f) = l.surface.get_current_texture()
                {
                    let view = f.texture.create_view(&Default::default());
                    l.renderer
                        .render_to(&p, Some((&view, l.config.format)))
                        .unwrap();
                    l.renderer.gpu.queue.present(f);
                }
                l.window.request_redraw();
            }
            _ => {}
        }
    }
}

pub fn run_window(demo: impl Demo) {
    let el = EventLoop::new().unwrap();
    el.set_control_flow(ControlFlow::Poll);
    el.run_app(&mut Runner { demo, live: None }).unwrap();
}
