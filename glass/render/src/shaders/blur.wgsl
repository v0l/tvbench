struct Params {
    v: vec4<f32>,
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var t: texture_2d<f32>;
@group(0) @binding(2) var s: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VOut {
    var o: VOut;
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    o.uv = vec2<f32>(x, y);
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    return o;
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let mode = p.v.z;
    if (mode < 0.5) {
        let o = p.v.xy * 0.5;
        var c = textureSample(t, s, v.uv + vec2<f32>(-o.x, -o.y));
        c += textureSample(t, s, v.uv + vec2<f32>(o.x, -o.y));
        c += textureSample(t, s, v.uv + vec2<f32>(-o.x, o.y));
        c += textureSample(t, s, v.uv + vec2<f32>(o.x, o.y));
        return c * 0.25;
    }
    if (mode < 1.5) {
        let d = p.v.xy;
        var c = textureSample(t, s, v.uv) * 0.2270270270;
        c += textureSample(t, s, v.uv + d * 1.3846153846) * 0.3162162162;
        c += textureSample(t, s, v.uv - d * 1.3846153846) * 0.3162162162;
        c += textureSample(t, s, v.uv + d * 3.2307692308) * 0.0702702703;
        c += textureSample(t, s, v.uv - d * 3.2307692308) * 0.0702702703;
        return c;
    }
    return textureSample(t, s, v.uv);
}
