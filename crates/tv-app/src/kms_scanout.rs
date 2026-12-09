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
use crate::present::SurfacePlan;

pub const BYTES_PER_PIXEL: u32 = 4;
const COPY_ALIGNMENT: u32 = 256;
const FLIP_TIMEOUT_MS: i32 = 200;

pub fn padded_stride(width: u32) -> u32 {
    (width * BYTES_PER_PIXEL).div_ceil(COPY_ALIGNMENT) * COPY_ALIGNMENT
}

pub fn copy_rows(src: &[u8], src_stride: usize, dst: &mut [u8], dst_pitch: usize, row_bytes: usize) {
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
    buffer: DumbBuffer,
    fb: framebuffer::Handle,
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
    fn connected(&mut self) -> bool;
    fn write(&mut self, slot: usize, frame: &[u8], stride: usize) -> Result<(), String>;
    fn commit(&mut self, slot: usize, modeset: bool) -> Result<(), String>;
    fn wait_flip(&mut self, timeout_ms: i32) -> Result<FlipWait, String>;
}

pub struct Scanout<I> {
    io: I,
    front: usize,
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

    pub fn refresh_mhz(&self) -> u32 {
        self.io.refresh_mhz()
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

    pub fn present(&mut self, frame: &[u8], stride: usize) -> Result<(), String> {
        if !self.io.connected() {
            return Err("connector disconnected".into());
        }
        self.wait_for_flip()?;
        let back = 1 - self.front;
        let started = Instant::now();
        self.io.write(back, frame, stride)?;
        self.stats.copy_ms = started.elapsed().as_secs_f32() * 1000.0;
        let modeset = !self.modeset_done;
        self.io.commit(back, modeset)?;
        if modeset {
            self.modeset_done = true;
            self.front = back;
            self.last_flip = Some(Instant::now());
        } else {
            self.flip_pending = true;
        }
        Ok(())
    }
}

pub type KmsScanout = Scanout<DrmIo>;

impl KmsScanout {
    pub fn open(seat_fd: i32) -> Result<KmsScanout, String> {
        Ok(Scanout::new(DrmIo::open(seat_fd)?))
    }
}

pub struct DrmIo {
    card: Card,
    connector: connector::Handle,
    crtc: crtc::Handle,
    plane: plane::Handle,
    mode: Mode,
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
        let mode = *info
            .modes()
            .iter()
            .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or_else(|| info.modes().first())
            .ok_or("connector has no mode")?;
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
        let mut slots = Vec::new();
        for _ in 0..2 {
            let buffer = card
                .create_dumb_buffer((w as u32, h as u32), DrmFourcc::Xrgb8888, 32)
                .map_err(|e| format!("create dumb buffer: {e}"))?;
            let fb = card
                .add_framebuffer(&buffer, 24, 32)
                .map_err(|e| format!("add framebuffer: {e}"))?;
            slots.push(Slot { buffer, fb });
        }
        Ok(DrmIo {
            card,
            connector,
            crtc,
            plane,
            mode,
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
            if let Ok(e) = card.get_encoder(*enc) {
                if let Some(c) = res.filter_crtcs(e.possible_crtcs()).first() {
                    return Ok(*c);
                }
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
        self.mode.vrefresh() * 1000
    }

    fn connected(&mut self) -> bool {
        self.card
            .get_connector(self.connector, true)
            .map(|c| c.state() == connector::State::Connected)
            .unwrap_or(false)
    }

    fn write(&mut self, slot: usize, frame: &[u8], stride: usize) -> Result<(), String> {
        let (w, _) = self.size();
        let slot = &mut self.slots[slot];
        let pitch = drm::buffer::Buffer::pitch(&slot.buffer) as usize;
        let mut map = self
            .card
            .map_dumb_buffer(&mut slot.buffer)
            .map_err(|e| format!("map dumb buffer: {e}"))?;
        copy_rows(frame, stride, &mut map, pitch, (w * BYTES_PER_PIXEL) as usize);
        Ok(())
    }

    fn commit(&mut self, slot: usize, modeset: bool) -> Result<(), String> {
        let fb = self.slots[slot].fb;
        let (w, h) = self.size();
        let mut req = AtomicModeReq::new();
        let plane: drm::control::RawResourceHandle = self.plane.into();
        let flags = if !modeset {
            AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT
        } else {
            let blob = self
                .card
                .create_property_blob(&self.mode)
                .map_err(|e| format!("mode blob: {e}"))?;
            req.add_raw_property(
                self.connector.into(),
                self.connector_crtc_id,
                u32::from(self.crtc) as u64,
            );
            req.add_raw_property(self.crtc.into(), self.crtc_active, 1);
            req.add_property(self.crtc, self.crtc_mode_id, blob);
            req.add_raw_property(plane, self.props.crtc_id, u32::from(self.crtc) as u64);
            let src = [0u64, 0, (w as u64) << 16, (h as u64) << 16];
            let dst = [0u64, 0, w as u64, h as u64];
            for i in 0..4 {
                req.add_raw_property(plane, self.props.src[i], src[i]);
                req.add_raw_property(plane, self.props.dst[i], dst[i]);
            }
            AtomicCommitFlags::ALLOW_MODESET
        };
        req.add_raw_property(plane, self.props.fb_id, u32::from(fb) as u64);
        self.card
            .atomic_commit(flags, req)
            .map_err(|e| format!("atomic commit: {e}"))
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

impl Drop for DrmIo {
    fn drop(&mut self) {
        let _ = self.connector;
        for slot in self.slots.drain(..) {
            self.card.destroy_framebuffer(slot.fb).ok();
            self.card.destroy_dumb_buffer(slot.buffer).ok();
        }
    }
}

pub struct ScanoutTarget {
    gpu: Arc<Gpu>,
    scanout: KmsScanout,
    texture: Option<wgpu::Texture>,
    readback: Option<wgpu::Buffer>,
    frames: u64,
    failure: Option<String>,
}

impl ScanoutTarget {
    pub fn take_failure(&mut self) -> Option<String> {
        self.failure.take()
    }

impl ScanoutTarget {
    pub fn new(gpu: Arc<Gpu>, scanout: KmsScanout) -> ScanoutTarget {
        ScanoutTarget {
            gpu,
            scanout,
            texture: None,
            readback: None,
            frames: 0,
            failure: None,
        }
    }

    pub fn scanout(&self) -> &KmsScanout {
        &self.scanout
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
        self.gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("poll: {e:?}"))?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let result = {
            let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
            self.scanout.present(&data, stride as usize)
        };
        buf.unmap();
        result
    }
}

impl FrameTarget for ScanoutTarget {
    fn formats(&self) -> Vec<wgpu::TextureFormat> {
        vec![wgpu::TextureFormat::Bgra8Unorm]
    }

    fn pq_formats(&self) -> Vec<wgpu::TextureFormat> {
        Vec::new()
    }

    fn configure(&mut self, size: (u32, u32), plan: SurfacePlan) -> Result<(), String> {
        if size != self.scanout.size() {
            return Err(format!(
                "target {}x{} does not match the display mode {}x{}",
                size.0,
                size.1,
                self.scanout.size().0,
                self.scanout.size().1
            ));
        }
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
            format: plan.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        }));
        self.readback = Some(self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scanout readback"),
            size: (padded_stride(size.0) * size.1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }));
        Ok(())
    }

    fn draw(&mut self, f: &mut DrawFn) -> bool {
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
        self.frames += 1;
        if self.frames % 300 == 0 {
            let s = self.scanout.stats;
            log::info!(
                "scanout: {} flips, mean interval {:.1} ms, last {:.1} ms, copy {:.1} ms, flip wait {:.1} ms",
                s.flips,
                s.mean_interval_ms,
                s.last_interval_ms,
                s.copy_ms,
                s.wait_ms
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(dst[row * pitch..row * pitch + 400].iter().all(|b| *b == row as u8 + 1));
            assert!(dst[row * pitch + 400..(row + 1) * pitch].iter().all(|b| *b == 0));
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
    }

    impl ScanoutIo for FakeIo {
        fn size(&self) -> (u32, u32) {
            (4, 2)
        }
        fn refresh_mhz(&self) -> u32 {
            60000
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
        let writes: Vec<_> = s.io().log.iter().filter(|l| l.starts_with("write")).cloned().collect();
        assert_eq!(writes, vec!["write 1 1", "write 0 2", "write 1 3", "write 0 4"]);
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
