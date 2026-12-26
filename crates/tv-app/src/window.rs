use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use glass_bench::winit_keys::{key_name_physical, mods_of};
use glass_bench::winit_run::{WindowSafeArea, safe_dp};
use glass_bench_core::input::{Button, Event, Ime, Point, TouchPhase};
use glass_bench_core::text_field::TextState;
use glass_bench_core::text_focus::KeyboardHint;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::cursor_policy::{CursorDriver, CursorEvent, CursorSink};
use tv_app::device_input::InputRouter;
use tv_app::frame_pump::{Acquired, FramePump, FrameSurface, GpuBusy};
use tv_app::stage::Stage;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::ModifiersState;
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
        tv_app::surface_plan::log_configure(config);
        self.surface.configure(&self.device, config);
    }

    fn present(&mut self, frame: Self::Frame) {
        self.queue.present(frame);
    }
}

fn output_now_of(window: &Window) -> Option<lumina_video_core::display_probe::OutputNow> {
    #[cfg(target_os = "linux")]
    {
        let monitor = window.current_monitor().and_then(|m| m.name());
        match lumina_video_core::compositor_output::read_outputs() {
            Ok(outputs) => {
                lumina_video_core::display_probe::output_of_window(&outputs, monitor.as_deref())
                    .cloned()
            }
            Err(why) => {
                log::debug!("compositor output not read: {why}");
                None
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        None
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
    output_read: Instant,
    cursor: CursorDriver,
    transparent_cursor: Option<CustomCursor>,
    ime_on: bool,
    #[cfg(target_os = "android")]
    soft_input: Option<glass_bench::android_input::AndroidInput>,
    hdr_active: bool,
    sdr_format: wgpu::TextureFormat,
    pq_formats: Vec<wgpu::TextureFormat>,
    watch: tv_app::picture_watch::PictureWatch,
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

    fn soft_keyboard(&mut self, want_ime: bool) -> bool {
        #[cfg(target_os = "android")]
        if self.soft_input.is_some() {
            return true;
        }
        self.window.set_ime_allowed(want_ime);
        false
    }

    fn soft_sync(&mut self, show_edge: bool, field: Option<(KeyboardHint, TextState)>) {
        #[cfg(target_os = "android")]
        if let Some(soft) = self.soft_input.as_mut() {
            soft.sync(show_edge, field);
            return;
        }
        let _ = (show_edge, field);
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
    frame_log: tv_app::frame_log::FrameLog,
    started: Instant,
    first_frame: tv_app::updates::FirstFrame,
    external_until: Instant,
    trace_loop: bool,
    trace_last_end: Option<tv_app::thread_clock::Mark>,
    trace_awake: bool,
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
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        if cfg!(target_os = "android") {
            descriptor.flags.remove(wgpu::InstanceFlags::DEBUG);
        }
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(window.clone())?;
        let gpu = {
            let selection = lumina_video_core::capabilities::GpuSelection {
                pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
                masked: wgpu::Features::empty(),
            };
            let (adapter, device, queue) =
                lumina_video_core::capabilities::open_gpu(&instance, Some(&surface), &selection)
                    .map_err(anyhow::Error::msg)?;
            Arc::new(glass_bench_render::Gpu {
                instance,
                adapter,
                device,
                queue,
            })
        };
        tv_app::diag::install_gpu_handlers(&gpu.device, tv_app::diag::diag_dir());
        let adapter = gpu.adapter.get_info();
        log::info!(
            "gpu adapter {:?} backend {:?} driver {:?}",
            adapter.name,
            adapter.backend,
            adapter.driver
        );
        log::info!(
            "display {}x{} scale {:.2} kiosk {}",
            window.inner_size().width,
            window.inner_size().height,
            window.scale_factor(),
            self.kiosk
        );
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
        let surface_caps = surface.get_capabilities(&gpu.adapter);
        config.format = tv_app::surface_plan::window_format(&surface_caps.formats)
            .unwrap_or_else(|| config.format.remove_srgb_suffix());
        if cfg!(feature = "desktop") {
            config.usage |= surface_caps.usages & wgpu::TextureUsages::COPY_SRC;
        }
        config.view_formats = vec![];
        config.desired_maximum_frame_latency = if cfg!(feature = "ios") { 2 } else { 1 };
        tv_app::surface_plan::log_configure(&config);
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
        if self.bench.is_none() {
            self.app.use_lumina(gpu.clone(), &mut stage);
        }
        let offer = lumina_video_core::hdr_surface::surface_offer(&surface_caps);
        let gpu_caps = lumina_video_core::capabilities::gpu_caps(&gpu.adapter, &gpu.device);
        log::info!("window surface offers {}", offer.formats.join(", "));
        let monitor_name = window.current_monitor().and_then(|m| m.name());
        let display_read = lumina_video_core::display_probe::read_window_display(
            std::path::Path::new("/sys/class/drm"),
            monitor_name.as_deref(),
        );
        log::info!("display {:?} read {:?}", monitor_name, display_read);
        #[cfg(feature = "os")]
        let hdr_link = tv_app::hdmi_link::HdmiLink::load()
            .and_then(|l| {
                let c = display_read.as_ref()?.1?;
                l.hdr_link(c.ycbcr422, c.ycbcr420)
            })
            .unwrap_or(tv_core::hdr::HdrLink::Rgb10);
        #[cfg(not(feature = "os"))]
        let hdr_link = tv_core::hdr::HdrLink::Rgb10;
        let sdr_format = config.format;
        self.app.set_hdr_env(tv_app::controls::HdrEnv {
            display: display_read
                .as_ref()
                .map(|r| tv_core::hdr::DisplayHdr::from_edid(r.1.as_ref())),
            link: Some(hdr_link),
            kind: if cfg!(feature = "os") {
                tv_core::hdr::DisplayKind::Tv
            } else {
                tv_core::hdr::DisplayKind::Monitor
            },
            peak_nits: display_read.as_ref().and_then(|r| r.1?.max_nits),
            display_name: None,
            link_text: None,
            surface: Some(lumina_video_core::playback_plan::SurfaceOffer {
                output_now: output_now_of(&window),
                fullscreen: window.fullscreen().is_some(),
                ..offer
            }),
            gpu: Some(gpu_caps),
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
        #[cfg(target_os = "android")]
        let soft_input = {
            use winit::platform::android::ActiveEventLoopExtAndroid;
            let soft = glass_bench::android_input::AndroidInput::attach(event_loop.android_app());
            log::info!(
                "soft keyboard bridge {}",
                if soft.is_some() {
                    "attached"
                } else {
                    "missing"
                }
            );
            soft
        };
        self.live = Some(Live {
            pump,
            busy: GpuBusy::new(),
            config,
            stage,
            window,
            last: Instant::now(),
            last_paint: Instant::now(),
            output_read: Instant::now(),
            cursor,
            transparent_cursor,
            ime_on: false,
            #[cfg(target_os = "android")]
            soft_input,
            hdr_active: false,
            sdr_format,
            pq_formats: tv_app::surface_plan::pq_formats(&surface_caps),
            watch: tv_app::picture_watch::PictureWatch::new(gpu.clone()),
        });
        Ok(())
    }
}

const SLOW_FRAME_MS: f32 = 30.0;

impl ApplicationHandler for Shell {
    fn suspended(&mut self, _: &ActiveEventLoop) {
        if cfg!(target_os = "android") && self.live.take().is_some() {
            log::info!("window suspended, drawing surface dropped");
        }
    }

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
                self.app.note_sleep(until.saturating_duration_since(now));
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
                self.app.set_output_now(output_now_of(&live.window));
                live.window.request_redraw();
            }
            WindowEvent::Moved(_) => self.app.set_output_now(output_now_of(&live.window)),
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
                self.app.input(Event::Touch {
                    id: t.id,
                    phase,
                    at: point(t.location),
                });
                if cfg!(feature = "ios") && phase != TouchPhase::Moved {
                    log::debug!(
                        "touch {phase:?} id {} px {:.0},{:.0} {}",
                        t.id,
                        t.location.x,
                        t.location.y,
                        self.app.describe_touch(point(t.location))
                    );
                }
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
                log::trace!(
                    "key {:?} down={} repeat={} text={:?}",
                    event.logical_key,
                    down,
                    event.repeat,
                    event.text
                );
                let key = key_name_physical(&event.logical_key, &event.physical_key);
                log::debug!(
                    "key mapped {:?} from logical {:?} physical {:?}",
                    key,
                    event.logical_key,
                    event.physical_key
                );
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
                    log::debug!("router event {:?}", ev);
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
                #[cfg(target_os = "android")]
                if let Some(soft) = live.soft_input.as_mut() {
                    for ime in soft.receive() {
                        log::info!("soft keyboard ime {ime:?}");
                        self.app.input(Event::Ime(ime));
                    }
                }
                let step_started = Instant::now();
                self.app.step(dt);
                let step_ms = step_started.elapsed().as_secs_f32() * 1000.0;
                let want_cursor = self.app.cursor_visible();
                live.cursor_update(want_cursor);
                let want_ime = self.app.ime_wanted();
                let reassert = self.app.take_ime_show();
                let show_edge = want_ime && (!live.ime_on || reassert);
                if want_ime != live.ime_on {
                    live.ime_on = want_ime;
                    match live.soft_keyboard(want_ime) {
                        true => {
                            log::info!("ime bridged {want_ime} screen {}", self.app.screen_name())
                        }
                        false => {
                            log::info!("ime allowed {want_ime} screen {}", self.app.screen_name())
                        }
                    }
                }
                live.soft_sync(show_edge, self.app.ime_field());
                if want_ime && let Some(r) = self.app.ime_area() {
                    live.window.set_ime_cursor_area(
                        PhysicalPosition::new(r.x as f64, r.y as f64),
                        PhysicalSize::new(r.w.max(1.0) as f64, r.h.max(1.0) as f64),
                    );
                    log::debug!("ime area {:.0},{:.0} {:.0}x{:.0}", r.x, r.y, r.w, r.h);
                }
                if self.app.take_fullscreen_toggle() {
                    let on = live.window.fullscreen().is_some();
                    live.window
                        .set_fullscreen((!on).then_some(Fullscreen::Borderless(None)));
                    live.cursor_event(CursorEvent::FullscreenChanged);
                }
                self.app
                    .set_window_fullscreen(live.window.fullscreen().is_some());
                if let Some(line) = self.app.take_hdr_decision_line() {
                    log::info!("{line}");
                }
                if self.app.hdr_decision().1.is_some()
                    && live.output_read.elapsed().as_secs_f32()
                        >= tv_app::controls::INFO_REFRESH_SECS
                {
                    live.output_read = Instant::now();
                    self.app.set_output_now(output_now_of(&live.window));
                }
                let hdr_peak = self.app.hdr_output_peak_nits();
                let plan = tv_app::surface_plan::plan_surface(
                    self.app.hdr_decision().0,
                    &[live.sdr_format],
                    &live.pq_formats,
                );
                let want_hdr = plan.is_pq();
                if want_hdr != live.hdr_active {
                    log::info!(
                        "window hdr output {} ({:?}, peak {:?} nits)",
                        if want_hdr { "on" } else { "off" },
                        self.app.hdr_decision().0,
                        hdr_peak
                    );
                    plan.apply_to(&mut live.config);
                    live.pump.configure(live.config.clone());
                    live.hdr_active = want_hdr;
                }
                live.stage
                    .r
                    .set_hdr_output(hdr_peak.filter(|_| plan.is_pq()));
                let Some(ready) = live.pump.take() else {
                    live.pump.want_frame();
                    return;
                };
                let frame = ready.frame;
                let acquired_ms = ready.waited.as_secs_f32() * 1000.0;
                let interval_ms = self.app.env.ladder.interval_ms().max(1.0);
                if let Some(hint) = live.busy.note(acquired_ms, interval_ms) {
                    log::warn!("{hint}");
                    self.app.show_toast(&tv_app::frame_pump::toast_text(
                        live.busy.frames_needed(interval_ms),
                    ));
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
                let scale_factor = live.window.scale_factor();
                self.app.set_screen_facts(
                    scale_factor as f32,
                    safe_dp(&WindowSafeArea(&live.window), scale_factor),
                );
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
                live.watch
                    .frame(&self.app, &frame.texture, live.config.color_space, now);
                let present_started = Instant::now();
                live.pump.present(frame);
                self.app.note_frame_parts(
                    build_ms,
                    render_ms,
                    present_started.elapsed().as_secs_f32() * 1000.0,
                );
                if let Some(line) = self
                    .app
                    .metrics_log_line(self.started.elapsed().as_secs_f64())
                {
                    log::debug!("{line}");
                }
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

#[allow(dead_code)]
pub fn provide_platform() {
    #[cfg(feature = "desktop")]
    tv_app::clipboard::provide_system(tv_app::window_clipboard::ACCESS);
    if cfg!(any(feature = "ios", target_os = "android")) {
        tv_app::osk::provide_system_keyboard();
    }
    if cfg!(feature = "ios") {
        tv_app::provide_sandbox();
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

fn run_inner(bench_options: Option<tv_app::bench::options::Options>) -> Result<()> {
    tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    run_shell(EventLoop::new()?, bench_options)
}

#[allow(dead_code)]
pub fn run_on(event_loop: EventLoop<()>) -> Result<()> {
    run_shell(event_loop, None)
}

fn run_shell(
    event_loop: EventLoop<()>,
    bench_options: Option<tv_app::bench::options::Options>,
) -> Result<()> {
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
