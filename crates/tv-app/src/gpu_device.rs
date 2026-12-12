use anyhow::{Context, Result};
use glass_bench_render::Gpu;

pub fn open(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu> {
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        force_fallback_adapter: false,
        compatible_surface: surface,
        apply_limit_buckets: false,
    }))
    .context("no adapter")?;
    let wanted = adapter.features() & wgpu::Features::TEXTURE_FORMAT_16BIT_NORM;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("tvbench"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        required_features: wanted,
        ..Default::default()
    }))
    .context("no device")?;
    Ok(Gpu {
        instance,
        adapter,
        device,
        queue,
    })
}
