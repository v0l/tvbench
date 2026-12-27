use std::sync::Arc;
use std::time::Instant;

use glass_bench_render::Gpu;
use tv_core::colour::ColourInfo;
use tv_core::hdr::{DisplayHdr, HdrDecision, HdrLink, SdrReason};

use crate::app::App;
use crate::direct_display::{DirectDisplay, DrmDevice, Hotplug, Seat};
use crate::display_backend::{DisplayBackend, OutputMode, PresentOutcome};
use crate::stage::Stage;
use crate::surface_plan::{HDR_FORMAT, SurfacePlan, plan_surface};
use crate::updates::FirstFrame;

pub type DrawFn<'a> = dyn FnMut(&wgpu::TextureView, wgpu::TextureFormat, (u32, u32)) -> bool + 'a;

pub trait FrameTarget {
    fn formats(&self) -> Vec<wgpu::TextureFormat>;
    fn pq_formats(&self) -> Vec<wgpu::TextureFormat>;
    fn configure(&mut self, size: (u32, u32), plan: SurfacePlan) -> Result<(), String>;
    fn draw(&mut self, f: &mut DrawFn) -> bool;
    fn set_source(&mut self, _size: (u32, u32)) {}
    fn match_refresh(
        &mut self,
        _policy: tv_core::refresh::Match,
        _want: tv_core::refresh::Want,
    ) -> Result<Option<tv_core::refresh::Mode>, String> {
        Ok(None)
    }
}

pub struct OffscreenTarget {
    gpu: Arc<Gpu>,
    texture: Option<wgpu::Texture>,
    pub supports_pq: bool,
    pub presented: u32,
    pub configured: Vec<((u32, u32), SurfacePlan)>,
    pub modes: Vec<tv_core::refresh::Mode>,
    pub desktop: Option<tv_core::refresh::Mode>,
    pub current: Option<tv_core::refresh::Mode>,
}

impl OffscreenTarget {
    pub fn new(gpu: Arc<Gpu>) -> OffscreenTarget {
        OffscreenTarget {
            gpu,
            texture: None,
            supports_pq: true,
            presented: 0,
            configured: Vec::new(),
            modes: Vec::new(),
            desktop: None,
            current: None,
        }
    }
}

impl FrameTarget for OffscreenTarget {
    fn formats(&self) -> Vec<wgpu::TextureFormat> {
        vec![wgpu::TextureFormat::Bgra8Unorm]
    }

    fn pq_formats(&self) -> Vec<wgpu::TextureFormat> {
        if self.supports_pq {
            vec![HDR_FORMAT]
        } else {
            Vec::new()
        }
    }

    fn configure(&mut self, size: (u32, u32), plan: SurfacePlan) -> Result<(), String> {
        self.texture = Some(self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen direct target"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: plan.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        }));
        self.configured.push((size, plan));
        Ok(())
    }

    fn draw(&mut self, f: &mut DrawFn) -> bool {
        let Some(tex) = &self.texture else {
            return false;
        };
        let view = tex.create_view(&Default::default());
        let size = (tex.width(), tex.height());
        let ok = f(&view, tex.format(), size);
        if ok {
            self.presented += 1;
        }
        ok
    }

    fn match_refresh(
        &mut self,
        policy: tv_core::refresh::Match,
        want: tv_core::refresh::Want,
    ) -> Result<Option<tv_core::refresh::Mode>, String> {
        let Some(desktop) = self.desktop else {
            return Ok(None);
        };
        let current = self.current.unwrap_or(desktop);
        match tv_core::refresh::target(policy, want, &self.modes, desktop) {
            Some(m) if m != current => {
                self.current = Some(m);
                Ok(Some(m))
            }
            _ => Ok(None),
        }
    }
}

pub const NO_EDID_NOTICE: &str =
    "The display did not identify itself. Check the HDMI cable if the picture looks wrong";

const STILL_WIDTH: u32 = 1280;

pub struct DirectLoop<S, H, D, T> {
    pub app: App,
    pub stage: Stage,
    pub display: DirectDisplay<S, H, D>,
    pub target: T,
    pub display_hdr: Option<DisplayHdr>,
    pub link: HdrLink,
    pub peak_nits: f32,
    pub first_frame: FirstFrame,
    pub frames: u32,
    pub redraw_unchanged: bool,
    drawn_key: Option<u64>,
    last_mode: Option<OutputMode>,
    last_plan: Option<SurfacePlan>,
    switched: Option<tv_core::refresh::Mode>,
    started: Instant,
    pub last_metrics_line: Option<String>,
}

impl<S: Seat, H: Hotplug, D: DrmDevice, T: FrameTarget> DirectLoop<S, H, D, T> {
    pub fn new(
        app: App,
        stage: Stage,
        display: DirectDisplay<S, H, D>,
        target: T,
        first_frame: FirstFrame,
    ) -> Self {
        DirectLoop {
            app,
            stage,
            display,
            target,
            display_hdr: None,
            link: HdrLink::Rgb10,
            peak_nits: glass_bench_render::tonemap::DEFAULT_DISPLAY_PEAK_NITS as f32,
            first_frame,
            frames: 0,
            redraw_unchanged: false,
            drawn_key: None,
            last_mode: None,
            last_plan: None,
            switched: None,
            started: Instant::now(),
            last_metrics_line: None,
        }
    }

    pub fn write_still(&mut self, path: &std::path::Path, w: f32, h: f32) -> Result<(), String> {
        let p = self.app.paint(&mut self.stage, w, h);
        self.stage.r.render(&p).map_err(|e| e.to_string())?;
        let (fw, fh, rgba) = self.stage.r.read_rgba().map_err(|e| e.to_string())?;
        let small = glass_bench_render::frames::downscale(
            &glass_bench_render::frames::Frame { w: fw, h: fh, rgba },
            STILL_WIDTH,
        );
        glass_bench_render::image_out::write_png(path, small.w, small.h, &small.rgba)
            .map_err(|e| e.to_string())
    }

    pub fn relinked(&mut self, device: D) {
        self.display.replace_device(device);
        self.last_mode = None;
        self.last_plan = None;
        self.switched = None;
        self.drawn_key = None;
    }

    pub fn tick(&mut self, dt: f32) -> Result<PresentOutcome, String> {
        let (decision, colour) = self.app.hdr_decision();
        if let Some(line) = self.app.take_hdr_decision_line() {
            log::info!("{line}");
        }
        self.tick_with(decision, colour, dt)
    }

    pub fn tick_with(
        &mut self,
        decision: HdrDecision,
        colour: Option<ColourInfo>,
        dt: f32,
    ) -> Result<PresentOutcome, String> {
        let started = Instant::now();
        self.app.step(dt);
        if let Some(line) = self
            .app
            .metrics_log_line(self.started.elapsed().as_secs_f64())
        {
            log::info!("{line}");
            self.last_metrics_line = Some(line);
        }
        let decision = if decision.is_hdr() && !self.target.pq_formats().contains(&HDR_FORMAT) {
            HdrDecision::Sdr(SdrReason::DisplayHasNoPq)
        } else {
            decision
        };
        let outcome = self.display.present(decision, colour.as_ref())?;
        let hdr = match &outcome {
            PresentOutcome::Presented { hdr, .. } => *hdr,
            PresentOutcome::HdrFallback { .. } => false,
            PresentOutcome::Paused | PresentOutcome::NoDisplay => return Ok(outcome),
        };
        let mode = self.display.mode().ok_or("no output mode")?;
        if let Some(m) = self
            .target
            .match_refresh(self.app.refresh_match(), self.app.refresh_want())?
        {
            log::info!(
                "output mode {}x{} at {:.3} Hz for the video",
                m.width,
                m.height,
                m.refresh_mhz as f32 / 1000.0
            );
            self.switched = Some(m);
            self.last_mode = None;
        }
        let mode = match self.switched {
            Some(m) => OutputMode {
                width: m.width,
                height: m.height,
                refresh_mhz: m.refresh_mhz,
                ..mode
            },
            None => mode,
        };
        let effective = if hdr {
            decision
        } else {
            HdrDecision::Sdr(SdrReason::LinkCannotCarryHdr)
        };
        let plan = plan_surface(effective, &self.target.formats(), &self.target.pq_formats());
        if self.last_plan != Some(plan) || self.last_mode != Some(mode) {
            self.target.configure((mode.width, mode.height), plan)?;
            self.drawn_key = None;
            self.app.set_refresh_hz(mode.refresh_mhz as f32 / 1000.0);
            self.last_plan = Some(plan);
            self.last_mode = Some(mode);
        }
        self.stage
            .r
            .set_hdr_output(plan.is_pq().then_some(self.peak_nits));
        let app = &mut self.app;
        let stage = &mut self.stage;
        let redraw_unchanged = self.redraw_unchanged;
        let drawn_key = &mut self.drawn_key;
        let (pw, ph) = self.last_mode.map_or((0, 0), |m| (m.width, m.height));
        self.target
            .set_source(stage.r.target_size(pw as f32, ph as f32));
        let mut parts = None;
        let draw_started = Instant::now();
        let rendered = self.target.draw(&mut |view, format, _| {
            let build_started = Instant::now();
            let p = app.paint(stage, pw as f32, ph as f32);
            let build_ms = build_started.elapsed().as_secs_f32() * 1000.0;
            let key = stage.r.frame_key(&p);
            if !redraw_unchanged && key.is_some() && key == *drawn_key {
                return false;
            }
            let render_started = Instant::now();
            let drawn = stage.r.render_to(&p, Some((view, format)));
            parts = Some((build_ms, render_started.elapsed().as_secs_f32() * 1000.0));
            match drawn {
                Ok(()) => {
                    *drawn_key = key;
                    true
                }
                Err(e) => {
                    *drawn_key = None;
                    log::error!("render: {e}");
                    false
                }
            }
        });
        if let Some((build_ms, render_ms)) = parts {
            let drawn_ms = draw_started.elapsed().as_secs_f32() * 1000.0;
            self.app.note_frame_parts(
                build_ms,
                render_ms,
                (drawn_ms - build_ms - render_ms).max(0.0),
            );
        }
        if rendered {
            self.frames += 1;
            self.first_frame.note_presented();
            self.app
                .note_frame(started.elapsed().as_secs_f32() * 1000.0);
        }
        Ok(outcome)
    }
}

#[cfg(all(feature = "direct-drm", target_os = "linux"))]
pub use real::{run, run_bench};

#[cfg(all(feature = "direct-drm", target_os = "linux"))]
mod real {
    #![allow(unsafe_code)]

    use std::time::Duration;

    use anyhow::{Context, Result, anyhow};

    use super::*;
    use crate::direct_display::Seat;
    use crate::drm_device::KmsDevice;
    use crate::drm_device::real::DrmKms;
    use crate::kms_scanout::{KmsScanout, ScanoutTarget};
    use crate::libseat::LibseatSeat;
    use crate::uevent::{UdevHotplug, netlink::NetlinkUevents};

    fn card_path() -> Result<String> {
        let over = std::env::var("TVBENCH_DRM_CARD").ok();
        let card = crate::display_card::display_card(over.as_deref())
            .map_err(|e| fail("discover card", e))?;
        log::info!("display card {}: {}", card.path, card.reason);
        Ok(card.path)
    }

    pub fn run() -> Result<()> {
        run_with(None)
    }

    pub fn run_bench(opts: crate::bench::options::Options) -> Result<()> {
        run_with(Some(opts))
    }

    fn start_bench(
        opts: &crate::bench::options::Options,
        app: &mut App,
        gpu: Arc<Gpu>,
        stage: &mut Stage,
        size: (u32, u32),
        hz: f32,
    ) -> Result<crate::bench::run::Runner> {
        use crate::bench::{record, run, scenario, source, sysinfo, watchdog};
        let scenario = scenario::load(&opts.scenario, opts.scenario_dir.as_deref())?;
        let out = opts.out_dir.clone().unwrap_or_else(record::default_dir);
        let meta = run::headless_meta(opts, &stage.r.gpu, size, hz, "the direct display mode");
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let recorder = record::Recorder::new(&out, meta, unix)?;
        let item = match &opts.item {
            Some(i) => Some(source::resolve_item(app, i, &out).map_err(anyhow::Error::msg)?),
            None => None,
        };
        if let Some(q) = opts.quality {
            app.pin_quality_for_run(q);
        }
        run::attach_player_for_scenario(app, gpu, stage, &scenario, run::BenchSink::System);
        let sys = sysinfo::SysReader::new(sysinfo::Roots::real());
        let mut runner =
            run::Runner::new(&scenario, opts, item, recorder, sys).map_err(anyhow::Error::msg)?;
        runner.attach_watchdog(watchdog::Watchdog::spawn(
            watchdog::limit_secs(&scenario, opts.play_secs),
            runner.recorder().json_path().to_path_buf(),
            runner.recorder().meta().clone(),
            Box::new(|code| std::process::exit(code)),
        ));
        Ok(runner)
    }

    fn run_with(bench: Option<crate::bench::options::Options>) -> Result<()> {
        tv_app_diag();
        let first_frame = FirstFrame::from_env();
        let mut seat = LibseatSeat::open().map_err(|e| fail("seat", e))?;
        let card = card_path()?;
        log::info!("direct display card {card}");
        seat.open_device(&card).map_err(|e| fail("open card", e))?;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let (gpu, zero_copy) = match crate::dmabuf::open_gpu(instance.clone()) {
            Ok((gpu, _)) => {
                let gpu = Arc::new(gpu);
                match crate::dmabuf::export_image(&gpu, 64, 64) {
                    Ok(_) => {
                        log::info!("scanout path: zero copy dma-buf, linear");
                        (gpu, true)
                    }
                    Err(e) => {
                        log::warn!("scanout path: dumb buffer readback, export failed: {e}");
                        (gpu, false)
                    }
                }
            }
            Err(e) => {
                log::warn!("scanout path: dumb buffer readback, {e}");
                (
                    Arc::new({
                        let selection = lumina_video_core::capabilities::GpuSelection {
                            pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
                            masked: wgpu::Features::empty(),
                        };
                        let (adapter, device, queue) =
                            lumina_video_core::capabilities::open_gpu(&instance, None, &selection)
                                .map_err(anyhow::Error::msg)
                                .context("direct display: gpu")?;
                        Gpu {
                            instance,
                            adapter,
                            device,
                            queue,
                        }
                    }),
                    false,
                )
            }
        };
        log::info!("render adapter {}", gpu.adapter_name());
        let fd = seat
            .device_fd()
            .ok_or_else(|| anyhow!("direct display: the seat gave no DRM fd"))?;
        let mut watch = crate::link_watch::LinkWatch::default();
        let (device, scanout, capability) = wait_open(&mut watch, &card, fd);
        let mode = device.connected_mode();
        let hotplug = UdevHotplug::new(NetlinkUevents::open().map_err(|e| fail("udev", e))?);
        log::info!("direct display mode {mode:?}");
        crate::diag::install_gpu_handlers(&gpu.device, crate::diag::diag_dir());
        let mut app = App::from_config();
        app.use_system_clipboard();
        crate::remote_boot::attach_from_env(&mut app);
        let mut stage = Stage::with_gpu(gpu.clone())?;
        if bench.is_none() {
            app.use_lumina(gpu.clone(), &mut stage);
        }
        let bench_size = scanout.size();
        let bench_hz = scanout.refresh_mhz() as f32 / 1000.0;
        let mut runner = match &bench {
            Some(opts) => {
                app.set_refresh_hz(bench_hz);
                Some(start_bench(
                    opts,
                    &mut app,
                    gpu.clone(),
                    &mut stage,
                    bench_size,
                    bench_hz,
                )?)
            }
            None => None,
        };
        let display = DirectDisplay::adopt(seat, hotplug, device);
        let mut target = ScanoutTarget::new(gpu, scanout);
        if zero_copy {
            target.allow_zero_copy();
        }
        let mut lp = DirectLoop::new(app, stage, display, target, first_frame);
        lp.redraw_unchanged = runner.is_some();
        {
            let main = std::thread::current();
            crate::wake::install(move || main.unpark());
        }
        crate::wake::spawn_clock_ticker();
        let mut external_until = Instant::now();
        let mut last_redraw = Instant::now();
        let mut last_sources = None;
        apply_capability(&mut lp, &capability);
        let mut router = crate::device_input::InputRouter::direct(Some(Box::new(
            crate::device_input::DeviceInput::start(),
        )));
        let trace_input = std::env::var_os("TVBENCH_TRACE").is_some();
        let mut settle_at: Option<Instant> = None;
        let mut still_count = 0u32;
        let started = Instant::now();
        let mut last = Instant::now();
        let mut prev_frame: Option<Instant> = None;
        loop {
            if runner.is_none() {
                let now = Instant::now();
                if crate::wake::take() {
                    external_until = now + crate::wake::EXTERNAL_ACTIVE;
                }
                let sources = lp
                    .app
                    .wake_sources(lp.stage.tex.in_flight(), now < external_until);
                if last_sources != Some(sources) {
                    log::debug!("wake sources {sources:?}");
                    last_sources = Some(sources);
                }
                if let crate::wake::Wake::Sleep(until) =
                    crate::wake::next_wake(&sources, last_redraw, now, lp.app.frame_interval())
                {
                    lp.app.note_sleep(until.saturating_duration_since(now));
                    std::thread::park_timeout(until.saturating_duration_since(now));
                    continue;
                }
                last_redraw = now;
            }
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32().min(0.1);
            last = now;
            if let Some(r) = runner.as_mut()
                && !r.before_frame(&mut lp.app, started.elapsed().as_secs_f64())
            {
                let error = r.error.clone();
                if let Some(r) = runner.take() {
                    let run = r.finish(&mut lp.app)?;
                    crate::bench::run::print_summary(&run);
                }
                return match error {
                    Some(e) => Err(fail("bench", e)),
                    None => Ok(()),
                };
            }
            for ev in router.poll(started.elapsed().as_secs_f32()) {
                if trace_input {
                    log::info!("input {ev:?}");
                } else {
                    log::trace!("input {ev:?}");
                }
                lp.app.input(ev);
                settle_at = Some(now + Duration::from_millis(900));
                if trace_input {
                    log::info!("state {}", lp.app.input_state());
                }
            }
            if trace_input
                && settle_at.is_some_and(|t| now >= t)
                && let Some(mode) = lp.display.mode()
            {
                settle_at = None;
                log::info!(
                    "{}",
                    lp.app.focus_trace(mode.width as f32, mode.height as f32)
                );
                if let Some(dir) = std::env::var_os("TVBENCH_STILL_DIR") {
                    still_count += 1;
                    let path = std::path::Path::new(&dir).join(format!("{still_count:03}.png"));
                    match lp.write_still(&path, mode.width as f32, mode.height as f32) {
                        Ok(()) => log::info!("still {}", path.display()),
                        Err(e) => log::warn!("still {}: {e}", path.display()),
                    }
                }
            }
            let frames_before = lp.frames;
            let mut lost = match lp.tick(dt) {
                Ok(PresentOutcome::Paused) | Ok(PresentOutcome::NoDisplay) => {
                    std::thread::sleep(Duration::from_millis(20));
                    None
                }
                Ok(_) => None,
                Err(e) => Some(e),
            };
            if let Some(e) = lp.target.take_failure() {
                lost.get_or_insert(e);
            }
            if let Some(reason) = lost {
                log::warn!("display lost: {reason}");
                if let Some(line) = watch.lost(Instant::now()) {
                    log::info!("{line}");
                }
                let (device, scanout, capability) = wait_open(&mut watch, &card, fd);
                lp.relinked(device);
                lp.target.replace_scanout(scanout);
                apply_capability(&mut lp, &capability);
                last = Instant::now();
                continue;
            }
            if let Some(r) = runner.as_mut()
                && lp.frames > frames_before
            {
                let interval_ms = prev_frame
                    .map(|p| now.duration_since(p).as_secs_f32() * 1000.0)
                    .unwrap_or_else(|| now.elapsed().as_secs_f32() * 1000.0);
                prev_frame = Some(now);
                r.after_frame(
                    &lp.app,
                    &lp.stage,
                    crate::bench::run::FrameTimes {
                        build_ms: now.elapsed().as_secs_f32() * 1000.0,
                        present_ms: lp.target.scanout().stats.copy_ms,
                        total_ms: interval_ms,
                        gpu_ms: Some(lp.target.scanout().stats.gpu_ms),
                    },
                    started.elapsed().as_secs_f64(),
                );
            }
            if lp.app.quit {
                return Ok(());
            }
        }
    }

    #[derive(Clone, Default)]
    pub struct DisplayRead {
        pub hdr: Option<lumina_video_core::display_probe::EdidHdr>,
        pub name: Option<String>,
        pub edid_read: bool,
        pub ramp: Option<String>,
    }

    type Link = (KmsDevice<DrmKms>, KmsScanout, DisplayRead);

    fn open_link(fd: i32) -> Result<Link, String> {
        let kms = DrmKms::from_seat_fd(fd)?;
        let mut device = KmsDevice::new(kms)?;
        let edid = device.kms().edid();
        let mut capability = DisplayRead {
            hdr: edid
                .as_deref()
                .and_then(lumina_video_core::display_probe::parse_edid_hdr),
            name: edid.as_deref().and_then(tv_core::hdr::edid_monitor_name),
            edid_read: edid.as_ref().is_some_and(|e| !e.is_empty()),
            ramp: None,
        };
        let scanout = KmsScanout::open(fd)?;
        capability.ramp = crate::display_cli::colour_ramp(
            std::path::Path::new(crate::display_cli::DRI_DIR),
            scanout.connector_name(),
        );
        if let Some(why) = &capability.ramp {
            log::warn!("{why}");
        }
        Ok((device, scanout, capability))
    }

    fn wait_open(watch: &mut crate::link_watch::LinkWatch, card: &str, fd: i32) -> Link {
        let sysfs = std::path::PathBuf::from(crate::display_card::SYSFS_DRM);
        watch.reopen(
            &mut Instant::now,
            &mut std::thread::sleep,
            &mut || crate::link_watch::card_connected(&sysfs, card),
            &mut || open_link(fd),
        )
    }

    fn apply_capability<
        S: Seat,
        H: crate::direct_display::Hotplug,
        D: crate::direct_display::DrmDevice,
        T: FrameTarget,
    >(
        lp: &mut DirectLoop<S, H, D, T>,
        read: &DisplayRead,
    ) {
        let capability = read.hdr.as_ref();
        lp.display_hdr = (read.edid_read || capability.is_some())
            .then(|| tv_core::hdr::DisplayHdr::from_edid(capability));
        lp.peak_nits = capability
            .and_then(|c| c.max_nits)
            .unwrap_or(glass_bench_render::tonemap::DEFAULT_DISPLAY_PEAK_NITS as f32);
        lp.app.set_hdr_env(crate::controls::HdrEnv {
            display: lp.display_hdr,
            link: Some(lp.link),
            kind: tv_core::hdr::DisplayKind::Tv,
            peak_nits: capability.and_then(|c| c.max_nits),
            display_name: read.name.clone(),
            link_text: lp.display.device().connected_mode().map(|m| {
                format!(
                    "{}x{} {:.0} Hz, {} (from the DRM mode)",
                    m.width,
                    m.height,
                    m.refresh_mhz as f32 / 1000.0,
                    lp.link.label()
                )
            }),
            surface: None,
            gpu: None,
            output_ramp: read.ramp.clone(),
        });
        if !read.edid_read {
            log::warn!("display gave no EDID, using the connector's own mode list and SDR");
            lp.app.show_toast(NO_EDID_NOTICE);
        }
    }

    fn tv_app_diag() {
        crate::diag::install_panic_hook(crate::diag::diag_dir());
    }

    fn fail(stage: &str, reason: String) -> anyhow::Error {
        let line = format!("direct display failed at {stage}: {reason}");
        log::error!("{line}");
        anyhow!(line)
    }
}

#[cfg(not(all(feature = "direct-drm", target_os = "linux")))]
pub fn run() -> anyhow::Result<()> {
    let line = "direct display requested but this build has no direct-drm support";
    log::error!("{line}");
    Err(anyhow::anyhow!(line))
}

#[cfg(not(all(feature = "direct-drm", target_os = "linux")))]
pub fn run_bench(_opts: crate::bench::options::Options) -> anyhow::Result<()> {
    run()
}

pub fn direct_selected(value: Option<&str>) -> bool {
    value == Some("direct")
}

pub fn direct_requested() -> bool {
    direct_selected(std::env::var("TVBENCH_DISPLAY").ok().as_deref())
}
