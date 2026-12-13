#![allow(unsafe_code)]

use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::Arc;

use ash::vk;
use glass_bench_render::Gpu;
use wgpu::hal::api::Vulkan;

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

pub struct DmaBufImage {
    pub texture: wgpu::Texture,
    pub fd: OwnedFd,
    pub pitch: u32,
    pub size: (u32, u32),
    pub allocation_size: u64,
}

fn wanted_extensions() -> [&'static std::ffi::CStr; 3] {
    [
        ash::khr::external_memory_fd::NAME,
        ash::ext::external_memory_dma_buf::NAME,
        ash::ext::image_drm_format_modifier::NAME,
    ]
}

pub fn open_gpu(instance: wgpu::Instance) -> Result<(Gpu, bool), String> {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))
    .map_err(|e| format!("no adapter: {e}"))?;
    let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    let required = lumina_video_core::capabilities::wanted_features(&adapter);
    let hal_open = {
        let Some(hal) = (unsafe { adapter.as_hal::<Vulkan>() }) else {
            return Err("adapter is not Vulkan".into());
        };
        let supported: Vec<_> = unsafe {
            hal.shared_instance()
                .raw_instance()
                .enumerate_device_extension_properties(hal.raw_physical_device())
        }
        .map_err(|e| format!("device extensions: {e}"))?;
        let has = |name: &std::ffi::CStr| {
            supported.iter().any(|p| {
                p.extension_name_as_c_str()
                    .map(|n| n == name)
                    .unwrap_or(false)
            })
        };
        if !wanted_extensions().iter().all(|e| has(e)) {
            return Err("the Vulkan device lacks the dma-buf export extensions".into());
        }
        unsafe {
            hal.open_with_callback(
                required,
                &limits,
                &wgpu::MemoryHints::default(),
                Some(Box::new(|args| {
                    for e in wanted_extensions() {
                        if !args.extensions.contains(&e) {
                            args.extensions.push(e);
                        }
                    }
                })),
            )
        }
        .map_err(|e| format!("open device with export extensions: {e:?}"))?
    };
    let (device, queue) = unsafe {
        adapter.create_device_from_hal(
            hal_open,
            &wgpu::DeviceDescriptor {
                label: Some("glass_bench"),
                required_limits: limits,
                required_features: required,
                ..Default::default()
            },
        )
    }
    .map_err(|e| format!("wrap device: {e}"))?;
    Ok((
        {
            lumina_video_core::capabilities::note_opened(&adapter, &device);
            Gpu {
                instance,
                adapter,
                device,
                queue,
            }
        },
        true,
    ))
}

pub fn export_image(gpu: &Arc<Gpu>, width: u32, height: u32) -> Result<DmaBufImage, String> {
    let (hal_texture, fd, pitch, allocation_size) = {
        let Some(hal) = (unsafe { gpu.device.as_hal::<Vulkan>() }) else {
            return Err("device is not Vulkan".into());
        };
        let raw = hal.raw_device().clone();
        let instance = hal.shared_instance().raw_instance().clone();
        let extent = vk::Extent3D {
            width,
            height,
            depth: 1,
        };
        let modifiers = [0u64];
        let mut modifier_list =
            vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(&modifiers);
        let mut external = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::B8G8R8A8_UNORM)
            .extent(extent)
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut external)
            .push_next(&mut modifier_list);
        let image = unsafe { raw.create_image(&info, None) }
            .map_err(|e| format!("create exportable image: {e}"))?;
        let requirements = unsafe { raw.get_image_memory_requirements(image) };
        let type_index = (0..32u32)
            .find(|i| requirements.memory_type_bits & (1 << i) != 0)
            .ok_or("no memory type for the image")?;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let mut export = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(type_index)
            .push_next(&mut dedicated)
            .push_next(&mut export);
        let memory = match unsafe { raw.allocate_memory(&alloc, None) } {
            Ok(m) => m,
            Err(e) => {
                unsafe { raw.destroy_image(image, None) };
                return Err(format!("allocate exportable memory: {e}"));
            }
        };
        let cleanup = |raw: &ash::Device| unsafe {
            raw.destroy_image(image, None);
            raw.free_memory(memory, None);
        };
        if let Err(e) = unsafe { raw.bind_image_memory(image, memory, 0) } {
            cleanup(&raw);
            return Err(format!("bind image memory: {e}"));
        }
        let fd_loader = ash::khr::external_memory_fd::Device::new(&instance, &raw);
        let fd = match unsafe {
            fd_loader.get_memory_fd(
                &vk::MemoryGetFdInfoKHR::default()
                    .memory(memory)
                    .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT),
            )
        } {
            Ok(fd) => unsafe { OwnedFd::from_raw_fd(fd) },
            Err(e) => {
                cleanup(&raw);
                return Err(format!("export dma-buf: {e}"));
            }
        };
        let layout = unsafe {
            raw.get_image_subresource_layout(
                image,
                vk::ImageSubresource {
                    aspect_mask: vk::ImageAspectFlags::MEMORY_PLANE_0_EXT,
                    mip_level: 0,
                    array_layer: 0,
                },
            )
        };
        let hal_desc = wgpu::hal::TextureDescriptor {
            label: Some("dma-buf scanout image"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUses::COLOR_TARGET | wgpu::TextureUses::COPY_SRC,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: vec![],
        };
        let drop_raw = raw.clone();
        let hal_texture = unsafe {
            hal.texture_from_raw(
                image,
                &hal_desc,
                Some(Box::new(move || {
                    drop_raw.destroy_image(image, None);
                    drop_raw.free_memory(memory, None);
                })),
                wgpu::hal::vulkan::TextureMemory::External,
            )
        };
        (hal_texture, fd, layout.row_pitch as u32, requirements.size)
    };
    let texture = unsafe {
        gpu.device.create_texture_from_hal::<Vulkan>(
            hal_texture,
            &wgpu::TextureDescriptor {
                label: Some("dma-buf scanout image"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            wgpu::TextureUses::UNINITIALIZED,
        )
    };
    Ok(DmaBufImage {
        texture,
        fd,
        pitch,
        size: (width, height),
        allocation_size,
    })
}

const DMA_BUF_IOCTL_SYNC: libc::c_ulong = 0x4008_6200;
const SYNC_START_READ: u64 = 1;
const SYNC_END_READ: u64 = 5;

pub fn read_dmabuf(image: &DmaBufImage) -> Result<Vec<u8>, String> {
    use std::os::fd::AsRawFd;
    let len = image.allocation_size as usize;
    let fd = image.fd.as_raw_fd();
    let map = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_SHARED,
            fd,
            0,
        )
    };
    if map == libc::MAP_FAILED {
        return Err(format!("mmap dma-buf: {}", std::io::Error::last_os_error()));
    }
    let start = SYNC_START_READ;
    unsafe { libc::ioctl(fd, DMA_BUF_IOCTL_SYNC, &start) };
    let out = unsafe { std::slice::from_raw_parts(map as *const u8, len) }.to_vec();
    let end = SYNC_END_READ;
    unsafe { libc::ioctl(fd, DMA_BUF_IOCTL_SYNC, &end) };
    unsafe { libc::munmap(map, len) };
    Ok(out)
}
