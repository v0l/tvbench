struct Params {
    a: vec4<f32>,
    b: vec4<f32>,
    uv: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var y_texture: texture_2d<f32>;
@group(0) @binding(2) var uv_texture: texture_2d<f32>;
@group(0) @binding(3) var tex_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
};

var<private> QUAD_POSITIONS: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(1.0, -1.0),
    vec2<f32>(-1.0, 1.0),
    vec2<f32>(-1.0, 1.0),
    vec2<f32>(1.0, -1.0),
    vec2<f32>(1.0, 1.0),
);

var<private> QUAD_TEX_COORDS: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 1.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(0.0, 0.0),
    vec2<f32>(0.0, 0.0),
    vec2<f32>(1.0, 1.0),
    vec2<f32>(1.0, 0.0),
);

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var output: VertexOutput;
    let pos = QUAD_POSITIONS[vertex_index];
    output.position = vec4<f32>(pos.x, pos.y, 0.0, 1.0);
    output.tex_coord = QUAD_TEX_COORDS[vertex_index] * params.uv.xy + params.uv.zw;
    return output;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let y = textureSample(y_texture, tex_sampler, in.tex_coord).r;
    let uv = chroma_bilinear(uv_texture, in.tex_coord);
    let nl = ycbcr_to_bt2020_nonlinear(y, uv.r, uv.g, params.b.x > 0.5);
    let light = tone_light_nits(nl, params.a.x > 0.5, params.a.y, params.a.z, params.a.w);
    let sdr = light / params.a.w;
    let r = 1.6605 * sdr.r - 0.5876 * sdr.g - 0.0728 * sdr.b;
    let g = -0.1246 * sdr.r + 1.1329 * sdr.g - 0.0083 * sdr.b;
    let b = -0.0182 * sdr.r - 0.1006 * sdr.g + 1.1187 * sdr.b;
    let lin = clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
    let out = vec3<f32>(srgb_oetf(lin.r), srgb_oetf(lin.g), srgb_oetf(lin.b));
    return vec4<f32>(out, 1.0);
}
