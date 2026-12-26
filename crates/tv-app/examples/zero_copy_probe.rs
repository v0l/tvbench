#![allow(unsafe_code)]

#[cfg(target_os = "linux")]
mod imp {
    use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
    use std::sync::Arc;
    use std::time::Instant;

    use drm::Device as _;
    use drm::buffer::Buffer as _;
    use drm::control::Device as ControlDevice;
    use tv_app::app::App;
    use tv_app::dmabuf::{FORMAT, export_image, import_image, open_gpu, read_dmabuf};
    use tv_app::kms_scanout::padded_stride;
    use tv_app::stage::Stage;

    struct Card(OwnedFd);

    impl AsFd for Card {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }
    impl drm::Device for Card {}
    impl ControlDevice for Card {}

    struct Imported {
        size: (u32, u32),
        pitch: u32,
        gem: drm::buffer::Handle,
    }

    impl drm::buffer::PlanarBuffer for Imported {
        fn size(&self) -> (u32, u32) {
            self.size
        }
        fn format(&self) -> drm::buffer::DrmFourcc {
            drm::buffer::DrmFourcc::Xrgb8888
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

    fn hash(bytes: impl Iterator<Item = u8>) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        for b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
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
        card.set_client_capability(drm::ClientCapability::UniversalPlanes, true)
            .ok();
        card.set_client_capability(drm::ClientCapability::Atomic, true)
            .ok();
        for p in card.plane_handles().unwrap() {
            let props = card.get_properties(p).unwrap();
            let mut names = Vec::new();
            let mut kind = 0;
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
                names.push(name);
            }
            println!(
                "plane {} type {kind} has IN_FENCE_FD {}: {}",
                u32::from(p),
                names.iter().any(|n| n == "IN_FENCE_FD"),
                names.join(" ")
            );
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let (gpu, _) = open_gpu(instance).expect("open gpu with export extensions");
        let gpu = Arc::new(gpu);
        println!("render adapter {}", gpu.adapter_name());
        let mut stage = Stage::with_gpu(gpu.clone()).unwrap();
        let mut app = App::new();
        let cma = std::env::args().nth(3).as_deref() == Some("cma");
        let mut dumbs = Vec::new();
        let images: Vec<_> = (0..2)
            .map(|_| {
                if !cma {
                    return export_image(&gpu, w, h).expect("export image");
                }
                let dumb = card
                    .create_dumb_buffer((w, h + 1), drm::buffer::DrmFourcc::Xrgb8888, 32)
                    .expect("vc4 dumb buffer");
                let fd = card
                    .buffer_to_prime_fd(dumb.handle(), 0)
                    .expect("export the dumb buffer as a dma-buf");
                let image = import_image(&gpu, fd, w, h, dumb.pitch())
                    .expect("import the vc4 dumb buffer into Vulkan");
                dumbs.push(dumb);
                image
            })
            .collect();
        println!(
            "{} 2 dma-bufs, pitch {} bytes, allocation {} bytes",
            if cma {
                "imported vc4 dumb buffers as"
            } else {
                "exported"
            },
            images[0].pitch,
            images[0].allocation_size
        );
        let mut fbs = Vec::new();
        for (i, image) in images.iter().enumerate() {
            if cma {
                fbs.push(
                    card.add_framebuffer(&dumbs[i], 24, 32)
                        .expect("AddFB on the dumb buffer"),
                );
                continue;
            }
            let gem = card
                .prime_fd_to_buffer(image.fd.as_fd())
                .expect("prime import on card1");
            let fb = card
                .add_planar_framebuffer(
                    &Imported {
                        size: (w, h),
                        pitch: image.pitch,
                        gem,
                    },
                    drm::control::FbCmd2Flags::empty(),
                )
                .expect("AddFB2 on card1");
            fbs.push(fb);
        }
        println!(
            "imported on {path} with PRIME and AddFB2: {} framebuffers",
            fbs.len()
        );

        app.step(1.0 / 60.0);
        let image = &images[0];
        let view = image.texture.create_view(&Default::default());
        let p = app.paint(&mut stage, w as f32, h as f32);
        stage.r.render_to(&p, Some((&view, FORMAT))).unwrap();
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let stride = padded_stride(w);
        let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &image.texture,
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
        let rendered = slice.get_mapped_range().unwrap().to_vec();
        buf.unmap();
        let dma = read_dmabuf(image).expect("read dma-buf");
        let row = (w * 4) as usize;
        let rendered_hash = hash((0..h as usize).flat_map(|r| {
            rendered[r * stride as usize..r * stride as usize + row]
                .iter()
                .copied()
        }));
        let dma_pitch = image.pitch as usize;
        let dma_hash = hash(
            (0..h as usize).flat_map(|r| dma[r * dma_pitch..r * dma_pitch + row].iter().copied()),
        );
        let nonzero = rendered.iter().filter(|b| **b != 0).count();
        println!(
            "rendered frame hash {rendered_hash:016x} ({nonzero} nonzero bytes), dma-buf contents hash {dma_hash:016x}, match {}",
            rendered_hash == dma_hash
        );

        let mut total = 0f32;
        let mut worst = 0f32;
        let n = frames.saturating_sub(10).max(1) as f32;
        for i in 0..frames {
            app.step(1.0 / 60.0);
            let t0 = Instant::now();
            let image = &images[(i % 2) as usize];
            let view = image.texture.create_view(&Default::default());
            let p = app.paint(&mut stage, w as f32, h as f32);
            stage.r.render_to(&p, Some((&view, FORMAT))).unwrap();
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            if i >= 10 {
                total += ms;
                worst = worst.max(ms);
            }
        }
        println!(
            "zero copy {w}x{h} {frames} frames: render into the dma-buf and wait {:.2} ms (worst {:.2}), no readback and no memcpy",
            total / n,
            worst
        );
    }
}

#[cfg(target_os = "linux")]
fn main() {
    imp::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
