use anyhow::{Context, Result};
use glass_bench_render::Gpu;

pub fn open(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu> {
    open_without(instance, surface, wgpu::Features::empty())
}

pub fn open_without(
    instance: wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
    masked: wgpu::Features,
) -> Result<Gpu> {
    let bus = std::env::var("TVBENCH_GPU_BUS").ok();
    let (adapter, device, queue) =
        lumina_video_core::capabilities::open_gpu(&instance, surface, bus.as_deref(), masked)
            .map_err(anyhow::Error::msg)
            .context("gpu")?;
    Ok(Gpu {
        instance,
        adapter,
        device,
        queue,
    })
}
