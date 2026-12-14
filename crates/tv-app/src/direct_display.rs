use tv_core::colour::{ColourInfo, ContentLight, MasteringDisplay};
use tv_core::hdr::HdrDecision;

use crate::display_backend::{DisplayBackend, OutputMode, PixelFormat, PresentOutcome};
use crate::drm_hdr::{DrmConnector, FakeConnector, apply_decision};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatEvent {
    Enabled,
    Disabled,
}

pub trait Seat {
    fn open_device(&mut self, path: &str) -> Result<(), String>;
    fn poll(&mut self) -> Vec<SeatEvent>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotplugEvent {
    ConnectorChanged,
}

pub trait Hotplug {
    fn poll(&mut self) -> Vec<HotplugEvent>;
}

pub trait DrmDevice: DrmConnector {
    fn connected_mode(&self) -> Option<OutputMode>;
    fn flip(&mut self, format: PixelFormat) -> Result<(), String>;
    fn refresh(&mut self) {}
}

pub const MAX_BPC: &str = "max bpc";

#[derive(Clone, Copy, Debug, PartialEq)]
struct Applied {
    decision: HdrDecision,
    mastering: Option<MasteringDisplay>,
    light: Option<ContentLight>,
}

pub struct DirectDisplay<S, H, D> {
    seat: S,
    hotplug: H,
    dev: D,
    active: bool,
    mode: Option<OutputMode>,
    applied: Option<Applied>,
    fell_back: Option<String>,
}

impl<S: Seat, H: Hotplug, D: DrmDevice> DirectDisplay<S, H, D> {
    pub fn open(mut seat: S, hotplug: H, dev: D, card: &str) -> Result<Self, String> {
        seat.open_device(card)?;
        let mode = dev.connected_mode();
        Ok(DirectDisplay {
            seat,
            hotplug,
            dev,
            active: true,
            mode,
            applied: None,
            fell_back: None,
        })
    }

    pub fn adopt(seat: S, hotplug: H, dev: D) -> Self {
        let mode = dev.connected_mode();
        DirectDisplay {
            seat,
            hotplug,
            dev,
            active: true,
            mode,
            applied: None,
            fell_back: None,
        }
    }

    pub fn device(&self) -> &D {
        &self.dev
    }

    pub fn device_mut(&mut self) -> &mut D {
        &mut self.dev
    }

    pub fn seat_mut(&mut self) -> &mut S {
        &mut self.seat
    }

    pub fn hotplug_mut(&mut self) -> &mut H {
        &mut self.hotplug
    }

    pub fn replace_device(&mut self, dev: D) {
        self.hotplug.poll();
        self.mode = dev.connected_mode();
        self.dev = dev;
        self.applied = None;
        self.fell_back = None;
    }

    fn drain_events(&mut self) {
        for e in self.seat.poll() {
            match e {
                SeatEvent::Disabled => self.active = false,
                SeatEvent::Enabled => {
                    self.active = true;
                    self.applied = None;
                    self.fell_back = None;
                }
            }
        }
        if !self.hotplug.poll().is_empty() {
            self.dev.refresh();
            let mode = self.dev.connected_mode();
            if mode != self.mode {
                self.applied = None;
                self.fell_back = None;
            }
            self.mode = mode;
        }
    }

    fn write_link(
        &mut self,
        decision: HdrDecision,
        mastering: Option<MasteringDisplay>,
        light: Option<ContentLight>,
    ) -> Result<(), String> {
        if self.dev.has_property(MAX_BPC) {
            let bpc = if decision.is_hdr() { 10 } else { 8 };
            self.dev.set_property(MAX_BPC, bpc)?;
        }
        apply_decision(&mut self.dev, decision, mastering, light).map_err(|e| format!("{e:?}"))?;
        self.dev.commit()
    }
}

impl<S: Seat, H: Hotplug, D: DrmDevice> DisplayBackend for DirectDisplay<S, H, D> {
    fn name(&self) -> &'static str {
        "direct drm"
    }

    fn mode(&self) -> Option<OutputMode> {
        self.mode
    }

    fn present(
        &mut self,
        decision: HdrDecision,
        colour: Option<&ColourInfo>,
    ) -> Result<PresentOutcome, String> {
        self.drain_events();
        if !self.active {
            return Ok(PresentOutcome::Paused);
        }
        if self.mode.is_none() {
            return Ok(PresentOutcome::NoDisplay);
        }
        let want = Applied {
            decision,
            mastering: colour.and_then(|c| c.mastering),
            light: colour.and_then(|c| c.light),
        };
        if self.applied != Some(want) && self.fell_back.is_none() {
            match self.write_link(decision, want.mastering, want.light) {
                Ok(()) => self.applied = Some(want),
                Err(reason) => {
                    let sdr = HdrDecision::Sdr(tv_core::hdr::SdrReason::LinkCannotCarryHdr);
                    self.write_link(sdr, None, None).ok();
                    self.applied = None;
                    self.fell_back = Some(reason);
                }
            }
        }
        if let Some(reason) = self.fell_back.clone() {
            self.dev.flip(PixelFormat::Bgra8)?;
            return Ok(PresentOutcome::HdrFallback {
                reason,
                format: PixelFormat::Bgra8,
            });
        }
        let hdr = decision.is_hdr();
        let format = if hdr {
            PixelFormat::Rgb10a2
        } else {
            PixelFormat::Bgra8
        };
        self.dev.flip(format)?;
        Ok(PresentOutcome::Presented { hdr, format })
    }
}

#[derive(Default)]
pub struct FakeSeat {
    pub opened: Vec<String>,
    pub queued: Vec<SeatEvent>,
    pub refuse: bool,
}

impl Seat for FakeSeat {
    fn open_device(&mut self, path: &str) -> Result<(), String> {
        if self.refuse {
            return Err("seat refused".into());
        }
        self.opened.push(path.to_string());
        Ok(())
    }

    fn poll(&mut self) -> Vec<SeatEvent> {
        std::mem::take(&mut self.queued)
    }
}

#[derive(Default)]
pub struct FakeHotplug {
    pub queued: Vec<HotplugEvent>,
}

impl Hotplug for FakeHotplug {
    fn poll(&mut self) -> Vec<HotplugEvent> {
        std::mem::take(&mut self.queued)
    }
}

pub struct FakeDevice {
    pub connector: FakeConnector,
    pub mode: Option<OutputMode>,
    pub flips: Vec<PixelFormat>,
    pub log: Vec<String>,
}

impl FakeDevice {
    pub fn vc4_hdmi_4k30() -> FakeDevice {
        let mut connector = FakeConnector::vc4_hdmi();
        connector.properties.push(MAX_BPC.into());
        FakeDevice {
            connector,
            mode: Some(OutputMode {
                width: 3840,
                height: 2160,
                refresh_mhz: 30_000,
                pixel_clock_khz: 297_000,
            }),
            flips: Vec::new(),
            log: Vec::new(),
        }
    }
}

impl DrmConnector for FakeDevice {
    fn enum_value(&self, property: &str, name: &str) -> Option<u64> {
        self.connector.enum_value(property, name)
    }

    fn has_property(&self, property: &str) -> bool {
        self.connector.has_property(property)
    }

    fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String> {
        self.log.push("blob".into());
        self.connector.create_blob(bytes)
    }

    fn set_property(&mut self, property: &str, value: u64) -> Result<(), String> {
        self.log.push(format!("{property}={value}"));
        self.connector.set_property(property, value)
    }
}

impl DrmDevice for FakeDevice {
    fn connected_mode(&self) -> Option<OutputMode> {
        self.mode
    }

    fn flip(&mut self, format: PixelFormat) -> Result<(), String> {
        self.log.push(format!("flip {format:?}"));
        self.flips.push(format);
        Ok(())
    }
}

#[cfg(feature = "direct-drm")]
pub fn wgpu_drm_target(
    fd: i32,
    plane: u32,
    connector_id: u32,
    mode: OutputMode,
) -> wgpu::SurfaceTargetUnsafe {
    wgpu::SurfaceTargetUnsafe::Drm {
        fd,
        plane,
        connector_id,
        width: mode.width,
        height: mode.height,
        refresh_rate: mode.refresh_mhz,
    }
}
