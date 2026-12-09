#![allow(unsafe_code)]

#[cfg(target_os = "linux")]
mod imp {
    use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
    use std::sync::Arc;
    use std::time::Instant;

    use ash::vk;
    use drm::Device as _;
    use drm::buffer::DrmFourcc;
    use drm::control::Device as ControlDevice;
    use glass_bench_render::Gpu;
    use tv_app::app::App;
    use tv_app::kms_scanout::{copy_rows, padded_stride};
    use tv_app::stage::Stage;

    struct Card(OwnedFd);

    impl AsFd for Card {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }
    impl drm::Device for Card {}
    impl ControlDevice for Card {}

    fn u32_at(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
    }

    fn u64_at(b: &[u8], o: usize) -> u64 {
        u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
    }

    fn fourcc(v: u32) -> String {
        v.to_le_bytes().iter().map(|c| *c as char).collect()
    }

    fn plane_formats(card: &Card) {
        card.set_client_capability(drm::ClientCapability::UniversalPlanes, true)
            .ok();
        for p in card.plane_handles().unwrap() {
            let props = card.get_properties(p).unwrap();
            let mut kind = 0;
            let mut blob = 0;
            for (id, value) in props.iter() {
                let name = card
                    .get_property(*id)
                    .unwrap()
                    .name()
                    .to_string_lossy()
                    .into_owned();
                if name == "type" {
                    kind = *value;
                }
                if name == "IN_FORMATS" {
                    blob = *value;
                }
            }
            if kind != 1 || blob == 0 {
                continue;
            }
            let data = card.get_property_blob(blob).unwrap();
            let count_formats = u32_at(&data, 8) as usize;
            let formats_offset = u32_at(&data, 12) as usize;
            let count_modifiers = u32_at(&data, 16) as usize;
            let modifiers_offset = u32_at(&data, 20) as usize;
            let formats: Vec<u32> = (0..count_formats)
                .map(|i| u32_at(&data, formats_offset + i * 4))
                .collect();
            println!("primary plane {:?} IN_FORMATS", u32::from(p));
            for m in 0..count_modifiers {
                let o = modifiers_offset + m * 24;
                let mask = u64_at(&data, o);
                let modifier = u64_at(&data, o + 16);
                let names: Vec<String> = (0..64)
                    .filter(|b| mask >> b & 1 == 1)
                    .filter_map(|b| formats.get(b + u32_at(&data, o + 8) as usize))
                    .map(|f| fourcc(*f))
                    .collect();
                println!("  modifier {modifier:#018x}: {}", names.join(" "));
            }
        }
    }

    fn vulkan_modifiers() {
        let entry = unsafe { ash::Entry::load() }.unwrap();
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(
                    &vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1),
                ),
                None,
            )
        }
        .unwrap();
        for dev in unsafe { instance.enumerate_physical_devices() }.unwrap() {
            let props = unsafe { instance.get_physical_device_properties(dev) };
            let name = props
                .device_name_as_c_str()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            println!("vulkan device {name}");
            for (label, format) in [
                ("B8G8R8A8_UNORM", vk::Format::B8G8R8A8_UNORM),
                ("A2B10G10R10_UNORM", vk::Format::A2B10G10R10_UNORM_PACK32),
                ("A2R10G10B10_UNORM", vk::Format::A2R10G10B10_UNORM_PACK32),
            ] {
                let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
                let mut p2 = vk::FormatProperties2::default().push_next(&mut list);
                unsafe { instance.get_physical_device_format_properties2(dev, format, &mut p2) };
                let n = list.drm_format_modifier_count as usize;
                let mut out = vec![vk::DrmFormatModifierPropertiesEXT::default(); n];
                let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
                    .drm_format_modifier_properties(&mut out);
                let mut p2 = vk::FormatProperties2::default().push_next(&mut list);
                unsafe { instance.get_physical_device_format_properties2(dev, format, &mut p2) };
                println!("  {label}: {n} modifiers");
                for m in &out {
                    println!(
                        "    modifier {:#018x} planes {} features {:?}",
                        m.drm_format_modifier,
                        m.drm_format_modifier_plane_count,
                        m.drm_format_modifier_tiling_features
                    );
                }
            }
        }
    }

    pub fn main() {
        let path = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "/dev/dri/card1".into());
        let frames: u32 = std::env::args()
            .nth(2)
            .and_then(|s| s.parse().ok())
            .unwrap_or(120);
        let (w, h) = (2560u32, 1440u32);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let card = Card(file.into());
        plane_formats(&card);
        vulkan_modifiers();

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let gpu = Arc::new(Gpu::with_instance(instance, None).unwrap());
        println!("render adapter {}", gpu.adapter_name());
        let mut stage = Stage::with_gpu(gpu.clone()).unwrap();
        let mut app = App::new();
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cost"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let stride = padded_stride(w);
        let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cost readback"),
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut dumb = card
            .create_dumb_buffer((w, h), DrmFourcc::Xrgb8888, 32)
            .unwrap();
        let pitch = drm::buffer::Buffer::pitch(&dumb) as usize;
        let mut sums = [0f32; 4];
        let mut worst = [0f32; 4];
        for i in 0..frames {
            app.step(1.0 / 60.0);
            let t0 = Instant::now();
            let p = app.paint(&mut stage, w as f32, h as f32);
            stage.r.render_to(&p, Some((&view, format))).unwrap();
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            let t1 = Instant::now();
            let mut enc = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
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
            gpu.queue.submit(Some(enc.finish()));
            let slice = buf.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv().unwrap().unwrap();
            let t2 = Instant::now();
            {
                let data = slice.get_mapped_range().unwrap();
                let mut map = card.map_dumb_buffer(&mut dumb).unwrap();
                copy_rows(&data, stride as usize, &mut map, pitch, (w * 4) as usize);
            }
            buf.unmap();
            let t3 = Instant::now();
            let ms = |a: Instant, b: Instant| b.duration_since(a).as_secs_f32() * 1000.0;
            let row = [ms(t0, t1), ms(t1, t2), ms(t2, t3), ms(t0, t3)];
            if i >= 10 {
                for k in 0..4 {
                    sums[k] += row[k];
                    worst[k] = worst[k].max(row[k]);
                }
            }
        }
        let n = (frames - 10) as f32;
        println!(
            "{w}x{h} {frames} frames: render and gpu wait {:.2} ms (worst {:.2}), copy to buffer and map {:.2} (worst {:.2}), memcpy to dumb {:.2} (worst {:.2}), total {:.2} (worst {:.2})",
            sums[0] / n,
            worst[0],
            sums[1] / n,
            worst[1],
            sums[2] / n,
            worst[2],
            sums[3] / n,
            worst[3]
        );
    }
}

#[cfg(target_os = "linux")]
fn main() {
    imp::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
