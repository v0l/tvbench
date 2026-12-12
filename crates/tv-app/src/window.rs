use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::cursor_policy::{CursorDriver, CursorEvent, CursorSink};
use tv_app::device_input::InputRouter;
use tv_app::frame_pump::{Acquired, FramePump, FrameSurface, GpuBusy};
use tv_app::stage::Stage;
use tv_core::input::{Button, Event, Ime, KeyName, Mods, Point, TouchPhase};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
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

struct WindowSurface {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    stall: Duration,
}

impl FrameSurface for WindowSurface {
    type Frame = wgpu::SurfaceTexture;
    type Config = wgpu::SurfaceConfiguration;

    fn acquire(&mut self) -> Acquired<Self::Frame> {
        std::thread::sleep(self.stall);
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Acquired::Frame(f),
            wgpu::CurrentSurfaceTexture::Outdated => Acquired::Outdated,
            _ => Acquired::Retry,
        }
    }

    fn configure(&mut self, config: &Self::Config) {
        self.surface.configure(&self.device, config);
    }

    fn present(&mut self, frame: Self::Frame) {
        self.queue.present(frame);
    }
}

struct Live {
    pump: FramePump<WindowSurface>,
    busy: GpuBusy,
    config: wgpu::SurfaceConfiguration,
    stage: Stage,
    window: Arc<Window>,
    last: Instant,
    last_paint: Instant,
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

struct BenchRun {
    runner: tv_app::bench::run::Runner,
    started: Instant,
    prev_frame: Option<Instant>,
    error: Option<String>,
}

struct Shell {
    bench_options: Option<tv_app::bench::options::Options>,
    bench: Option<BenchRun>,
    live: Option<Live>,
    app: App,
    failed: Option<anyhow::Error>,
    kiosk: bool,
    mods: ModifiersState,
    router: InputRouter,
    touch_back: tv_app::touch_back::TouchBack,
    touch_slop: tv_app::touch_slop::TouchSlop,
    frame_log: tv_app::frame_log::FrameLog,
    started: Instant,
    first_frame: tv_app::updates::FirstFrame,
    external_until: Instant,
    trace_loop: bool,
    trace_last_end: Option<tv_app::thread_clock::Mark>,
    trace_awake: bool,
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
        let mut attrs = Window::default_attributes().with_title("tvbench");
        #[cfg(not(feature = "ios"))]
        {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        }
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
        let adapter = gpu.adapter.get_info();
        log::info!("gpu adapter {:?} backend {:?} driver {:?}", adapter.name, adapter.backend, adapter.driver);
        log::info!("display {}x{} scale {:.2} kiosk {}", window.inner_size().width, window.inner_size().height, window.scale_factor(), self.kiosk);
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
        }
        let mut config = surface
            .get_default_config(&gpu.adapter, plan.size.0, plan.size.1)
            .ok_or_else(|| anyhow::anyhow!("surface not supported"))?;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.format = config.format.remove_srgb_suffix();
        config.view_formats = vec![];
        config.desired_maximum_frame_latency = if cfg!(feature = "ios") { 2 } else { 1 };
        surface.configure(&gpu.device, &config);
        #[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(unused_mut))]
        let mut stage = Stage::with_gpu(gpu.clone())?;
        let monitor_hz = window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz())
            .map(|mhz| mhz as f32 / 1000.0);
        #[cfg(feature = "os")]
        let link_hz = tv_app::hdmi_link::HdmiLink::load()
            .and_then(|l| l.mode)
            .map(|(_, _, hz)| hz as f32);
        #[cfg(not(feature = "os"))]
        let link_hz: Option<f32> = None;
        if let Some(hz) = link_hz.or(monitor_hz) {
            self.app.set_refresh_hz(hz);
        }
        if let Some(opts) = self.bench_options.clone() {
            let hz_source = if link_hz.is_some() {
                "the hdmi state file"
            } else if monitor_hz.is_some() {
                "the monitor mode"
            } else {
                "assumed, no display mode was readable"
            };
            let hz = self.app.env.ladder.interval_ms();
            let hz = if hz > 0.0 { 1000.0 / hz } else { 60.0 };
            self.bench = Some(start_bench(
                &opts,
                &mut self.app,
                gpu.clone(),
                &mut stage,
                (config.width, config.height),
                hz,
                hz_source,
            )?);
        }
        #[cfg(all(any(target_os = "linux", target_os = "macos"), feature = "desktop"))]
        if self.bench.is_none() {
            self.app.use_lumina(gpu.clone(), &mut stage);
        }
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
        #[cfg(feature = "os")]
        let hdr_link = tv_app::hdmi_link::HdmiLink::load()
            .and_then(|l| {
                let c = tv_app::edid::display_capability(std::path::Path::new("/sys/class/drm"))?;
                l.hdr_link(c.ycbcr422, c.ycbcr420)
            })
            .unwrap_or(tv_core::hdr::HdrLink::Rgb10);
        #[cfg(not(feature = "os"))]
        let hdr_link = tv_core::hdr::HdrLink::Rgb10;
        let sdr_format = config.format;
        self.app.set_hdr_env(tv_app::controls::HdrEnv {
            display: display_hdr,
            link: Some(hdr_link),
        });
        let pump = FramePump::spawn(
            WindowSurface {
                surface,
                device: gpu.device.clone(),
                queue: gpu.queue.clone(),
                stall: Duration::from_millis(
                    std::env::var("TVBENCH_STALL_ACQUIRE_MS")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                ),
            },
            {
                let window = window.clone();
                move || window.request_redraw()
            },
        );
        {
            let window = window.clone();
            tv_app::wake::install(move || window.request_redraw());
        }
        tv_app::wake::spawn_clock_ticker();
        pump.configure(config.clone());
        self.live = Some(Live {
            pump,
            busy: GpuBusy::new(),
            config,
            stage,
            window,
            last: Instant::now(),
            last_paint: Instant::now(),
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

const SLOW_FRAME_MS: f32 = 30.0;

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.live.is_none()
            && let Err(e) = self.init(event_loop)
        {
            self.failed = Some(e);
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(live) = &self.live else { return };
        let now = Instant::now();
        if tv_app::wake::take() {
            self.external_until = now + tv_app::wake::EXTERNAL_ACTIVE;
        }
        let sources = self
            .app
            .wake_sources(live.stage.tex.in_flight(), now < self.external_until);
        if self.trace_loop {
            self.trace_awake = sources.any();
            log::info!(
                "loop {:.4} since_redraw_ms={:.1} {:?}",
                self.started.elapsed().as_secs_f64(),
                now.duration_since(live.last).as_secs_f64() * 1000.0,
                sources
            );
        }
        match tv_app::wake::next_wake(&sources, live.last, now, self.app.frame_interval()) {
            tv_app::wake::Wake::Sleep(until) => {
                event_loop.set_control_flow(ControlFlow::WaitUntil(until))
            }
            tv_app::wake::Wake::Redraw => {
                live.pump.want_frame();
                live.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(live) = &mut self.live else { return };
        if !matches!(event, WindowEvent::RedrawRequested) {
            live.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Focused(focused) => {
                self.router.window_focus(focused);
                if focused {
                    live.cursor_event(CursorEvent::FocusGained);
                }
            }
            WindowEvent::CursorEntered { .. } => live.cursor_event(CursorEvent::Entered),
            WindowEvent::Resized(size) => {
                live.cursor_event(CursorEvent::Resized);
                live.config.width = size.width.max(1);
                live.config.height = size.height.max(1);
                live.pump.configure(live.config.clone());
                live.window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                live.cursor_event(CursorEvent::Moved);
                self.app.input(Event::PointerMoved(point(position)));
            }
            WindowEvent::CursorLeft { .. } => {
                live.cursor_event(CursorEvent::Left);
                log::trace!("cursor left");
                self.app.input(Event::PointerLeft)
            }
            WindowEvent::MouseInput { state, button, .. } => {
                log::trace!("mouse {button:?} {state:?}");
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
                let now = self.started.elapsed().as_secs_f32();
                if cfg!(feature = "ios") && phase != TouchPhase::Moved {
                    log::debug!(
                        "touch {phase:?} id {} px {:.0},{:.0} {}",
                        t.id,
                        t.location.x,
                        t.location.y,
                        self.app.describe_touch(point(t.location))
                    );
                }
                if self.touch_back.touch(
                    t.id,
                    phase,
                    point(t.location),
                    live.config.width as f32,
                    now,
                ) {
                    let key = |down| Event::Key {
                        key: KeyName::Escape,
                        down,
                        mods: Mods::default(),
                        repeat: false,
                    };
                    self.app.input(key(true));
                    self.app.input(key(false));
                    live.window.request_redraw();
                    return;
                }
                self.touch_slop
                    .set_radius(10.0 * live.window.scale_factor() as f32);
                let Some((phase, at)) = self.touch_slop.filter(t.id, phase, point(t.location))
                else {
                    return;
                };
                self.app.input(Event::Touch { id: t.id, phase, at });
            }
            WindowEvent::Ime(ime) => match ime {
                winit::event::Ime::Preedit(text, cursor) => {
                    self.app.input(Event::Ime(Ime::Preedit { text, cursor }));
                }
                winit::event::Ime::Commit(text) if self.router.ime_commit(&text) => {
                    self.app.input(Event::Ime(Ime::Commit(text)));
                }
                _ => {}
            },
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                if event.logical_key == WKey::Named(NamedKey::F3) {
                    if down && !event.repeat {
                        self.app.toggle_debug_osd();
                        live.window.request_redraw();
                    }
                    return;
                }
                log::trace!(
                    "key {:?} down={} repeat={} text={:?}",
                    event.logical_key, down, event.repeat, event.text
                );
                let key = key_name(&event.logical_key);
                let at = self.started.elapsed().as_secs_f32();
                let events = self.router.window_keyboard(
                    key,
                    down,
                    event.repeat,
                    mods_of(self.mods),
                    event.text.as_deref(),
                    at,
                );
                for ev in events {
                    self.app.input(ev);
                }
                live.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                live.pump.want_frame();
                let now = Instant::now();
                let frame_mark = self.trace_loop.then(tv_app::thread_clock::mark);
                if let (Some(start), Some(end)) = (&frame_mark, &self.trace_last_end) {
                    let gap = tv_app::thread_clock::Span::between(end, start);
                    if gap.wall_ms >= SLOW_FRAME_MS as f64 && self.trace_awake {
                        log::info!(
                            "slow_gap {:.4} {}",
                            self.started.elapsed().as_secs_f64(),
                            gap.describe()
                        );
                    }
                }
                if let Some(b) = &mut self.bench {
                    let t = b.started.elapsed().as_secs_f64();
                    if !b.runner.before_frame(&mut self.app, t) {
                        b.error = b.runner.error.clone();
                        event_loop.exit();
                        return;
                    }
                }
                let at = self.started.elapsed().as_secs_f32();
                for ev in self.router.poll(at) {
                    self.app.input(ev);
                }
                self.router.end_turn();
                let dt = now.duration_since(live.last).as_secs_f32().min(0.1);
                live.last = now;
                let step_started = Instant::now();
                self.app.step(dt);
                let step_ms = step_started.elapsed().as_secs_f32() * 1000.0;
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
                    live.pump.configure(live.config.clone());
                    live.hdr_active = want_hdr;
                }
                live.stage
                    .r
                    .set_hdr_output(want_hdr.then_some(live.display_peak_nits));
                let Some(ready) = live.pump.take() else {
                    live.pump.want_frame();
                    return;
                };
                let frame = ready.frame;
                let acquired_ms = ready.waited.as_secs_f32() * 1000.0;
                let interval_ms = self.app.env.ladder.interval_ms().max(1.0);
                if let Some(hint) = live.busy.note(acquired_ms, interval_ms) {
                    log::warn!("{hint}");
                    self.app
                        .show_toast(&tv_app::frame_pump::toast_text(live.busy.frames_needed(interval_ms)));
                }
                let view = frame.texture.create_view(&Default::default());
                if let Some(line) = self.frame_log.note(
                    acquired_ms,
                    now.duration_since(live.last_paint).as_secs_f32() * 1000.0,
                ) {
                    log::debug!("{line}");
                }
                live.last_paint = now;
                let build_started = Instant::now();
                let p = self.app.paint(
                    &mut live.stage,
                    live.config.width as f32,
                    live.config.height as f32,
                );
                let build_ms = build_started.elapsed().as_secs_f32() * 1000.0;
                let render_started = Instant::now();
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
                let render_ms = render_started.elapsed().as_secs_f32() * 1000.0;
                live.pump.present(frame);
                if let Some(start) = &frame_mark {
                    let end = tv_app::thread_clock::mark();
                    let span = tv_app::thread_clock::Span::between(start, &end);
                    if span.wall_ms >= SLOW_FRAME_MS as f64 {
                        log::info!(
                            "slow_frame {:.4} {} step={step_ms:.1} acquire={acquired_ms:.1} paint={build_ms:.1} render={render_ms:.1}",
                            self.started.elapsed().as_secs_f64(),
                            span.describe()
                        );
                    }
                    self.trace_last_end = Some(end);
                }
                let sources = self
                    .app
                    .wake_sources(live.stage.tex.in_flight(), now < self.external_until);
                if sources.any() || self.bench.is_some() {
                    live.pump.want_frame();
                }
                self.first_frame.note_render(rendered);
                self.app.note_frame(now.elapsed().as_secs_f32() * 1000.0);
                if let Some(b) = &mut self.bench {
                    let t = b.started.elapsed().as_secs_f64();
                    let interval_ms = b
                        .prev_frame
                        .map(|p| now.duration_since(p).as_secs_f32() * 1000.0)
                        .unwrap_or_else(|| now.elapsed().as_secs_f32() * 1000.0);
                    b.prev_frame = Some(now);
                    b.runner.after_frame(
                        &self.app,
                        &live.stage,
                        tv_app::bench::run::FrameTimes {
                            build_ms,
                            present_ms: acquired_ms,
                            total_ms: interval_ms,
                            gpu_ms: None,
                        },
                        t,
                    );
                }
                if self.app.quit {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
}

pub fn run() -> Result<()> {
    run_inner(None)
}

pub fn run_bench(opts: tv_app::bench::options::Options) -> Result<()> {
    run_inner(Some(opts))
}

fn start_bench(
    opts: &tv_app::bench::options::Options,
    app: &mut App,
    gpu: Arc<Gpu>,
    stage: &mut Stage,
    size: (u32, u32),
    hz: f32,
    hz_source: &str,
) -> Result<BenchRun> {
    let scenario = tv_app::bench::scenario::load(&opts.scenario, opts.scenario_dir.as_deref())?;
    let out = opts
        .out_dir
        .clone()
        .unwrap_or_else(tv_app::bench::record::default_dir);
    if opts.passes {
        stage.r.set_pass_profiling(true);
    }
    let meta = tv_app::bench::run::headless_meta(opts, &stage.r.gpu, size, hz, hz_source);
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let recorder = tv_app::bench::record::Recorder::new(&out, meta, unix)?;
    let item = match &opts.item {
        Some(i) => {
            Some(tv_app::bench::source::resolve_item(app, i, &out).map_err(anyhow::Error::msg)?)
        }
        None => None,
    };
    if let Some(q) = opts.quality {
        app.pin_quality_for_run(q);
    }
    tv_app::bench::run::attach_player_for_scenario(
        app,
        gpu,
        stage,
        &scenario,
        tv_app::bench::run::BenchSink::System,
    );
    let sys = tv_app::bench::sysinfo::SysReader::new(tv_app::bench::sysinfo::Roots::real());
    let mut runner = tv_app::bench::run::Runner::new(&scenario, opts, item, recorder, sys)
        .map_err(anyhow::Error::msg)?;
    let watchdog = tv_app::bench::watchdog::Watchdog::spawn(
        tv_app::bench::watchdog::limit_secs(&scenario, opts.play_secs),
        runner.recorder().json_path().to_path_buf(),
        runner.recorder().meta().clone(),
        Box::new(|code| std::process::exit(code)),
    );
    runner.attach_watchdog(watchdog);
    Ok(BenchRun {
        runner,
        started: Instant::now(),
        prev_frame: None,
        error: None,
    })
}

pub fn run_bench_headless(opts: tv_app::bench::options::Options) -> Result<()> {
    let size = opts.size.unwrap_or((1920, 1080));
    let mut stage = Stage::new()?;
    let mut app = App::from_config();
    app.set_refresh_hz(opts.refresh_hz.unwrap_or(60.0));
    app.render_scale_override = opts.render_scale;
    let out = opts
        .out_dir
        .clone()
        .unwrap_or_else(tv_app::bench::record::default_dir);
    let run = tv_app::bench::run::run_headless(
        &opts,
        app,
        &mut stage,
        size,
        &out,
        tv_app::bench::sysinfo::Roots::real(),
    )
    .map_err(anyhow::Error::msg)?;
    tv_app::bench::run::print_summary(&run);
    Ok(())
}

fn run_inner(bench_options: Option<tv_app::bench::options::Options>) -> Result<()> {
    tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut shell = Shell {
        bench_options,
        bench: None,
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
        touch_back: Default::default(),
        touch_slop: tv_app::touch_slop::TouchSlop::new(12.0),
        frame_log: Default::default(),
        first_frame: tv_app::updates::FirstFrame::from_env(),
        external_until: Instant::now(),
        trace_loop: std::env::var("TVBENCH_TRACE_LOOP").is_ok(),
        trace_last_end: None,
        trace_awake: false,
    };
    event_loop.run_app(&mut shell)?;
    if let Some(b) = shell.bench.take() {
        let error = b.error.clone();
        let run = b.runner.finish(&mut shell.app)?;
        tv_app::bench::run::print_summary(&run);
        if let Some(e) = error {
            return Err(anyhow::Error::msg(e));
        }
    }
    match shell.failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
