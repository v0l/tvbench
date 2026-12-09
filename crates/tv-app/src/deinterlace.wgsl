struct Params {
    size: vec4<u32>,
    flags: vec4<u32>,
    extra: vec4<u32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var y_cur: texture_2d<f32>;
@group(0) @binding(2) var u_cur: texture_2d<f32>;
@group(0) @binding(3) var v_cur: texture_2d<f32>;
@group(0) @binding(4) var y_prev: texture_2d<f32>;
@group(0) @binding(5) var u_prev: texture_2d<f32>;
@group(0) @binding(6) var v_prev: texture_2d<f32>;
@group(0) @binding(7) var tex_sampler: sampler;
@group(0) @binding(8) var chroma_done: texture_2d<f32>;

const METHOD_WEAVE: u32 = 0u;
const METHOD_ADAPTIVE: u32 = 2u;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn luma_at(prev: bool, x: i32, y: i32) -> f32 {
    let p = vec2<i32>(clamp(x, 0, i32(params.size.x) - 1), clamp(y, 0, i32(params.size.y) - 1));
    if (prev) {
        return textureLoad(y_prev, p, 0).r;
    }
    return textureLoad(y_cur, p, 0).r;
}

fn chroma_at(prev: bool, x: i32, y: i32) -> vec2<f32> {
    let p = vec2<i32>(clamp(x, 0, i32(params.size.z) - 1), clamp(y, 0, i32(params.size.w) - 1));
    let planar = params.flags.z == 1u;
    if (prev) {
        if (planar) {
            return vec2<f32>(textureLoad(u_prev, p, 0).r, textureLoad(v_prev, p, 0).r);
        }
        return textureLoad(u_prev, p, 0).rg;
    }
    if (planar) {
        return vec2<f32>(textureLoad(u_cur, p, 0).r, textureLoad(v_cur, p, 0).r);
    }
    return textureLoad(u_cur, p, 0).rg;
}

fn neighbour_rows(y: i32, h: i32) -> vec2<i32> {
    var above = y - 1;
    var below = y + 1;
    if (above < 0) {
        above = below;
    }
    if (below > h - 1) {
        below = above;
    }
    return vec2<i32>(max(above, 0), min(below, h - 1));
}

fn is_kept(y: i32) -> bool {
    return (y & 1) == i32(params.flags.x);
}

fn temporal_on() -> bool {
    return params.flags.y == METHOD_ADAPTIVE && params.flags.w == 1u;
}

fn partner_is_prev() -> bool {
    return false;
}

fn luma_value(x: i32, y: i32) -> f32 {
    let h = i32(params.size.y);
    if (params.flags.y == METHOD_WEAVE || is_kept(y)) {
        return luma_at(false, x, y);
    }
    let rows = neighbour_rows(y, h);
    var best = 0;
    var best_cost = abs(luma_at(false, x, rows.x) - luma_at(false, x, rows.y));
    for (var k = 0; k < 2; k = k + 1) {
        let d = 1 - 2 * k;
        let cost = abs(luma_at(false, x + d, rows.x) - luma_at(false, x - d, rows.y));
        if (cost < best_cost) {
            best_cost = cost;
            best = d;
        }
    }
    let spatial = 0.5 * (luma_at(false, x + best, rows.x) + luma_at(false, x - best, rows.y));
    if (!temporal_on()) {
        return spatial;
    }
    let partner = luma_at(partner_is_prev(), x, y);
    var motion = 0.0;
    for (var dx = -1; dx <= 1; dx = dx + 1) {
        motion = max(motion, abs(luma_at(false, x + dx, rows.x) - luma_at(true, x + dx, rows.x)));
        motion = max(motion, abs(luma_at(false, x + dx, rows.y) - luma_at(true, x + dx, rows.y)));
    }
    let diff = motion * params.color.z;
    return clamp(spatial, partner - diff, partner + diff);
}

fn chroma_value(x: i32, y: i32) -> vec2<f32> {
    let h = i32(params.size.w);
    if (params.flags.y == METHOD_WEAVE || is_kept(y)) {
        return chroma_at(false, x, y);
    }
    let rows = neighbour_rows(y, h);
    let spatial = 0.5 * (chroma_at(false, x, rows.x) + chroma_at(false, x, rows.y));
    if (!temporal_on()) {
        return spatial;
    }
    let partner = chroma_at(partner_is_prev(), x, y);
    var motion = vec2<f32>(0.0);
    for (var dx = -1; dx <= 1; dx = dx + 1) {
        motion = max(motion, abs(chroma_at(false, x + dx, rows.x) - chroma_at(true, x + dx, rows.x)));
        motion = max(motion, abs(chroma_at(false, x + dx, rows.y) - chroma_at(true, x + dx, rows.y)));
    }
    let diff = vec2<f32>(max(motion.x, motion.y)) * params.color.z;
    return clamp(spatial, partner - diff, partner + diff);
}

@fragment
fn fs_chroma(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = chroma_value(i32(pos.x), i32(pos.y));
    return vec4<f32>(uv.x, uv.y, 0.0, 1.0);
}

fn to_rgb(y: f32, u: f32, v: f32) -> vec3<f32> {
    var ys = y;
    var us = u - 0.5;
    var vs = v - 0.5;
    if (params.color.y < 0.5) {
        ys = (y - 0.0627) * 1.164;
        us = us * 1.138;
        vs = vs * 1.138;
    }
    var rgb: vec3<f32>;
    if (params.color.x > 0.5) {
        rgb = vec3<f32>(ys + 1.402 * vs, ys - 0.3441 * us - 0.7141 * vs, ys + 1.772 * us);
    } else {
        rgb = vec3<f32>(ys + 1.5748 * vs, ys - 0.1873 * us - 0.4681 * vs, ys + 1.8556 * us);
    }
    return clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_luma(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(f32(params.size.x), f32(params.size.y));
    let c = textureSampleLevel(chroma_done, tex_sampler, pos.xy / size, 0.0).rg;
    return vec4<f32>(to_rgb(luma_value(i32(pos.x), i32(pos.y)), c.x, c.y), 1.0);
}
