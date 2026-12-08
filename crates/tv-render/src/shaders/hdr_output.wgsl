struct Params {
    a: vec4<f32>,
};

@group(0) @binding(0) var video_texture: texture_2d<f32>;
@group(0) @binding(1) var ui_texture: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VertexOutput {
    var o: VertexOutput;
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    o.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    return o;
}

fn bt709_to_bt2020(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        0.6274 * c.r + 0.3293 * c.g + 0.0433 * c.b,
        0.0691 * c.r + 0.9195 * c.g + 0.0114 * c.b,
        0.0164 * c.r + 0.0880 * c.g + 0.8956 * c.b,
    );
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = vec2<i32>(in.position.xy);
    let video = textureLoad(video_texture, p, 0).rgb;
    let ui = textureLoad(ui_texture, p, 0);
    var ui_lin = vec3<f32>(0.0);
    if (ui.a > 0.0) {
        let straight = clamp(ui.rgb / ui.a, vec3<f32>(0.0), vec3<f32>(1.0));
        ui_lin = bt709_to_bt2020(vec3<f32>(srgb_eotf(straight.r), srgb_eotf(straight.g), srgb_eotf(straight.b)));
    }
    let lin = ui_lin * ui.a + video * (1.0 - ui.a);
    let nits = lin * SDR_WHITE;
    let code = vec3<f32>(
        pq_inverse_eotf(nits.r / PQ_PEAK),
        pq_inverse_eotf(nits.g / PQ_PEAK),
        pq_inverse_eotf(nits.b / PQ_PEAK),
    );
    return vec4<f32>(code, 1.0);
}
