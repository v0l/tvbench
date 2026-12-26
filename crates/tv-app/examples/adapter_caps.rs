fn main() {
    let instance = wgpu::Instance::default();
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let formats = [
        wgpu::TextureFormat::R8Unorm,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgb10a2Unorm,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureFormat::R16Unorm,
        wgpu::TextureFormat::Rg16Unorm,
        wgpu::TextureFormat::R16Float,
        wgpu::TextureFormat::Rg16Float,
    ];
    for adapter in adapters {
        let info = adapter.get_info();
        println!(
            "adapter {} backend {:?} type {:?} driver {}",
            info.name, info.backend, info.device_type, info.driver
        );
        println!("features {:?}", adapter.features());
        let limits = adapter.limits();
        println!(
            "max_texture_dimension_2d {}",
            limits.max_texture_dimension_2d
        );
        println!("max_buffer_size {}", limits.max_buffer_size);
        println!("downlevel {:?}", adapter.get_downlevel_capabilities().flags);
        for f in formats {
            let caps = adapter.get_texture_format_features(f);
            println!(
                "format {:?} usages {:?} flags {:?}",
                f, caps.allowed_usages, caps.flags
            );
        }
    }
}
