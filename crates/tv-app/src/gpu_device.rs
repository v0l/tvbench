use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use glass_bench_render::Gpu;

static TEN_BIT_PLANES: AtomicBool = AtomicBool::new(true);

pub struct FeaturePlan {
    pub required: wgpu::Features,
    pub ten_bit_planes: bool,
}

pub fn plan(available: wgpu::Features) -> FeaturePlan {
    let required = available & wgpu::Features::TEXTURE_FORMAT_16BIT_NORM;
    FeaturePlan {
        ten_bit_planes: !required.is_empty(),
        required,
    }
}

pub fn ten_bit_planes() -> bool {
    TEN_BIT_PLANES.load(Ordering::Relaxed)
}

pub fn plan_for(adapter: &wgpu::Adapter, masked: wgpu::Features) -> FeaturePlan {
    let plan = plan(adapter.features() - masked);
    TEN_BIT_PLANES.store(plan.ten_bit_planes, Ordering::Relaxed);
    if !plan.ten_bit_planes {
        log::info!("gpu has no 16 bit textures, 10 bit planes are held as 16 bit floats");
    }
    plan
}

pub fn open(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<Gpu> {
    open_without(instance, surface, wgpu::Features::empty())
}

pub fn open_without(
    instance: wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
    masked: wgpu::Features,
) -> Result<Gpu> {
    let adapter = match std::env::var("TVBENCH_GPU_BUS").ok().filter(|b| !b.is_empty()) {
        Some(bus) => pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN))
            .into_iter()
            .find(|a| a.get_info().device_pci_bus_id.eq_ignore_ascii_case(&bus))
            .with_context(|| format!("no adapter at pci {bus}"))?,
        None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))
        .context("no adapter")?,
    };
    let plan = plan_for(&adapter, masked);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("tvbench"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        required_features: plan.required,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adapter_without_sixteen_bit_textures_requires_nothing_and_says_no_ten_bit() {
        let p = plan(wgpu::Features::empty());
        assert!(p.required.is_empty());
        assert!(!p.ten_bit_planes);
    }

    #[test]
    fn an_adapter_with_sixteen_bit_textures_asks_for_them() {
        let p = plan(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM | wgpu::Features::TIMESTAMP_QUERY);
        assert_eq!(p.required, wgpu::Features::TEXTURE_FORMAT_16BIT_NORM);
        assert!(p.ten_bit_planes);
    }
}
