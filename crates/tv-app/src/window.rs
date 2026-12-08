use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::cursor_policy::{CursorDriver, CursorEvent, CursorSink};
use tv_app::device_input::InputRouter;
use tv_app::stage::Stage;
use tv_core::input::{Button, Event, Ime, KeyName, Mods, Point, TouchPhase};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};
use winit::window::{CustomCursor, Fullscreen, ImePurpose, Window, WindowId};

struct WindowCursor<'a> {
    window: &'a Window,
    transparent: Option<&'a CustomCursor>,
}

impl CursorSink for WindowCursor<'_> {
    fn set_visible(&mut self, visible: bool) {
        self.window.set_cursor_visible(visible);
    }

    fn set_transparent(&mut self) {
        if let Some(c) = self.transparent {
            self.window.set_cursor(c.clone());
        }
    }
}

struct Live {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    stage: Stage,
    window: Arc<Window>,
    last: Instant,
    cursor: CursorDriver,
    transparent_cursor: Option<CustomCursor>,
    ime_on: bool,
    hdr_capable: bool,
    hdr_active: bool,
    sdr_format: wgpu::TextureFormat,
    display_hdr: Option<tv_core::hdr::DisplayHdr>,
    display_peak_nits: f32,
    hdr_link: tv_core::hdr::HdrLink,
}

impl Live {
    fn cursor_event(&mut self, event: CursorEvent) {
        let mut sink = WindowCursor {
            window: &self.window,
            transparent: self.transparent_cursor.as_ref(),
        };
        self.cursor.event(event, &mut sink);
    }

    fn cursor_update(&mut self, want_visible: bool) {
        let mut sink = WindowCursor {
            window: &self.window,
            transparent: self.transparent_cursor.as_ref(),
        };
        self.cursor.update(want_visible, &mut sink);
    }
}

struct Shell {
    live: Option<Live>,
    app: App,
    failed: Option<anyhow::Error>,
    kiosk: bool,
    mods: ModifiersState,
    router: InputRouter,
    started: Instant,
    first_frame: tv_app::updates::FirstFrame,
}

fn key_name(k: &WKey) -> KeyName {
    match k {
        WKey::Named(n) => match n {
            NamedKey::ArrowUp => KeyName::Up,
            NamedKey::ArrowDown => KeyName::Down,
            NamedKey::ArrowLeft => KeyName::Left,
            NamedKey::ArrowRight => KeyName::Right,
            NamedKey::Enter => KeyName::Enter,
            NamedKey::Space => KeyName::Space,
            NamedKey::Escape => KeyName::Escape,
            NamedKey::Backspace => KeyName::Backspace,
            NamedKey::Delete => KeyName::Delete,
            NamedKey::Tab => KeyName::Tab,
            NamedKey::Home => KeyName::Home,
            NamedKey::End => KeyName::End,
            NamedKey::PageUp => KeyName::PageUp,
            NamedKey::PageDown => KeyName::PageDown,
            NamedKey::F11 => KeyName::F11,
            NamedKey::Info => KeyName::Info,
            _ => KeyName::Other,
        },
        WKey::Character(s) => {
            let mut it = s.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => KeyName::Char(c.to_lowercase().next().unwrap_or(c)),
                _ => KeyName::Other,
            }
        }
        _ => KeyName::Other,
    }
}

fn mods_of(m: ModifiersState) -> Mods {
    Mods {
        shift: m.shift_key(),
        ctrl: m.control_key(),
        alt: m.alt_key(),
    }
}

fn point(p: PhysicalPosition<f64>) -> Point {
    Point {
        x: p.x as f32,
        y: p.y as f32,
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
        let transparent_cursor = CustomCursor::from_rgba(vec![0, 0, 0, 0], 1, 1, 0, 0)
            .ok()
            .map(|s| event_loop.create_custom_cursor(s));
        let mut cursor = CursorDriver::new(self.kiosk);
        cursor.init(&mut WindowCursor {
            window: &window,
            transparent: transparent_cursor.as_ref(),
        });
        window.set_ime_purpose(ImePurpose::Normal);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone())?;
        let gpu = Arc::new(Gpu::with_instance(instance, Some(&surface))?);
        tv_app::diag::install_gpu_handlers(&gpu.device, tv_app::diag::diag_dir());
        let size = window.inner_size();
        let mode = window.current_monitor().map(|m| {
            let s = m.size();
            (s.width, s.height)
        });
        let plan = tv_app::surface_size::plan_surface((size.width, size.height), mode, self.kiosk);
        if let Some(m) = mode {
            let line = tv_app::surface_size::describe(
                &plan,
                (size.width, size.height),
                m,
                window.scale_factor(),
            );
            if plan.smaller_than_mode {
                log::warn!("{line}");
            } else {
                log::info!("{line}");
            }
            eprintln!("{line}");
        }
        let mut config = surface
            .get_default_config(&gpu.adapter, plan.size.0, plan.size.1)
            .ok_or_else(|| anyhow::anyhow!("surface not supported"))?;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.format = config.format.remove_srgb_suffix();
        config.view_formats = vec![];
        surface.configure(&gpu.device, &config);
        #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(unused_mut))]
        let mut stage = Stage::with_gpu(gpu.clone())?;
        let monitor_hz = window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz())
            .map(|mhz| mhz as f32 / 1000.0);
        let link_hz = tv_app::hdmi_link::HdmiLink::load()
            .and_then(|l| l.mode)
            .map(|(_, _, hz)| hz as f32);
        if let Some(hz) = link_hz.or(monitor_hz) {
            self.app.set_refresh_hz(hz);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.app.use_lumina(gpu.clone(), &mut stage);
        let hdr_capable = surface
            .get_capabilities(&gpu.adapter)
            .color_spaces(glass_bench_render::tonemap::HDR_OUTPUT_FORMAT)
            .contains(wgpu::SurfaceColorSpaces::BT2100_PQ);
        let capability = tv_app::edid::display_capability(std::path::Path::new("/sys/class/drm"));
        let display_hdr = capability
            .as_ref()
            .map(tv_app::edid::display_hdr_from_capability);
        let display_peak_nits = capability
            .and_then(|c| c.max_nits)
            .unwrap_or(glass_bench_render::tonemap::DEFAULT_DISPLAY_PEAK_NITS as f32);
        let hdr_link = tv_app::hdmi_link::HdmiLink::load()
            .and_then(|l| {
                let c = tv_app::edid::display_capability(std::path::Path::new("/sys/class/drm"))?;
                l.hdr_link(c.ycbcr422, c.ycbcr420)
            })
            .unwrap_or(tv_core::hdr::HdrLink::Rgb10);
        let sdr_format = config.format;
        self.app.set_hdr_env(tv_app::controls::HdrEnv {
            display: display_hdr,
            link: Some(hdr_link),
        });
        self.live = Some(Live {
            surface,
            config,
            stage,
            window,
            last: Instant::now(),
            cursor,
            transparent_cursor,
            ime_on: false,
            hdr_capable,
            hdr_active: false,
            sdr_format,
            display_hdr,
            display_peak_nits,
            hdr_link,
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
            WindowEvent::Focused(true) => live.cursor_event(CursorEvent::FocusGained),
            WindowEvent::CursorEntered { .. } => live.cursor_event(CursorEvent::Entered),
            WindowEvent::Resized(size) => {
                live.cursor_event(CursorEvent::Resized);
                live.config.width = size.width.max(1);
                live.config.height = size.height.max(1);
                live.surface
                    .configure(&live.stage.r.gpu.device, &live.config);
                live.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                live.cursor_event(CursorEvent::Moved);
                self.app.input(Event::PointerMoved(point(position)));
            }
            WindowEvent::CursorLeft { .. } => {
                live.cursor_event(CursorEvent::Left);
                if std::env::var("TVBENCH_TRACE").is_ok() {
                    eprintln!("cursor left");
                }
                self.app.input(Event::PointerLeft)
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if std::env::var("TVBENCH_TRACE").is_ok() {
                    eprintln!("mouse {button:?} {state:?}");
                }
                let b = match button {
                    MouseButton::Left => Button::Left,
                    MouseButton::Right => Button::Right,
                    MouseButton::Middle => Button::Middle,
                    MouseButton::Back => Button::Back,
                    MouseButton::Forward => Button::Forward,
                    MouseButton::Other(_) => return,
                };
                self.app.input(Event::PointerButton {
                    button: b,
                    down: state == ElementState::Pressed,
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy, lines) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y, true),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32, p.y as f32, false),
                };
                self.app.input(Event::Wheel {
                    dx,
                    dy,
                    lines,
                    mods: mods_of(self.mods),
                });
            }
            WindowEvent::Touch(t) => {
                let phase = match t.phase {
                    winit::event::TouchPhase::Started => TouchPhase::Started,
                    winit::event::TouchPhase::Moved => TouchPhase::Moved,
                    winit::event::TouchPhase::Ended => TouchPhase::Ended,
                    winit::event::TouchPhase::Cancelled => TouchPhase::Cancelled,
                };
                self.app.input(Event::Touch {
                    id: t.id,
                    phase,
                    at: point(t.location),
                });
            }
            WindowEvent::Ime(ime) => match ime {
                winit::event::Ime::Preedit(text, cursor) => {
                    self.app.input(Event::Ime(Ime::Preedit { text, cursor }));
                }
                winit::event::Ime::Commit(text) => {
                    self.app.input(Event::Ime(Ime::Commit(text)));
                }
                _ => {}
            },
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if std::env::var("TVBENCH_TRACE").is_ok() {
                    eprintln!(
                        "key {:?} down={} repeat={} text={:?}",
                        event.logical_key, down, event.repeat, event.text
                    );
                }
                let key = key_name(&event.logical_key);
                let at = self.started.elapsed().as_secs_f32();
                if !self.router.window_key(key, down, event.repeat, at) {
                    return;
                }
                self.app.input(Event::Key {
                    key,
                    down,
                    mods: mods_of(self.mods),
                    repeat: event.repeat,
                });
                let ctrl_or_alt = self.mods.control_key() || self.mods.alt_key();
                if down
                    && !ctrl_or_alt
                    && let Some(t) = &event.text
                    && !t.is_empty()
                    && !matches!(
                        key,
                        KeyName::Enter
                            | KeyName::Escape
                            | KeyName::Backspace
                            | KeyName::Tab
                            | KeyName::Delete
                    )
                {
                    self.app.input(Event::Text(t.to_string()));
                }
                live.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let at = self.started.elapsed().as_secs_f32();
                for ev in self.router.poll(at) {
                    self.app.input(ev);
                }
                let dt = now.duration_since(live.last).as_secs_f32().min(0.1);
                live.last = now;
                self.app.step(dt);
                let want_cursor = self.app.cursor_visible();
                live.cursor_update(want_cursor);
                let want_ime = self.app.ime_wanted();
                if want_ime != live.ime_on {
                    live.window.set_ime_allowed(want_ime);
                    live.ime_on = want_ime;
                }
                if want_ime && let Some(r) = self.app.ime_area() {
                    live.window.set_ime_cursor_area(
                        PhysicalPosition::new(r.x as f64, r.y as f64),
                        PhysicalSize::new(r.w.max(1.0) as f64, r.h.max(1.0) as f64),
                    );
                }
                if self.app.take_fullscreen_toggle() {
                    let on = live.window.fullscreen().is_some();
                    live.window
                        .set_fullscreen((!on).then_some(Fullscreen::Borderless(None)));
                    live.cursor_event(CursorEvent::FullscreenChanged);
                }
                let want_hdr = live.hdr_capable
                    && self
                        .app
                        .hdr_display_peak_nits(
                            live.display_hdr,
                            live.hdr_link,
                            live.display_peak_nits,
                        )
                        .is_some();
                if want_hdr != live.hdr_active {
                    if want_hdr {
                        live.config.format = glass_bench_render::tonemap::HDR_OUTPUT_FORMAT;
                        live.config.color_space = wgpu::SurfaceColorSpace::Bt2100Pq;
                    } else {
                        live.config.format = live.sdr_format;
                        live.config.color_space = wgpu::SurfaceColorSpace::Auto;
                    }
                    live.surface
                        .configure(&live.stage.r.gpu.device, &live.config);
                    live.hdr_active = want_hdr;
                }
                live.stage
                    .r
                    .set_hdr_output(want_hdr.then_some(live.display_peak_nits));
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
                let rendered = match live
                    .stage
                    .r
                    .render_to(&p, Some((&view, live.config.format)))
                {
                    Ok(()) => true,
                    Err(e) => {
                        log::error!("render: {e}");
                        false
                    }
                };
                live.stage.r.gpu.queue.present(frame);
                self.first_frame.note_render(rendered);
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
    tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut shell = Shell {
        live: None,
        app: {
            let mut a = App::from_config();
            a.use_system_clipboard();
            tv_app::remote_boot::attach_from_env(&mut a);
            a
        },
        failed: None,
        kiosk: std::env::var("TVBENCH_KIOSK").is_ok(),
        mods: ModifiersState::empty(),
        router: InputRouter::from_env(
            std::env::var("TVBENCH_KIOSK").is_ok(),
            std::env::var("TVBENCH_EVDEV").is_ok(),
        ),
        started: Instant::now(),
        first_frame: tv_app::updates::FirstFrame::from_env(),
    };
    event_loop.run_app(&mut shell)?;
    match shell.failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
