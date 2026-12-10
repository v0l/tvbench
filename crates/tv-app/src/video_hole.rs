use std::sync::{Arc, Mutex};

use glass_bench_render::VideoLayer;
use tv_core::geom::Rect;

const SHADER: &str = "
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(p[i], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4(0.0, 0.0, 0.0, 0.0);
}
";

#[derive(Clone, Default)]
pub struct HoleHandle(Arc<Mutex<Option<Rect>>>);

impl HoleHandle {
    pub fn set(&self, rect: Option<Rect>) {
        *self.0.lock().unwrap() = rect;
    }

    pub fn get(&self) -> Option<Rect> {
        *self.0.lock().unwrap()
    }
}

pub struct HoleLayer {
    pipeline: wgpu::RenderPipeline,
    handle: HoleHandle,
}

impl HoleLayer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, handle: HoleHandle) -> HoleLayer {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("video hole"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("video hole"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("video hole"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        HoleLayer { pipeline, handle }
    }
}

pub fn scissor(rect: Rect, width: f32, height: f32) -> Option<(u32, u32, u32, u32)> {
    let x0 = rect.x.max(0.0).min(width);
    let y0 = rect.y.max(0.0).min(height);
    let x1 = rect.right().max(0.0).min(width);
    let y1 = rect.bottom().max(0.0).min(height);
    let (w, h) = (x1 - x0, y1 - y0);
    (w >= 1.0 && h >= 1.0).then_some((x0 as u32, y0 as u32, w as u32, h as u32))
}

impl VideoLayer for HoleLayer {
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, width: f32, height: f32) {
        let Some(rect) = self.handle.get() else {
            return;
        };
        let Some((x, y, w, h)) = scissor(rect, width, height) else {
            return;
        };
        pass.set_scissor_rect(x, y, w, h);
        pass.set_pipeline(&self.pipeline);
        pass.draw(0..3, 0..1);
    }
}
