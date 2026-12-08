struct Globals {
    size: vec2<f32>,
    pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct Inst {
    @location(0) rect: vec4<f32>,
    @location(1) c0: vec4<f32>,
    @location(2) c1: vec4<f32>,
    @location(3) uv: vec4<f32>,
    @location(4) clip: vec4<f32>,
    @location(5) grad: vec2<f32>,
    @location(6) misc: vec4<f32>,
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) rect: vec4<f32>,
    @location(2) @interpolate(flat) c0: vec4<f32>,
    @location(3) @interpolate(flat) c1: vec4<f32>,
    @location(4) @interpolate(flat) uv: vec4<f32>,
    @location(5) @interpolate(flat) clip: vec4<f32>,
    @location(6) @interpolate(flat) grad: vec2<f32>,
    @location(7) @interpolate(flat) misc: vec4<f32>,
};

const KIND_FILL: f32 = 0.0;
const KIND_SHADOW: f32 = 1.0;
const KIND_RING: f32 = 2.0;
const KIND_IMAGE: f32 = 3.0;
const KIND_SHINE: f32 = 4.0;
const KIND_RADIAL: f32 = 5.0;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Inst) -> VOut {
    var o: VOut;
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    var pad = 1.5 / g.pad.x;
    if (inst.misc.z == KIND_SHADOW) {
        pad = inst.misc.y * 3.0 + 2.0;
    }
    let origin = inst.rect.xy - vec2<f32>(pad);
    let extent = inst.rect.zw + vec2<f32>(pad * 2.0);
    let p = origin + corner * extent;
    let ndc = vec2<f32>(p.x / g.size.x * 2.0 - 1.0, 1.0 - p.y / g.size.y * 2.0);
    o.pos = vec4<f32>(ndc, 0.0, 1.0);
    o.p = p;
    o.rect = inst.rect;
    o.c0 = inst.c0;
    o.c1 = inst.c1;
    o.uv = inst.uv;
    o.clip = inst.clip;
    o.grad = inst.grad;
    o.misc = inst.misc;
    return o;
}

fn rrect_sd(p: vec2<f32>, rect: vec4<f32>, radius: f32) -> f32 {
    let half = rect.zw * 0.5;
    let center = rect.xy + half;
    let r = min(radius, min(half.x, half.y));
    let q = abs(p - center) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn hash(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7));
    return fract(sin(h) * 43758.5453);
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let kind = v.misc.z;
    let radius = v.misc.x;
    let param = v.misc.y;
    let d = rrect_sd(v.p, v.rect, radius);
    let center = v.rect.xy + v.rect.zw * 0.5;
    var color = v.c0;
    let px = g.pad.x;
    var cov = clamp(0.5 - d * px, 0.0, 1.0);

    if (kind == KIND_FILL) {
        let span = abs(v.grad.x) * v.rect.z + abs(v.grad.y) * v.rect.w;
        var t = 0.0;
        if (span > 0.0) {
            t = clamp(dot(v.p - center, v.grad) / span + 0.5, 0.0, 1.0);
        }
        color = mix(v.c0, v.c1, t);
    } else if (kind == KIND_SHADOW) {
        let sigma = max(param, 0.001);
        cov = 1.0 / (1.0 + exp(1.702 * d / sigma));
    } else if (kind == KIND_RING) {
        let w = param;
        cov = clamp(0.5 - (abs(d + w * 0.5) - w * 0.5) * px, 0.0, 1.0);
    } else if (kind == KIND_IMAGE) {
        let f = (v.p - v.rect.xy) / v.rect.zw;
        let uv = mix(v.uv.xy, v.uv.zw, clamp(f, vec2<f32>(0.0), vec2<f32>(1.0)));
        color = textureSample(tex, samp, uv) * v.c0;
    } else if (kind == KIND_SHINE) {
        let f = (v.p - v.rect.xy) / v.rect.zw;
        let s = f.x + f.y * 0.35;
        let at = param * 1.7 - 0.35;
        let x = (s - at) / 0.1;
        color = vec4<f32>(v.c0.rgb, v.c0.a * exp(-x * x));
    } else if (kind == KIND_RADIAL) {
        let e = (v.p - center) / (v.rect.zw * 0.5);
        let t = clamp(length(e), 0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        color = mix(v.c0, v.c1, s);
        cov = 1.0;
        if (radius > 0.0) {
            cov = clamp(0.5 - d * px, 0.0, 1.0);
        }
    }

    let cx = min(v.p.x - v.clip.x, v.clip.x + v.clip.z - v.p.x);
    let cy = min(v.p.y - v.clip.y, v.clip.y + v.clip.w - v.p.y);
    let clip_cov = clamp(cx * px + 0.5, 0.0, 1.0) * clamp(cy * px + 0.5, 0.0, 1.0);

    let a = color.a * cov * clip_cov;
    let n = (hash(v.p) - 0.5) / 255.0;
    return vec4<f32>(color.rgb + vec3<f32>(n), a);
}
