use crate::display_backend::{OutputMode, PixelFormat};
use crate::surface_plan::{HDR_FORMAT, SurfacePlan};

pub fn pixel_format_of(plan: &SurfacePlan) -> PixelFormat {
    if plan.format == HDR_FORMAT {
        PixelFormat::Rgb10a2
    } else {
        PixelFormat::Bgra8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcquireFacts {
    pub seat_active: bool,
    pub fd_valid: bool,
    pub connector_id: u32,
    pub plane: Option<u32>,
    pub mode: Option<OutputMode>,
    pub driver_has_acquire_extension: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrmSurfaceParams {
    pub fd: i32,
    pub plane: u32,
    pub connector_id: u32,
    pub mode: OutputMode,
}

pub fn check_acquire(fd: i32, facts: AcquireFacts) -> Result<DrmSurfaceParams, String> {
    if !facts.seat_active {
        return Err("seat is not active, the display cannot be acquired".into());
    }
    if !facts.fd_valid || fd < 0 {
        return Err("the DRM fd from the seat is not valid".into());
    }
    if !facts.driver_has_acquire_extension {
        return Err("Vulkan driver does not support VK_EXT_acquire_drm_display".into());
    }
    let plane = facts.plane.ok_or("no primary plane for the connector")?;
    let mode = facts.mode.ok_or("connector has no mode")?;
    Ok(DrmSurfaceParams {
        fd,
        plane,
        connector_id: facts.connector_id,
        mode,
    })
}

#[cfg(feature = "direct-drm")]
pub fn surface_target(p: DrmSurfaceParams) -> wgpu::SurfaceTargetUnsafe {
    crate::direct_display::wgpu_drm_target(p.fd, p.plane, p.connector_id, p.mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface_plan::plan_surface;
    use tv_core::hdr::{HdrDecision, HdrLink, SdrReason};

    const PQ: HdrDecision = HdrDecision::Pq {
        link: HdrLink::Rgb10,
    };
    const SDR: HdrDecision = HdrDecision::Sdr(SdrReason::ContentIsSdr);

    fn mode() -> OutputMode {
        OutputMode {
            width: 3840,
            height: 2160,
            refresh_mhz: 30_000,
            pixel_clock_khz: 297_000,
        }
    }

    fn facts() -> AcquireFacts {
        AcquireFacts {
            seat_active: true,
            fd_valid: true,
            connector_id: 33,
            plane: Some(40),
            mode: Some(mode()),
            driver_has_acquire_extension: true,
        }
    }

    #[test]
    fn the_scanout_pixel_format_follows_the_plan() {
        let sdr = SurfacePlan::sdr(wgpu::TextureFormat::Bgra8Unorm);
        assert_eq!(pixel_format_of(&SurfacePlan::PQ), PixelFormat::Rgb10a2);
        assert_eq!(pixel_format_of(&sdr), PixelFormat::Bgra8);
    }

    #[test]
    fn acquire_is_refused_before_wgpu_can_panic() {
        let mut f = facts();
        f.seat_active = false;
        assert!(check_acquire(5, f).is_err());
        let mut f = facts();
        f.plane = None;
        assert!(check_acquire(5, f).is_err());
        let mut f = facts();
        f.mode = None;
        assert!(check_acquire(5, f).is_err());
        let mut f = facts();
        f.driver_has_acquire_extension = false;
        assert!(check_acquire(5, f).unwrap_err().contains("acquire"));
        assert!(check_acquire(-1, facts()).is_err());
        let ok = check_acquire(5, facts()).unwrap();
        assert_eq!((ok.fd, ok.plane, ok.connector_id), (5, 40, 33));
    }

    #[cfg(feature = "direct-drm")]
    #[test]
    fn target_carries_the_mode_and_ids() {
        let p = check_acquire(5, facts()).unwrap();
        match surface_target(p) {
            wgpu::SurfaceTargetUnsafe::Drm {
                fd,
                plane,
                connector_id,
                width,
                height,
                refresh_rate,
            } => {
                assert_eq!(
                    (fd, plane, connector_id, width, height, refresh_rate),
                    (5, 40, 33, 3840, 2160, 30_000)
                );
            }
            _ => panic!("not a drm target"),
        }
    }

    #[test]
    fn offscreen_target_with_the_chosen_format_renders_on_the_software_adapter() {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(desc);
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter: false,
                ..Default::default()
            }))
        else {
            return;
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        for decision in [PQ, SDR] {
            let plan = plan_surface(decision, &[wgpu::TextureFormat::Bgra8Unorm], &[HDR_FORMAT]);
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: plan.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            let mut enc = device.create_command_encoder(&Default::default());
            drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            }));
            queue.submit([enc.finish()]);
        }
    }
}
