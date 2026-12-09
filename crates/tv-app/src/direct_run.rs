use std::sync::Arc;
use std::time::Instant;

use glass_bench_render::Gpu;
use tv_core::colour::ColourInfo;
use tv_core::hdr::{DisplayHdr, HdrDecision, HdrLink, SdrReason};

use crate::app::App;
use crate::direct_display::{DirectDisplay, DrmDevice, Hotplug, Seat};
use crate::display_backend::{DisplayBackend, OutputMode, PresentOutcome};
use crate::present::{HDR_FORMAT, SurfacePlan, plan_surface};
use crate::stage::Stage;
use crate::updates::FirstFrame;

pub type DrawFn<'a> = dyn FnMut(&wgpu::TextureView, wgpu::TextureFormat, (u32, u32)) -> bool + 'a;

pub trait FrameTarget {
    fn formats(&self) -> Vec<wgpu::TextureFormat>;
    fn pq_formats(&self) -> Vec<wgpu::TextureFormat>;
    fn configure(&mut self, size: (u32, u32), plan: SurfacePlan) -> Result<(), String>;
    fn draw(&mut self, f: &mut DrawFn) -> bool;
}

pub struct OffscreenTarget {
    gpu: Arc<Gpu>,
    texture: Option<wgpu::Texture>,
    pub supports_pq: bool,
    pub presented: u32,
    pub configured: Vec<((u32, u32), SurfacePlan)>,
}

impl OffscreenTarget {
    pub fn new(gpu: Arc<Gpu>) -> OffscreenTarget {
        OffscreenTarget {
            gpu,
            texture: None,
            supports_pq: true,
            presented: 0,
            configured: Vec::new(),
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
}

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
    last_mode: Option<OutputMode>,
    last_plan: Option<SurfacePlan>,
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
            last_mode: None,
            last_plan: None,
        }
    }

    pub fn tick(&mut self, dt: f32) -> Result<PresentOutcome, String> {
        let (decision, colour) = self.app.hdr_decision(self.display_hdr, self.link);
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
        let effective = if hdr {
            decision
        } else {
            HdrDecision::Sdr(SdrReason::LinkCannotCarryHdr)
        };
        let plan = plan_surface(effective, &self.target.formats(), &self.target.pq_formats());
        if self.last_plan != Some(plan) || self.last_mode != Some(mode) {
            self.target.configure((mode.width, mode.height), plan)?;
            self.app.set_refresh_hz(mode.refresh_mhz as f32 / 1000.0);
            self.last_plan = Some(plan);
            self.last_mode = Some(mode);
        }
        self.stage
            .r
            .set_hdr_output((plan.format == HDR_FORMAT).then_some(self.peak_nits));
        let app = &mut self.app;
        let stage = &mut self.stage;
        let rendered = self.target.draw(&mut |view, format, size| {
            let p = app.paint(stage, size.0 as f32, size.1 as f32);
            match stage.r.render_to(&p, Some((view, format))) {
                Ok(()) => true,
                Err(e) => {
                    log::error!("render: {e}");
                    false
                }
            }
        });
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
pub use real::run;

#[cfg(all(feature = "direct-drm", target_os = "linux"))]
mod real {
    #![allow(unsafe_code)]

    use std::time::Duration;

    use anyhow::{Context, Result, anyhow};

    use super::*;
    use crate::direct_display::Seat;
    use crate::drm_device::KmsDevice;
    use crate::drm_device::real::DrmKms;
    use crate::libseat::LibseatSeat;
    use crate::kms_scanout::{KmsScanout, ScanoutTarget};
    use crate::uevent::{UdevHotplug, netlink::NetlinkUevents};

    fn card_path() -> Result<String> {
        let over = std::env::var("TVBENCH_DRM_CARD").ok();
        let card = crate::display_card::display_card(over.as_deref())
            .map_err(|e| fail("discover card", e))?;
        log::info!("display card {}: {}", card.path, card.reason);
        Ok(card.path)
    }

    pub fn run() -> Result<()> {
        tv_app_diag();
        let first_frame = FirstFrame::from_env();
        let mut seat = LibseatSeat::open().map_err(|e| fail("seat", e))?;
        let card = card_path()?;
        eprintln!("direct display card {card}");
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let (gpu, zero_copy) = match crate::dmabuf::open_gpu(instance.clone()) {
            Ok((gpu, _)) => {
                let gpu = Arc::new(gpu);
                match crate::dmabuf::export_image(&gpu, 64, 64) {
                    Ok(_) => {
                        eprintln!("scanout path: zero copy dma-buf, linear");
                        (gpu, true)
                    }
                    Err(e) => {
                        eprintln!("scanout path: dumb buffer readback, export failed: {e}");
                        (gpu, false)
                    }
                }
            }
            Err(e) => {
                eprintln!("scanout path: dumb buffer readback, {e}");
                (
                    Arc::new(Gpu::with_instance(instance, None).context("direct display: gpu")?),
                    false,
                )
            }
        };
        log::info!("render adapter {}", gpu.adapter_name());
        seat.open_device(&card).map_err(|e| fail("open card", e))?;
        let fd = seat
            .device_fd()
            .ok_or_else(|| anyhow!("direct display: the seat gave no DRM fd"))?;
        let kms = DrmKms::from_seat_fd(fd).map_err(|e| fail("connector", e))?;
        let connector_id = kms.connector_id();
        let plane = kms.primary_plane();
        let mut device = KmsDevice::new(kms).map_err(|e| fail("kms", e))?;
        let mode = device.connected_mode();
        let capability = device.kms().display_capability();
        let hotplug = UdevHotplug::new(NetlinkUevents::open().map_err(|e| fail("udev", e))?);
        log::info!("connector {connector_id}, primary plane {plane:?}, mode {mode:?}");
        let scanout = KmsScanout::open(fd).map_err(|e| fail("scanout", e))?;
        crate::diag::install_gpu_handlers(&gpu.device, crate::diag::diag_dir());
        let mut app = App::from_config();
        app.use_system_clipboard();
        crate::remote_boot::attach_from_env(&mut app);
        #[allow(unused_mut)]
        let mut stage = Stage::with_gpu(gpu.clone())?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        app.use_lumina(gpu.clone(), &mut stage);
        let display = DirectDisplay::adopt(seat, hotplug, device);
        let mut target = ScanoutTarget::new(gpu, scanout);
        if zero_copy {
            target.allow_zero_copy();
        }
        let mut lp = DirectLoop::new(app, stage, display, target, first_frame);
        lp.display_hdr = capability
            .as_ref()
            .map(crate::edid::display_hdr_from_capability);
        if let Some(p) = capability.as_ref().and_then(|c| c.max_nits) {
            lp.peak_nits = p;
        }
        lp.app.set_hdr_env(crate::controls::HdrEnv {
            display: lp.display_hdr,
            link: Some(lp.link),
        });
        let mut router = crate::device_input::InputRouter::from_env(true, true);
        let started = Instant::now();
        let mut last = Instant::now();
        loop {
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32().min(0.1);
            last = now;
            for ev in router.poll(started.elapsed().as_secs_f32()) {
                lp.app.input(ev);
            }
            match lp.tick(dt) {
                Ok(PresentOutcome::Paused) | Ok(PresentOutcome::NoDisplay) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Ok(_) => {}
                Err(e) => return Err(fail("present", e)),
            }
            if let Some(e) = lp.target.take_failure() {
                return Err(fail("scanout", e));
            }
            if lp.app.quit {
                return Ok(());
            }
        }
    }

    fn tv_app_diag() {
        crate::diag::install_panic_hook(crate::diag::diag_dir());
    }

    fn fail(stage: &str, reason: String) -> anyhow::Error {
        let line = format!("direct display failed at {stage}: {reason}");
        log::error!("{line}");
        eprintln!("{line}");
        anyhow!(line)
    }
}

#[cfg(not(all(feature = "direct-drm", target_os = "linux")))]
pub fn run() -> anyhow::Result<()> {
    let line = "direct display requested but this build has no direct-drm support";
    eprintln!("{line}");
    Err(anyhow::anyhow!(line))
}

pub fn direct_selected(value: Option<&str>) -> bool {
    value == Some("direct")
}

pub fn direct_requested() -> bool {
    direct_selected(std::env::var("TVBENCH_DISPLAY").ok().as_deref())
}
