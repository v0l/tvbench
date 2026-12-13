use glass_bench_render::Gpu;
use lumina_video_core::capabilities::{open_gpu, GpuSelection};

pub fn open_masked(
    instance: wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
    masked: wgpu::Features,
) -> anyhow::Result<Gpu> {
    let selection = GpuSelection {
        pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
        masked,
    };
    let (adapter, device, queue) =
        open_gpu(&instance, surface, &selection).map_err(anyhow::Error::msg)?;
    Ok(Gpu {
        instance,
        adapter,
        device,
        queue,
    })
}
