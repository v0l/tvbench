#![allow(unsafe_code)]

use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

use drm::Device as _;
use drm::buffer::DrmFourcc;
use drm::control::dumbbuffer::DumbBuffer;
use drm::control::{
    AtomicCommitFlags, Device as ControlDevice, Mode, ModeTypeFlags, atomic::AtomicModeReq,
    connector, crtc, framebuffer, plane, property,
};
use glass_bench_render::Gpu;

use crate::direct_run::{DrawFn, FrameTarget};
use crate::surface_plan::SurfacePlan;

pub const BYTES_PER_PIXEL: u32 = 4;
const COPY_ALIGNMENT: u32 = 256;
const FLIP_TIMEOUT_MS: i32 = 200;

pub fn padded_stride(width: u32) -> u32 {
    (width * BYTES_PER_PIXEL).div_ceil(COPY_ALIGNMENT) * COPY_ALIGNMENT
}

pub fn copy_rows(
    src: &[u8],
    src_stride: usize,
    dst: &mut [u8],
    dst_pitch: usize,
    row_bytes: usize,
) {
    let rows = (src.len() / src_stride.max(1)).min(dst.len() / dst_pitch.max(1));
    for row in 0..rows {
        let s = row * src_stride;
        let d = row * dst_pitch;
        dst[d..d + row_bytes].copy_from_slice(&src[s..s + row_bytes]);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlipStats {
    pub flips: u32,
    pub last_interval_ms: f32,
    pub mean_interval_ms: f32,
    pub copy_ms: f32,
    pub wait_ms: f32,
    pub gpu_ms: f32,
}

impl FlipStats {
    pub fn note_flip(&mut self, interval: Duration) {
        let ms = interval.as_secs_f32() * 1000.0;
        self.flips += 1;
        self.last_interval_ms = ms;
        self.mean_interval_ms += (ms - self.mean_interval_ms) / self.flips.min(120) as f32;
    }
}

struct Card(OwnedFd);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl drm::Device for Card {}
impl ControlDevice for Card {}

struct Slot {
    buffer: Option<DumbBuffer>,
    gem: Option<drm::buffer::Handle>,
    fb: framebuffer::Handle,
}

struct ImportedBuffer {
    size: (u32, u32),
    pitch: u32,
    gem: drm::buffer::Handle,
}

impl drm::buffer::PlanarBuffer for ImportedBuffer {
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn format(&self) -> DrmFourcc {
        DrmFourcc::Xrgb8888
    }
    fn modifier(&self) -> Option<drm::buffer::DrmModifier> {
        None
    }
    fn pitches(&self) -> [u32; 4] {
        [self.pitch, 0, 0, 0]
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.gem), None, None, None]
    }
    fn offsets(&self) -> [u32; 4] {
        [0; 4]
    }
}

struct PlaneProps {
    fb_id: property::Handle,
    crtc_id: property::Handle,
    src: [property::Handle; 4],
    dst: [property::Handle; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlipWait {
    Flipped,
    TimedOut,
}

pub trait ScanoutIo {
    fn size(&self) -> (u32, u32);
    fn refresh_mhz(&self) -> u32;
    fn modes(&self) -> Vec<tv_core::refresh::Mode> {
        Vec::new()
    }
    fn desktop_mode(&self) -> tv_core::refresh::Mode {
        let (width, height) = self.size();
        tv_core::refresh::Mode {
            width,
            height,
            refresh_mhz: self.refresh_mhz(),
        }
    }
    fn select_mode(&mut self, _mode: tv_core::refresh::Mode) -> Result<(), String> {
        Err("this output cannot change mode".into())
    }
    fn drop_imported(&mut self) {}
    fn reprobe(&mut self, _wanted: (u32, u32)) -> Result<(), String> {
        Err("this output cannot read its connector again".into())
    }
    fn source(&self) -> (u32, u32) {
        self.size()
    }
    fn set_source(&mut self, _size: (u32, u32)) -> Result<(), String> {
        Err("this output cannot scale its plane".into())
    }
    fn connected(&mut self) -> bool;
    fn write(&mut self, slot: usize, frame: &[u8], stride: usize) -> Result<(), String>;
    fn commit(&mut self, slot: usize, modeset: bool) -> Result<(), String>;
    fn wait_flip(&mut self, timeout_ms: i32) -> Result<FlipWait, String>;
    fn import_dmabuf(
        &mut self,
        fd: std::os::fd::BorrowedFd<'_>,
        pitch: u32,
    ) -> Result<usize, String>;
}

pub struct Scanout<I> {
    io: I,
    front: usize,
    base: usize,
    flip_pending: bool,
    modeset_done: bool,
    last_flip: Option<Instant>,
    pub stats: FlipStats,
}

impl<I: ScanoutIo> Scanout<I> {
    pub fn new(io: I) -> Scanout<I> {
        Scanout {
            io,
            front: 0,
            base: 0,
            flip_pending: false,
            modeset_done: false,
            last_flip: None,
            stats: FlipStats::default(),
        }
    }

    pub fn io(&self) -> &I {
        &self.io
    }

    pub fn size(&self) -> (u32, u32) {
        self.io.size()
    }

    pub fn source(&self) -> (u32, u32) {
        self.io.source()
    }

    pub fn set_source(&mut self, size: (u32, u32)) -> Result<(), String> {
        self.wait_for_flip()?;
        self.io.set_source(size)?;
        self.base = 0;
        self.front = 0;
        self.modeset_done = false;
        Ok(())
    }

    pub fn refresh_mhz(&self) -> u32 {
        self.io.refresh_mhz()
    }

    pub fn current_mode(&self) -> tv_core::refresh::Mode {
        let (width, height) = self.io.size();
        tv_core::refresh::Mode {
            width,
            height,
            refresh_mhz: self.io.refresh_mhz(),
        }
    }

    pub fn modes(&self) -> Vec<tv_core::refresh::Mode> {
        self.io.modes()
    }

    pub fn desktop_mode(&self) -> tv_core::refresh::Mode {
        self.io.desktop_mode()
    }

    pub fn switch_mode(&mut self, mode: tv_core::refresh::Mode) -> Result<bool, String> {
        if mode == self.current_mode() {
            return Ok(false);
        }
        if self.flip_pending {
            self.wait_for_flip()?;
        }
        self.io.drop_imported();
        self.io.select_mode(mode)?;
        self.base = 0;
        self.front = 0;
        self.modeset_done = false;
        self.last_flip = None;
        Ok(true)
    }

    pub fn follow(&mut self, wanted: (u32, u32)) -> Result<bool, String> {
        if wanted == self.size() {
            return Ok(false);
        }
        self.relink(wanted)?;
        Ok(true)
    }

    pub fn relink(&mut self, wanted: (u32, u32)) -> Result<(), String> {
        self.io.drop_imported();
        self.base = 0;
        self.front = 0;
        self.flip_pending = false;
        self.modeset_done = false;
        self.last_flip = None;
        self.io.reprobe(wanted)
    }

    pub fn io_mut(&mut self) -> &mut I {
        &mut self.io
    }

    fn wait_for_flip(&mut self) -> Result<(), String> {
        if !self.flip_pending {
            return Ok(());
        }
        let started = Instant::now();
        match self.io.wait_flip(FLIP_TIMEOUT_MS)? {
            FlipWait::TimedOut => Err(format!("no flip event within {FLIP_TIMEOUT_MS} ms")),
            FlipWait::Flipped => {
                let now = Instant::now();
                if let Some(prev) = self.last_flip.replace(now) {
                    self.stats.note_flip(now.duration_since(prev));
                }
                self.flip_pending = false;
                self.front = 1 - self.front;
                self.stats.wait_ms = started.elapsed().as_secs_f32() * 1000.0;
                Ok(())
            }
        }
    }

    pub fn begin_frame(&mut self) -> Result<usize, String> {
        if !self.io.connected() {
            return Err("connector disconnected".into());
        }
        self.wait_for_flip()?;
        Ok(1 - self.front)
    }

    pub fn finish_frame(&mut self, back: usize) -> Result<(), String> {
        let modeset = !self.modeset_done;
        self.io.commit(self.base + back, modeset)?;
        if modeset {
            self.modeset_done = true;
            self.front = back;
            self.last_flip = Some(Instant::now());
        } else {
            self.flip_pending = true;
        }
        Ok(())
    }

    pub fn import_dmabuf(
        &mut self,
        fd: std::os::fd::BorrowedFd<'_>,
        pitch: u32,
    ) -> Result<usize, String> {
        self.io.import_dmabuf(fd, pitch)
    }

    pub fn use_imported_buffers(&mut self, base: usize) {
        self.base = base;
    }

    pub fn present(&mut self, frame: &[u8], stride: usize) -> Result<(), String> {
        let back = self.begin_frame()?;
        let started = Instant::now();
        self.io.write(self.base + back, frame, stride)?;
        self.stats.copy_ms = started.elapsed().as_secs_f32() * 1000.0;
        self.finish_frame(back)
    }
}

pub type KmsScanout = Scanout<DrmIo>;

impl KmsScanout {
    pub fn connector_name(&self) -> &str {
        &self.io.connector_name
    }

    pub fn open(seat_fd: i32) -> Result<KmsScanout, String> {
        Ok(Scanout::new(DrmIo::open(seat_fd)?))
    }
}

pub struct DrmIo {
    card: Card,
    connector: connector::Handle,
    connector_name: String,
    crtc: crtc::Handle,
    plane: plane::Handle,
    mode: Mode,
    source: Option<(u32, u32)>,
    retired: Vec<Slot>,
    desktop: Mode,
    all_modes: Vec<Mode>,
    slots: Vec<Slot>,
    props: PlaneProps,
    connector_crtc_id: property::Handle,
    crtc_active: property::Handle,
    crtc_mode_id: property::Handle,
}

fn prop_named<T: drm::control::ResourceHandle>(
    card: &Card,
    object: T,
    name: &str,
) -> Result<property::Handle, String> {
    let set = card.get_properties(object).map_err(|e| e.to_string())?;
    for (id, _) in set.iter() {
        let info = card.get_property(*id).map_err(|e| e.to_string())?;
        if info.name().to_bytes() == name.as_bytes() {
            return Ok(*id);
        }
    }
    Err(format!("no property {name}"))
}

impl DrmIo {
    pub fn open(seat_fd: i32) -> Result<DrmIo, String> {
        Self::open_wanting(seat_fd, None)
    }

    fn open_wanting(seat_fd: i32, wanted: Option<(u32, u32)>) -> Result<DrmIo, String> {
        let dup = unsafe { libc::fcntl(seat_fd, libc::F_DUPFD_CLOEXEC, 3) };
        if dup < 0 {
            return Err(format!("dup drm fd: {}", std::io::Error::last_os_error()));
        }
        let card = Card(unsafe { OwnedFd::from_raw_fd(dup) });
        card.set_client_capability(drm::ClientCapability::UniversalPlanes, true)
            .map_err(|e| format!("universal planes: {e}"))?;
        card.set_client_capability(drm::ClientCapability::Atomic, true)
            .map_err(|e| format!("atomic: {e}"))?;
        let res = card.resource_handles().map_err(|e| e.to_string())?;
        let (connector, info) = res
            .connectors()
            .iter()
            .filter_map(|h| card.get_connector(*h, true).ok().map(|i| (*h, i)))
            .find(|(_, i)| i.state() == connector::State::Connected)
            .ok_or("no connected connector")?;
        let connector_name = format!("{}-{}", info.interface().as_str(), info.interface_id());
        let mode = choose_mode(info.modes(), wanted).ok_or("connector has no mode")?;
        let crtc = Self::pick_crtc(&card, &res, &info)?;
        let crtc_index = res
            .crtcs()
            .iter()
            .position(|c| *c == crtc)
            .ok_or("crtc vanished")?;
        let plane = Self::pick_primary(&card, &res, crtc_index)?;
        let props = PlaneProps {
            fb_id: prop_named(&card, plane, "FB_ID")?,
            crtc_id: prop_named(&card, plane, "CRTC_ID")?,
            src: [
                prop_named(&card, plane, "SRC_X")?,
                prop_named(&card, plane, "SRC_Y")?,
                prop_named(&card, plane, "SRC_W")?,
                prop_named(&card, plane, "SRC_H")?,
            ],
            dst: [
                prop_named(&card, plane, "CRTC_X")?,
                prop_named(&card, plane, "CRTC_Y")?,
                prop_named(&card, plane, "CRTC_W")?,
                prop_named(&card, plane, "CRTC_H")?,
            ],
        };
        let connector_crtc_id = prop_named(&card, connector, "CRTC_ID")?;
        let crtc_active = prop_named(&card, crtc, "ACTIVE")?;
        let crtc_mode_id = prop_named(&card, crtc, "MODE_ID")?;
        let (w, h) = mode.size();
        let slots = dumb_slots(&card, (w as u32, h as u32))?;
        Ok(DrmIo {
            card,
            connector,
            connector_name,
            crtc,
            plane,
            mode,
            source: None,
            retired: Vec::new(),
            desktop: mode,
            all_modes: info.modes().to_vec(),
            slots,
            props,
            connector_crtc_id,
            crtc_active,
            crtc_mode_id,
        })
    }

    fn pick_crtc(
        card: &Card,
        res: &drm::control::ResourceHandles,
        info: &connector::Info,
    ) -> Result<crtc::Handle, String> {
        if let Some(c) = info
            .current_encoder()
            .and_then(|e| card.get_encoder(e).ok())
            .and_then(|e| e.crtc())
        {
            return Ok(c);
        }
        for enc in info.encoders() {
            if let Ok(e) = card.get_encoder(*enc)
                && let Some(c) = res.filter_crtcs(e.possible_crtcs()).first()
            {
                return Ok(*c);
            }
        }
        Err("no crtc for the connector".into())
    }

    fn pick_primary(
        card: &Card,
        res: &drm::control::ResourceHandles,
        crtc_index: usize,
    ) -> Result<plane::Handle, String> {
        let wanted = res.crtcs().get(crtc_index).copied().ok_or("no crtc")?;
        for p in card.plane_handles().map_err(|e| e.to_string())? {
            let Ok(info) = card.get_plane(p) else {
                continue;
            };
            if !res.filter_crtcs(info.possible_crtcs()).contains(&wanted) {
                continue;
            }
            let Ok(set) = card.get_properties(p) else {
                continue;
            };
            let primary = set.iter().any(|(id, value)| {
                card.get_property(*id)
                    .map(|i| i.name().to_bytes() == b"type" && *value == 1)
                    .unwrap_or(false)
            });
            if primary {
                return Ok(p);
            }
        }
        Err("no primary plane for the crtc".into())
    }
}

impl ScanoutIo for DrmIo {
    fn size(&self) -> (u32, u32) {
        let (w, h) = self.mode.size();
        (w as u32, h as u32)
    }

    fn refresh_mhz(&self) -> u32 {
        refresh_of(&self.mode).refresh_mhz
    }

    fn modes(&self) -> Vec<tv_core::refresh::Mode> {
        let mut out: Vec<tv_core::refresh::Mode> = Vec::new();
        for m in self.all_modes.iter().filter(|m| progressive(m)) {
            let r = refresh_of(m);
            if !out.contains(&r) {
                out.push(r);
            }
        }
        out
    }

    fn desktop_mode(&self) -> tv_core::refresh::Mode {
        refresh_of(&self.desktop)
    }

    fn select_mode(&mut self, wanted: tv_core::refresh::Mode) -> Result<(), String> {
        let mode = *self
            .all_modes
            .iter()
            .filter(|m| progressive(m))
            .find(|m| refresh_of(m) == wanted)
            .ok_or_else(|| format!("the TV does not offer {wanted:?}"))?;
        let (w, h) = mode.size();
        let fresh = dumb_slots(&self.card, (w as u32, h as u32))?;
        for slot in std::mem::replace(&mut self.slots, fresh) {
            self.free_slot(slot);
        }
        self.mode = mode;
        self.source = None;
        Ok(())
    }

    fn drop_imported(&mut self) {
        let imported: Vec<Slot> = self.slots.drain(2.min(self.slots.len())..).collect();
        for slot in imported {
            self.free_slot(slot);
        }
    }

    fn reprobe(&mut self, wanted: (u32, u32)) -> Result<(), String> {
        let fresh = DrmIo::open_wanting(self.card.0.as_raw_fd(), Some(wanted))?;
        *self = fresh;
        Ok(())
    }

    fn connected(&mut self) -> bool {
        self.card
            .get_connector(self.connector, false)
            .map(|c| c.state() == connector::State::Connected)
            .unwrap_or(false)
    }

    fn source(&self) -> (u32, u32) {
        self.source.unwrap_or_else(|| self.size())
    }

    fn set_source(&mut self, size: (u32, u32)) -> Result<(), String> {
        let full = self.size();
        let wanted = (size != full).then_some(size);
        if wanted == self.source {
            return Ok(());
        }
        let fresh = dumb_slots(&self.card, size)?;
        let mut req = AtomicModeReq::new();
        let tested = self.add_plane(&mut req, fresh[0].fb, size).and_then(|()| {
            self.card
                .atomic_commit(
                    AtomicCommitFlags::TEST_ONLY | AtomicCommitFlags::ALLOW_MODESET,
                    req,
                )
                .map_err(|e| e.to_string())
        });
        if let Err(e) = tested {
            for slot in fresh {
                self.free_slot(slot);
            }
            return Err(format!(
                "plane refuses {}x{} scaled to {}x{}: {e}",
                size.0, size.1, full.0, full.1
            ));
        }
        let old = std::mem::take(&mut self.slots);
        self.retired.extend(old);
        self.slots = fresh;
        self.source = wanted;
        Ok(())
    }

    fn write(&mut self, slot: usize, frame: &[u8], stride: usize) -> Result<(), String> {
        let (w, _) = self.source();
        let slot = &mut self.slots[slot];
        let buffer = slot
            .buffer
            .as_mut()
            .ok_or("slot is a dma-buf, not writable")?;
        let pitch = drm::buffer::Buffer::pitch(buffer) as usize;
        let mut map = self
            .card
            .map_dumb_buffer(buffer)
            .map_err(|e| format!("map dumb buffer: {e}"))?;
        copy_rows(
            frame,
            stride,
            &mut map,
            pitch,
            (w * BYTES_PER_PIXEL) as usize,
        );
        Ok(())
    }

    fn commit(&mut self, slot: usize, modeset: bool) -> Result<(), String> {
        let fb = self.slots[slot].fb;
        let mut req = AtomicModeReq::new();
        let plane: drm::control::RawResourceHandle = self.plane.into();
        let flags = if !modeset {
            req.add_raw_property(plane, self.props.fb_id, u32::from(fb) as u64);
            AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT
        } else {
            self.add_plane(&mut req, fb, self.source())?;
            AtomicCommitFlags::ALLOW_MODESET
        };
        self.card
            .atomic_commit(flags, req)
            .map_err(|e| format!("atomic commit: {e}"))?;
        if modeset {
            for slot in std::mem::take(&mut self.retired) {
                self.free_slot(slot);
            }
        }
        Ok(())
    }

    fn import_dmabuf(&mut self, fd: BorrowedFd<'_>, pitch: u32) -> Result<usize, String> {
        let gem = self
            .card
            .prime_fd_to_buffer(fd)
            .map_err(|e| format!("prime import: {e}"))?;
        let buffer = ImportedBuffer {
            size: self.size(),
            pitch,
            gem,
        };
        let fb = match self
            .card
            .add_planar_framebuffer(&buffer, drm::control::FbCmd2Flags::empty())
        {
            Ok(fb) => fb,
            Err(e) => {
                self.card.close_buffer(gem).ok();
                return Err(format!("add framebuffer from dma-buf: {e}"));
            }
        };
        self.slots.push(Slot {
            buffer: None,
            gem: Some(gem),
            fb,
        });
        Ok(self.slots.len() - 1)
    }

    fn wait_flip(&mut self, timeout_ms: i32) -> Result<FlipWait, String> {
        loop {
            let mut pfd = libc::pollfd {
                fd: self.card.0.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let r = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
            if r < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(format!("poll drm fd: {e}"));
            }
            if r == 0 {
                return Ok(FlipWait::TimedOut);
            }
            let events = self.card.receive_events().map_err(|e| e.to_string())?;
            for ev in events {
                if let drm::control::Event::PageFlip(_) = ev {
                    return Ok(FlipWait::Flipped);
                }
            }
        }
    }
}

fn dumb_slots(card: &Card, size: (u32, u32)) -> Result<Vec<Slot>, String> {
    let mut slots = Vec::new();
    for _ in 0..2 {
        let buffer = card
            .create_dumb_buffer(size, DrmFourcc::Xrgb8888, 32)
            .map_err(|e| format!("create dumb buffer: {e}"))?;
        let fb = card
            .add_framebuffer(&buffer, 24, 32)
            .map_err(|e| format!("add framebuffer: {e}"))?;
        slots.push(Slot {
            buffer: Some(buffer),
            gem: None,
            fb,
        });
    }
    Ok(slots)
}

fn choose_mode(modes: &[Mode], wanted: Option<(u32, u32)>) -> Option<Mode> {
    let preferred = |m: &&Mode| m.mode_type().contains(ModeTypeFlags::PREFERRED);
    let sized: Vec<&Mode> = match wanted {
        Some((w, h)) => modes
            .iter()
            .filter(|m| progressive(m) && m.size() == (w as u16, h as u16))
            .collect(),
        None => Vec::new(),
    };
    sized
        .iter()
        .copied()
        .find(preferred)
        .or_else(|| sized.first().copied())
        .or_else(|| modes.iter().find(preferred))
        .or_else(|| modes.first())
        .copied()
}

pub struct ConnectorModes {
    pub modes: Vec<tv_core::refresh::Mode>,
    pub desktop: tv_core::refresh::Mode,
}

pub fn read_connector_modes(card_path: &std::path::Path) -> Result<ConnectorModes, String> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(card_path)
        .map_err(|e| format!("{}: {e}", card_path.display()))?;
    let card = Card(OwnedFd::from(file));
    let res = card.resource_handles().map_err(|e| e.to_string())?;
    let info = res
        .connectors()
        .iter()
        .filter_map(|h| card.get_connector(*h, false).ok())
        .find(|i| i.state() == connector::State::Connected)
        .ok_or("no connected connector")?;
    let current = info
        .current_encoder()
        .and_then(|e| card.get_encoder(e).ok())
        .and_then(|e| e.crtc())
        .and_then(|c| card.get_crtc(c).ok())
        .and_then(|c| c.mode());
    let desktop = current
        .or_else(|| choose_mode(info.modes(), None))
        .ok_or("connector has no mode")?;
    let mut modes: Vec<tv_core::refresh::Mode> = Vec::new();
    for m in info.modes().iter().filter(|m| progressive(m)) {
        let r = refresh_of(m);
        if !modes.contains(&r) {
            modes.push(r);
        }
    }
    Ok(ConnectorModes {
        modes,
        desktop: refresh_of(&desktop),
    })
}

fn progressive(m: &Mode) -> bool {
    !m.flags().contains(drm::control::ModeFlags::INTERLACE)
}

fn refresh_of(m: &Mode) -> tv_core::refresh::Mode {
    let (w, h) = m.size();
    let o = crate::drm_device::mode_from_timings(
        w as u32,
        h as u32,
        m.clock(),
        m.hsync().2 as u32,
        m.vsync().2 as u32,
    );
    tv_core::refresh::Mode {
        width: o.width,
        height: o.height,
        refresh_mhz: o.refresh_mhz,
    }
}

impl DrmIo {
    fn add_plane(
        &self,
        req: &mut AtomicModeReq,
        fb: framebuffer::Handle,
        source: (u32, u32),
    ) -> Result<(), String> {
        let (w, h) = self.size();
        let plane: drm::control::RawResourceHandle = self.plane.into();
        let blob = self
            .card
            .create_property_blob(&self.mode)
            .map_err(|e| format!("mode blob: {e}"))?;
        req.add_property(self.crtc, self.crtc_mode_id, blob);
        req.add_raw_property(
            self.connector.into(),
            self.connector_crtc_id,
            u32::from(self.crtc) as u64,
        );
        req.add_raw_property(self.crtc.into(), self.crtc_active, 1);
        req.add_raw_property(plane, self.props.crtc_id, u32::from(self.crtc) as u64);
        let src = [0u64, 0, (source.0 as u64) << 16, (source.1 as u64) << 16];
        let dst = [0u64, 0, w as u64, h as u64];
        for i in 0..4 {
            req.add_raw_property(plane, self.props.src[i], src[i]);
            req.add_raw_property(plane, self.props.dst[i], dst[i]);
        }
        req.add_raw_property(plane, self.props.fb_id, u32::from(fb) as u64);
        Ok(())
    }

    fn free_slot(&self, slot: Slot) {
        self.card.destroy_framebuffer(slot.fb).ok();
        if let Some(buffer) = slot.buffer {
            self.card.destroy_dumb_buffer(buffer).ok();
        }
        if let Some(gem) = slot.gem {
            self.card.close_buffer(gem).ok();
        }
    }
}

impl Drop for DrmIo {
    fn drop(&mut self) {
        let _ = self.connector;
        for slot in std::mem::take(&mut self.slots) {
            self.free_slot(slot);
        }
        for slot in std::mem::take(&mut self.retired) {
            self.free_slot(slot);
        }
    }
}

pub struct ScanoutTarget<I = DrmIo> {
    gpu: Arc<Gpu>,
    scanout: Scanout<I>,
    texture: Option<wgpu::Texture>,
    readback: Option<wgpu::Buffer>,
    frames: u64,
    failure: Option<String>,
    images: Vec<crate::dmabuf::DmaBufImage>,
    zero_copy_allowed: bool,
    zero_copy_refused: Option<String>,
    scale_refused: Option<((u32, u32), String)>,
    pub path: &'static str,
    last_back: usize,
    refused: Vec<tv_core::refresh::Mode>,
}

pub fn dump_target() -> Option<std::path::PathBuf> {
    std::env::var_os("TVBENCH_DUMP_FRAME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
}

pub const DUMP_AFTER_FRAMES: u64 = 90;

pub fn dump_every() -> Option<u64> {
    std::env::var("TVBENCH_DUMP_EVERY")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > 0)
}

pub fn numbered_path(path: &std::path::Path, frame: u64) -> std::path::PathBuf {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("frame");
    path.with_file_name(format!("{stem}-{frame:05}.png"))
}

pub fn non_blank_share(bgra: &[u8], width: usize, height: usize, stride: usize) -> f32 {
    let mut lit = 0usize;
    for row in 0..height {
        let line = &bgra[row * stride..row * stride + width * 4];
        lit += line
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 8 || p[1] > 8 || p[2] > 8)
            .count();
    }
    lit as f32 / (width * height).max(1) as f32
}

fn write_png(
    path: &std::path::Path,
    bgra: &[u8],
    width: u32,
    height: u32,
    stride: usize,
) -> Result<(), String> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        for p in bgra[row * stride..row * stride + width as usize * 4]
            .as_chunks::<4>()
            .0
        {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    image::save_buffer(path, &rgba, width, height, image::ColorType::Rgba8)
        .map_err(|e| e.to_string())
}

impl<I: ScanoutIo> ScanoutTarget<I> {
    pub fn take_failure(&mut self) -> Option<String> {
        self.failure.take()
    }

    pub fn new(gpu: Arc<Gpu>, scanout: Scanout<I>) -> ScanoutTarget<I> {
        ScanoutTarget {
            gpu,
            scanout,
            texture: None,
            readback: None,
            frames: 0,
            failure: None,
            images: Vec::new(),
            zero_copy_allowed: false,
            zero_copy_refused: None,
            scale_refused: None,
            last_back: 0,
            refused: Vec::new(),
            path: "readback",
        }
    }

    pub fn allow_zero_copy(&mut self) {
        self.zero_copy_allowed = true;
    }

    pub fn zero_copy_refused(&self) -> Option<&str> {
        self.zero_copy_refused.as_deref()
    }

    fn try_zero_copy(&mut self, size: (u32, u32)) -> Result<(), String> {
        let mut images = Vec::new();
        for _ in 0..2 {
            images.push(crate::dmabuf::export_image(&self.gpu, size.0, size.1)?);
        }
        let mut first = None;
        for image in &images {
            let slot = self
                .scanout
                .import_dmabuf(std::os::fd::AsFd::as_fd(&image.fd), image.pitch)?;
            first.get_or_insert(slot);
        }
        self.scanout.use_imported_buffers(first.unwrap_or(0));
        self.images = images;
        Ok(())
    }

    fn present_zero_copy(&mut self, f: &mut DrawFn) -> bool {
        let back = match self.scanout.begin_frame() {
            Ok(b) => b,
            Err(e) => {
                self.failure = Some(e);
                return false;
            }
        };
        let tex = &self.images[back].texture;
        self.last_back = back;
        let view = tex.create_view(&Default::default());
        let size = (tex.width(), tex.height());
        if !f(&view, tex.format(), size) {
            return false;
        }
        if let Err(e) = self.gpu.device.poll(wgpu::PollType::wait_indefinitely()) {
            self.failure = Some(format!("poll: {e:?}"));
            return false;
        }
        if let Err(e) = self.scanout.finish_frame(back) {
            self.failure = Some(e);
            return false;
        }
        true
    }

    pub fn scanout(&self) -> &Scanout<I> {
        &self.scanout
    }

    pub fn replace_scanout(&mut self, scanout: Scanout<I>) {
        self.images.clear();
        self.texture = None;
        self.readback = None;
        self.refused.clear();
        self.scale_refused = None;
        self.failure = None;
        self.scanout = scanout;
    }

    pub fn scale_refused(&self) -> Option<&str> {
        self.scale_refused.as_ref().map(|(_, e)| e.as_str())
    }

    fn make_readback(&mut self, size: (u32, u32), format: wgpu::TextureFormat) {
        self.texture = Some(self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scanout target"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        }));
        self.readback = Some(self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scanout readback"),
            size: (padded_stride(size.0) * size.1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }));
    }

    fn read_back(&mut self) -> Result<(), String> {
        let (Some(tex), Some(buf)) = (&self.texture, &self.readback) else {
            return Err("not configured".into());
        };
        let (w, h) = (tex.width(), tex.height());
        let stride = padded_stride(w);
        let mut enc = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scanout readback"),
            });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.gpu.queue.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let gpu_started = Instant::now();
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("poll: {e:?}"))?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        self.scanout.stats.gpu_ms = gpu_started.elapsed().as_secs_f32() * 1000.0;
        let result = {
            let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
            self.scanout.present(&data, stride as usize)
        };
        buf.unmap();
        result
    }
}

impl<I: ScanoutIo> FrameTarget for ScanoutTarget<I> {
    fn formats(&self) -> Vec<wgpu::TextureFormat> {
        vec![wgpu::TextureFormat::Bgra8Unorm]
    }

    fn pq_formats(&self) -> Vec<wgpu::TextureFormat> {
        Vec::new()
    }

    fn configure(&mut self, wanted: (u32, u32), plan: SurfacePlan) -> Result<(), String> {
        let before = self.scanout.size();
        if wanted != before {
            self.images.clear();
            match self.scanout.follow(wanted) {
                Ok(_) => log::info!(
                    "display mode now {}x{} (was {}x{}), the target follows it",
                    self.scanout.size().0,
                    self.scanout.size().1,
                    before.0,
                    before.1
                ),
                Err(e) => log::warn!(
                    "display mode {}x{} not taken ({e}), the target follows the committed {}x{}",
                    wanted.0,
                    wanted.1,
                    before.0,
                    before.1
                ),
            }
        }
        let size = self.scanout.source();
        self.make_readback(size, plan.format);
        if self.zero_copy_allowed
            && self.zero_copy_refused.is_none()
            && self.images.is_empty()
            && plan.format == crate::dmabuf::FORMAT
        {
            match self.try_zero_copy(size) {
                Ok(()) => {
                    self.path = "zero copy dma-buf";
                    log::info!("scanout path: zero copy dma-buf, linear");
                }
                Err(e) => {
                    log::warn!(
                        "scanout path: readback is the planned route for this GPU and display controller, zero copy refused: {e}"
                    );
                    self.scanout.io_mut().drop_imported();
                    self.zero_copy_refused = Some(e);
                }
            }
        }
        if self.images.is_empty() {
            log::info!("scanout path: dumb buffer readback {}x{}", size.0, size.1);
        }
        Ok(())
    }

    fn set_source(&mut self, size: (u32, u32)) {
        if !self.images.is_empty()
            || size == self.scanout.source()
            || self.scale_refused.as_ref().is_some_and(|(s, _)| *s == size)
        {
            return;
        }
        let Some(format) = self.texture.as_ref().map(|t| t.format()) else {
            return;
        };
        let full = self.scanout.size();
        match self.scanout.set_source(size) {
            Ok(()) => log::info!(
                "scanout readback {}x{}, the display plane scales it to {}x{}",
                size.0,
                size.1,
                full.0,
                full.1
            ),
            Err(e) => {
                log::warn!(
                    "scanout readback stays at {}x{}, the plane cannot scale: {e}",
                    full.0,
                    full.1
                );
                self.scale_refused = Some((size, e));
            }
        }
        self.make_readback(self.scanout.source(), format);
    }

    fn draw(&mut self, f: &mut DrawFn) -> bool {
        if !self.images.is_empty() {
            let ok = self.present_zero_copy(f);
            if ok {
                self.note_frame();
            } else if let Some(e) = &self.failure {
                log::error!("scanout: {e}");
            }
            return ok;
        }
        let Some(tex) = &self.texture else {
            return false;
        };
        let view = tex.create_view(&Default::default());
        let size = (tex.width(), tex.height());
        if !f(&view, tex.format(), size) {
            return false;
        }
        if let Err(e) = self.read_back() {
            log::error!("scanout: {e}");
            self.failure = Some(e);
            return false;
        }
        self.note_frame();
        true
    }

    fn match_refresh(
        &mut self,
        policy: tv_core::refresh::Match,
        want: tv_core::refresh::Want,
    ) -> Result<Option<tv_core::refresh::Mode>, String> {
        let modes = self.scanout.modes();
        let desktop = self.scanout.desktop_mode();
        let Some(mode) = tv_core::refresh::target(policy, want, &modes, desktop) else {
            return Ok(None);
        };
        if mode == self.scanout.current_mode() || self.refused.contains(&mode) {
            return Ok(None);
        }
        self.images.clear();
        self.texture = None;
        self.readback = None;
        match self.scanout.switch_mode(mode) {
            Ok(_) => Ok(Some(mode)),
            Err(e) => {
                log::warn!("output mode change refused, keeping the current mode: {e}");
                self.refused.push(mode);
                Ok(Some(self.scanout.current_mode()))
            }
        }
    }
}

impl<I: ScanoutIo> ScanoutTarget<I> {
    fn dump_committed(&self, path: &std::path::Path) {
        let Some(image) = self.images.get(self.last_back) else {
            log::warn!("frame dump: only the zero copy path can dump a frame");
            return;
        };
        let result = crate::dmabuf::read_dmabuf(image).and_then(|bytes| {
            let (w, h) = image.size;
            let share = non_blank_share(&bytes, w as usize, h as usize, image.pitch as usize);
            write_png(path, &bytes, w, h, image.pitch as usize)?;
            Ok(share)
        });
        match result {
            Ok(share) => log::info!(
                "frame dump: {} written, {:.1} percent of pixels are not black",
                path.display(),
                share * 100.0
            ),
            Err(e) => log::warn!("frame dump failed: {e}"),
        }
    }
}

impl<I: ScanoutIo> ScanoutTarget<I> {
    fn note_frame(&mut self) {
        self.frames += 1;
        if let Some(path) = dump_target()
            && let Some(every) = dump_every()
            && self.frames.is_multiple_of(every)
        {
            let numbered = numbered_path(&path, self.frames);
            self.dump_committed(&numbered);
        } else if self.frames == DUMP_AFTER_FRAMES
            && let Some(path) = dump_target()
        {
            self.dump_committed(&path);
        }
        if self.frames.is_multiple_of(300) {
            let s = self.scanout.stats;
            log::info!(
                "scanout {}: {} flips, mean interval {:.1} ms, last {:.1} ms, gpu wait {:.1} ms, copy {:.1} ms, flip wait {:.1} ms",
                self.path,
                s.flips,
                s.mean_interval_ms,
                s.last_interval_ms,
                s.gpu_ms,
                s.copy_ms,
                s.wait_ms
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_black_frame_has_no_lit_pixels_and_a_half_lit_frame_reads_one_half() {
        let (w, h, stride) = (4usize, 2usize, 20usize);
        let mut frame = vec![0u8; stride * h];
        assert_eq!(non_blank_share(&frame, w, h, stride), 0.0);
        for p in frame[..w * 4].as_chunks_mut::<4>().0 {
            *p = [200, 100, 50, 255];
        }
        assert!((non_blank_share(&frame, w, h, stride) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_dump_is_off_unless_the_variable_names_a_path() {
        assert!(std::env::var_os("TVBENCH_DUMP_FRAME").is_none() || dump_target().is_some());
    }

    #[test]
    fn stride_is_padded_to_the_copy_alignment() {
        assert_eq!(padded_stride(1920), 7680);
        assert_eq!(padded_stride(2560), 10240);
        assert_eq!(padded_stride(100), 512);
    }

    #[test]
    fn rows_land_at_the_dumb_buffer_pitch_without_the_padding() {
        let stride = padded_stride(100) as usize;
        let mut src = vec![0u8; stride * 3];
        for row in 0..3 {
            src[row * stride..row * stride + 400].fill(row as u8 + 1);
        }
        let pitch = 416;
        let mut dst = vec![0u8; pitch * 3];
        copy_rows(&src, stride, &mut dst, pitch, 400);
        for row in 0..3 {
            assert!(
                dst[row * pitch..row * pitch + 400]
                    .iter()
                    .all(|b| *b == row as u8 + 1)
            );
            assert!(
                dst[row * pitch + 400..(row + 1) * pitch]
                    .iter()
                    .all(|b| *b == 0)
            );
        }
    }

    #[test]
    fn a_short_destination_is_not_overrun() {
        let src = vec![9u8; 512 * 4];
        let mut dst = vec![0u8; 400 * 2];
        copy_rows(&src, 512, &mut dst, 400, 400);
        assert!(dst.iter().all(|b| *b == 9));
    }

    #[derive(Default)]
    struct FakeIo {
        log: Vec<String>,
        connected: bool,
        flips: Vec<FlipWait>,
        fail_commit: bool,
        refresh: u32,
        size: Option<(u32, u32)>,
        offered: Vec<(u32, u32)>,
        fail_import: bool,
        source: Option<(u32, u32)>,
        refuse_scale: bool,
    }

    impl ScanoutIo for FakeIo {
        fn size(&self) -> (u32, u32) {
            self.size.unwrap_or((4, 2))
        }
        fn source(&self) -> (u32, u32) {
            self.source.unwrap_or_else(|| self.size())
        }
        fn set_source(&mut self, size: (u32, u32)) -> Result<(), String> {
            if self.refuse_scale {
                return Err("Invalid argument (os error 22)".into());
            }
            self.log.push(format!("source {}x{}", size.0, size.1));
            self.source = (size != self.size()).then_some(size);
            Ok(())
        }
        fn reprobe(&mut self, wanted: (u32, u32)) -> Result<(), String> {
            if !self.connected {
                return Err("no connected connector".into());
            }
            self.log.push(format!("reprobe {}x{}", wanted.0, wanted.1));
            match self.offered.iter().find(|m| **m == wanted) {
                Some(m) => self.size = Some(*m),
                None => self.size = self.offered.first().copied().or(self.size),
            }
            Ok(())
        }
        fn refresh_mhz(&self) -> u32 {
            if self.refresh == 0 {
                60000
            } else {
                self.refresh
            }
        }
        fn select_mode(&mut self, mode: tv_core::refresh::Mode) -> Result<(), String> {
            self.log.push(format!("select {}", mode.refresh_mhz));
            self.refresh = mode.refresh_mhz;
            Ok(())
        }
        fn drop_imported(&mut self) {
            self.log.push("drop imported".into());
        }
        fn connected(&mut self) -> bool {
            self.connected
        }
        fn write(&mut self, slot: usize, frame: &[u8], _stride: usize) -> Result<(), String> {
            self.log.push(format!("write {slot} {}", frame[0]));
            Ok(())
        }
        fn commit(&mut self, slot: usize, modeset: bool) -> Result<(), String> {
            if self.fail_commit {
                return Err("refused".into());
            }
            self.log.push(format!("commit {slot} modeset={modeset}"));
            Ok(())
        }
        fn import_dmabuf(&mut self, _fd: BorrowedFd<'_>, _pitch: u32) -> Result<usize, String> {
            self.log.push("import".into());
            if self.fail_import {
                return Err("prime import: Input/output error (os error 5)".into());
            }
            Ok(2)
        }
        fn wait_flip(&mut self, _timeout_ms: i32) -> Result<FlipWait, String> {
            self.log.push("wait".into());
            Ok(if self.flips.is_empty() {
                FlipWait::Flipped
            } else {
                self.flips.remove(0)
            })
        }
    }

    fn fake() -> Scanout<FakeIo> {
        Scanout::new(FakeIo {
            connected: true,
            ..Default::default()
        })
    }

    #[test]
    fn imported_buffers_are_committed_by_their_slot_and_swap_on_flip_events() {
        let mut s = fake();
        let first = {
            let fd = std::fs::File::open("/dev/null").unwrap();
            use std::os::fd::AsFd;
            let a = s.import_dmabuf(fd.as_fd(), 16).unwrap();
            s.import_dmabuf(fd.as_fd(), 16).unwrap();
            a
        };
        s.use_imported_buffers(first);
        for _ in 0..3 {
            let back = s.begin_frame().unwrap();
            s.finish_frame(back).unwrap();
        }
        let commits: Vec<_> = s
            .io()
            .log
            .iter()
            .filter(|l| l.starts_with("commit"))
            .cloned()
            .collect();
        assert_eq!(
            commits,
            vec![
                "commit 3 modeset=true",
                "commit 2 modeset=false",
                "commit 3 modeset=false"
            ]
        );
    }

    #[test]
    fn first_frame_is_a_modeset_commit_without_waiting() {
        let mut s = fake();
        s.present(&[1], 1).unwrap();
        assert_eq!(s.io().log, vec!["write 1 1", "commit 1 modeset=true"]);
    }

    #[test]
    fn each_flip_event_swaps_the_double_buffer() {
        let mut s = fake();
        for n in 1..=4u8 {
            s.present(&[n], 1).unwrap();
        }
        let writes: Vec<_> = s
            .io()
            .log
            .iter()
            .filter(|l| l.starts_with("write"))
            .cloned()
            .collect();
        assert_eq!(
            writes,
            vec!["write 1 1", "write 0 2", "write 1 3", "write 0 4"]
        );
        let commits: Vec<_> = s
            .io()
            .log
            .iter()
            .filter(|l| l.starts_with("commit"))
            .cloned()
            .collect();
        assert_eq!(
            commits,
            vec![
                "commit 1 modeset=true",
                "commit 0 modeset=false",
                "commit 1 modeset=false",
                "commit 0 modeset=false"
            ]
        );
    }

    #[test]
    fn a_frame_waits_for_the_pending_flip_before_writing() {
        let mut s = fake();
        s.present(&[1], 1).unwrap();
        s.present(&[2], 1).unwrap();
        s.present(&[3], 1).unwrap();
        let log = &s.io().log;
        let wait = log.iter().position(|l| l == "wait").unwrap();
        let third = log.iter().position(|l| l == "write 1 3").unwrap();
        assert!(wait < third);
        assert_eq!(log.iter().filter(|l| *l == "wait").count(), 1);
    }

    #[test]
    fn a_mode_switch_drops_the_imported_buffers_and_starts_with_a_modeset() {
        let mut s = fake();
        s.present(&[1], 1).unwrap();
        s.present(&[2], 1).unwrap();
        let fifty = tv_core::refresh::Mode {
            width: 4,
            height: 2,
            refresh_mhz: 50_000,
        };
        assert_eq!(s.switch_mode(fifty), Ok(true));
        s.present(&[3], 1).unwrap();
        let log = &s.io().log;
        let switch = log.iter().position(|l| l == "select 50000").unwrap();
        assert_eq!(log[switch - 2], "wait");
        assert_eq!(log[switch - 1], "drop imported");
        assert_eq!(log.last().unwrap(), "commit 1 modeset=true");
        assert_eq!(s.switch_mode(s.current_mode()), Ok(false));
    }

    #[test]
    fn flip_events_drive_the_pacing_stats() {
        let mut s = fake();
        for n in 0..4u8 {
            s.present(&[n], 1).unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.stats.flips, 2);
        assert!(s.stats.mean_interval_ms > 0.0);
    }

    #[test]
    fn a_lost_flip_event_is_an_honest_error_not_a_hang() {
        let mut s = fake();
        s.io.flips = vec![FlipWait::TimedOut];
        s.present(&[1], 1).unwrap();
        s.present(&[2], 1).unwrap();
        let err = s.present(&[3], 1).unwrap_err();
        assert!(err.contains("no flip event"), "{err}");
    }

    #[test]
    fn a_connector_that_disappears_mid_run_stops_presenting() {
        let mut s = fake();
        s.present(&[1], 1).unwrap();
        s.io.connected = false;
        let before = s.io().log.len();
        let err = s.present(&[2], 1).unwrap_err();
        assert!(err.contains("disconnected"), "{err}");
        assert_eq!(s.io().log.len(), before);
    }

    fn pi4_flap() -> Scanout<FakeIo> {
        Scanout::new(FakeIo {
            connected: true,
            size: Some((1600, 720)),
            offered: vec![(1024, 768), (1600, 720)],
            ..Default::default()
        })
    }

    #[test]
    fn a_mode_from_another_read_of_the_connector_relinks_instead_of_failing() {
        let mut s = pi4_flap();
        s.present(&[1], 1).unwrap();
        assert_eq!(s.follow((1024, 768)), Ok(true));
        assert_eq!(s.size(), (1024, 768));
        s.present(&[2], 1).unwrap();
        assert_eq!(s.io().log.last().unwrap(), "commit 1 modeset=true");
        assert_eq!(s.follow((1024, 768)), Ok(false));
    }

    #[test]
    fn a_relink_while_unplugged_is_an_error_and_keeps_the_committed_size() {
        let mut s = pi4_flap();
        s.io.connected = false;
        assert!(s.follow((1024, 768)).unwrap_err().contains("no connected"));
        assert_eq!(s.size(), (1600, 720));
    }

    fn lavapipe() -> Option<Arc<Gpu>> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN;
        Gpu::with_instance(wgpu::Instance::new(desc), None)
            .ok()
            .map(Arc::new)
    }

    fn sdr() -> SurfacePlan {
        SurfacePlan {
            format: wgpu::TextureFormat::Bgra8Unorm,
            color_space: wgpu::SurfaceColorSpace::Srgb,
        }
    }

    #[test]
    fn the_render_target_is_sized_from_the_committed_mode_not_the_caller() {
        let Some(gpu) = lavapipe() else { return };
        let mut t = ScanoutTarget::new(gpu, pi4_flap());
        t.configure((1024, 768), sdr()).unwrap();
        let mut drawn = None;
        assert!(t.draw(&mut |_, _, size| {
            drawn = Some(size);
            true
        }));
        assert_eq!(drawn, Some((1024, 768)));
        assert_eq!(t.scanout().size(), (1024, 768));
        t.scanout.io.offered = vec![(1600, 720)];
        t.configure((800, 600), sdr()).unwrap();
        let mut drawn = None;
        t.draw(&mut |_, _, size| {
            drawn = Some(size);
            true
        });
        assert_eq!(drawn, Some((1600, 720)));
    }

    #[test]
    fn a_mode_change_while_unplugged_keeps_a_target_of_the_committed_size() {
        let Some(gpu) = lavapipe() else { return };
        let mut s = pi4_flap();
        s.io.connected = false;
        let mut t = ScanoutTarget::new(gpu, s);
        t.configure((1024, 768), sdr()).unwrap();
        assert_eq!(
            t.texture.as_ref().map(|x| (x.width(), x.height())),
            Some((1600, 720))
        );
    }

    #[test]
    fn a_refused_zero_copy_import_plans_readback_once_and_is_not_retried_on_relink() {
        let instance = wgpu::Instance::new({
            let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
            d.backends = wgpu::Backends::VULKAN;
            d
        });
        let Ok((gpu, _)) = crate::dmabuf::open_gpu(instance) else {
            return;
        };
        let gpu = Arc::new(gpu);
        let mut s = pi4_flap();
        s.io.fail_import = true;
        let mut t = ScanoutTarget::new(gpu, s);
        t.allow_zero_copy();
        t.configure((1600, 720), sdr()).unwrap();
        let reason = t.zero_copy_refused().map(str::to_string);
        assert!(
            reason
                .as_deref()
                .is_some_and(|r| r.contains("prime import")),
            "{reason:?}"
        );
        assert_eq!(t.path, "readback");
        let tries = t
            .scanout()
            .io()
            .log
            .iter()
            .filter(|l| *l == "import")
            .count();
        assert_eq!(tries, 1);
        t.configure((1024, 768), sdr()).unwrap();
        t.configure((1600, 720), sdr()).unwrap();
        let after = t
            .scanout()
            .io()
            .log
            .iter()
            .filter(|l| *l == "import")
            .count();
        assert_eq!(
            after, tries,
            "zero copy was tried again after it was refused"
        );
        assert!(t.draw(&mut |_, _, _| true));
    }

    #[test]
    fn a_link_drop_mid_playback_waits_for_a_stable_connector_and_scans_out_again() {
        use crate::link_watch::LinkWatch;
        use std::cell::Cell;
        let Some(gpu) = lavapipe() else { return };
        let mut t = ScanoutTarget::new(gpu, pi4_flap());
        t.configure((1600, 720), sdr()).unwrap();
        assert!(t.draw(&mut |_, _, _| true));
        assert!(t.take_failure().is_none());
        t.scanout.io.connected = false;
        assert!(!t.draw(&mut |_, _, _| true));
        let lost = t.take_failure().expect("the drop is reported");
        assert!(lost.contains("disconnected"), "{lost}");

        let start = Instant::now();
        let clock = Cell::new(0u64);
        let polls = Cell::new(0u32);
        let reconnect_at = 30_000u64;
        let mut watch = LinkWatch::default();
        watch.lost(start);
        let scanout = watch.reopen(
            &mut || start + Duration::from_millis(clock.get()),
            &mut |d| clock.set(clock.get() + d.as_millis() as u64),
            &mut || {
                polls.set(polls.get() + 1);
                clock.get() >= reconnect_at
            },
            &mut || Ok(pi4_flap()),
        );
        assert!(
            clock.get() >= reconnect_at,
            "retried before the cable was back"
        );
        assert!(polls.get() > 1);
        t.replace_scanout(scanout);
        t.configure((1600, 720), sdr()).unwrap();
        assert!(t.draw(&mut |_, _, _| true));
        assert!(t.take_failure().is_none());
    }

    #[test]
    fn a_scaled_render_reads_back_a_small_buffer_and_the_plane_scales_it() {
        let Some(gpu) = lavapipe() else { return };
        let mut t = ScanoutTarget::new(gpu, pi4_flap());
        t.configure((1600, 720), sdr()).unwrap();
        t.set_source((800, 360));
        let mut drawn = None;
        assert!(t.draw(&mut |_, _, size| {
            drawn = Some(size);
            true
        }));
        assert_eq!(drawn, Some((800, 360)));
        assert_eq!(t.scanout().source(), (800, 360));
        assert_eq!(t.scanout().size(), (1600, 720));
        let log = &t.scanout().io().log;
        let at = log.iter().position(|l| l == "source 800x360").unwrap();
        assert_eq!(
            log[at + 1..]
                .iter()
                .find(|l| l.starts_with("commit"))
                .map(String::as_str),
            Some("commit 1 modeset=true")
        );
        t.set_source((1600, 720));
        assert_eq!(t.scanout().source(), (1600, 720));
    }

    #[test]
    fn a_plane_that_cannot_scale_keeps_the_full_size_readback_with_the_reason() {
        let Some(gpu) = lavapipe() else { return };
        let mut s = pi4_flap();
        s.io.refuse_scale = true;
        let mut t = ScanoutTarget::new(gpu, s);
        t.configure((1600, 720), sdr()).unwrap();
        t.set_source((800, 360));
        t.set_source((800, 360));
        let mut drawn = None;
        assert!(t.draw(&mut |_, _, size| {
            drawn = Some(size);
            true
        }));
        assert_eq!(drawn, Some((1600, 720)));
        assert!(t.scale_refused().is_some_and(|r| r.contains("os error 22")));
    }

    #[test]
    fn a_refused_commit_is_reported() {
        let mut s = fake();
        s.io.fail_commit = true;
        assert!(s.present(&[1], 1).unwrap_err().contains("refused"));
    }

    #[test]
    fn flip_stats_average_the_intervals() {
        let mut s = FlipStats::default();
        s.note_flip(Duration::from_millis(16));
        s.note_flip(Duration::from_millis(18));
        assert_eq!(s.flips, 2);
        assert!((s.mean_interval_ms - 17.0).abs() < 0.01);
        assert!((s.last_interval_ms - 18.0).abs() < 0.01);
    }
}
