const KR: f32 = 0.2627;
const KG: f32 = 0.6780;
const KB: f32 = 0.0593;
const PQ_M1: f32 = 0.1593017578125;
const PQ_M2: f32 = 78.84375;
const PQ_C1: f32 = 0.8359375;
const PQ_C2: f32 = 18.8515625;
const PQ_C3: f32 = 18.6875;
const PQ_PEAK: f32 = 10000.0;
const HLG_A: f32 = 0.17883277;
const HLG_B: f32 = 0.28466892;
const HLG_C: f32 = 0.55991073;
const HLG_NOMINAL_PEAK: f32 = 1000.0;
const HLG_GAMMA_MINUS_ONE: f32 = 0.2;
const SDR_WHITE: f32 = 203.0;

fn pq_eotf(e: f32) -> f32 {
    let p = pow(clamp(e, 0.0, 1.0), 1.0 / PQ_M2);
    let num = max(p - PQ_C1, 0.0);
    let den = PQ_C2 - PQ_C3 * p;
    return pow(num / den, 1.0 / PQ_M1);
}

fn pq_inverse_eotf(y: f32) -> f32 {
    let p = pow(clamp(y, 0.0, 1.0), PQ_M1);
    return pow((PQ_C1 + PQ_C2 * p) / (1.0 + PQ_C3 * p), PQ_M2);
}

fn hlg_inverse_oetf(e: f32) -> f32 {
    let c = clamp(e, 0.0, 1.0);
    if (c <= 0.5) {
        return c * c / 3.0;
    }
    return (exp((c - HLG_C) / HLG_A) + HLG_B) / 12.0;
}

fn bt2390_eetf(y_nits: f32, source_peak: f32, source_min: f32, target_max: f32) -> f32 {
    if (target_max >= source_peak) {
        return min(y_nits, source_peak);
    }
    let lw = pq_inverse_eotf(source_peak / PQ_PEAK);
    let lb = pq_inverse_eotf(source_min / PQ_PEAK);
    let tmax = pq_inverse_eotf(target_max / PQ_PEAK);
    let tmin = pq_inverse_eotf(0.0);
    let span = lw - lb;
    let e1 = clamp((pq_inverse_eotf(y_nits / PQ_PEAK) - lb) / span, 0.0, 1.0);
    let max_lum = (tmax - lb) / span;
    let min_lum = (tmin - lb) / span;
    let ks = 1.5 * max_lum - 0.5;
    var e2 = e1;
    if (e1 >= ks) {
        let t = (e1 - ks) / (1.0 - ks);
        let t2 = t * t;
        let t3 = t2 * t;
        e2 = (2.0 * t3 - 3.0 * t2 + 1.0) * ks
            + (t3 - 2.0 * t2 + t) * (1.0 - ks)
            + (3.0 * t2 - 2.0 * t3) * max_lum;
    }
    let one_minus = 1.0 - e2;
    let sq = one_minus * one_minus;
    let e3 = e2 + min_lum * sq * sq;
    let e4 = e3 * span + lb;
    return pq_eotf(e4) * PQ_PEAK;
}

fn ycbcr_to_bt2020_nonlinear(y: f32, cb: f32, cr: f32, full_range: bool) -> vec3<f32> {
    var yn: f32;
    var cbn: f32;
    var crn: f32;
    if (full_range) {
        yn = y;
        cbn = cb - 128.0 / 255.0;
        crn = cr - 128.0 / 255.0;
    } else {
        yn = (y * 255.0 - 16.0) / 219.0;
        cbn = (cb * 255.0 - 128.0) / 224.0;
        crn = (cr * 255.0 - 128.0) / 224.0;
    }
    let r = yn + 2.0 * (1.0 - KR) * crn;
    let b = yn + 2.0 * (1.0 - KB) * cbn;
    let g = (yn - KR * r - KB * b) / KG;
    return clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn display_light_nits(nl: vec3<f32>, is_hlg: bool) -> vec3<f32> {
    if (is_hlg) {
        let s = vec3<f32>(hlg_inverse_oetf(nl.r), hlg_inverse_oetf(nl.g), hlg_inverse_oetf(nl.b));
        let ys = KR * s.r + KG * s.g + KB * s.b;
        let gain = HLG_NOMINAL_PEAK * pow(max(ys, 1e-10), HLG_GAMMA_MINUS_ONE);
        return s * gain;
    }
    return vec3<f32>(pq_eotf(nl.r), pq_eotf(nl.g), pq_eotf(nl.b)) * PQ_PEAK;
}

fn tone_light_nits(nl: vec3<f32>, is_hlg: bool, source_peak: f32, source_min: f32, target_max: f32) -> vec3<f32> {
    let light = display_light_nits(nl, is_hlg);
    let luma = KR * light.r + KG * light.g + KB * light.b;
    var scale = 0.0;
    if (luma > 1e-6) {
        scale = bt2390_eetf(luma, source_peak, source_min, target_max) / luma;
    }
    return light * scale;
}

fn srgb_oetf(l: f32) -> f32 {
    let c = clamp(l, 0.0, 1.0);
    if (c <= 0.0031308) {
        return c * 12.92;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn srgb_eotf(e: f32) -> f32 {
    let c = clamp(e, 0.0, 1.0);
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn chroma_bilinear(uv_texture: texture_2d<f32>, coord: vec2<f32>) -> vec2<f32> {
    let dims = vec2<f32>(textureDimensions(uv_texture));
    let pos = coord * dims - vec2<f32>(0.5);
    let base = floor(pos);
    let t = pos - base;
    let hi = vec2<i32>(dims) - vec2<i32>(1);
    let p0 = clamp(vec2<i32>(base), vec2<i32>(0), hi);
    let p1 = clamp(vec2<i32>(base) + vec2<i32>(1), vec2<i32>(0), hi);
    let a = textureLoad(uv_texture, vec2<i32>(p0.x, p0.y), 0).rg;
    let b = textureLoad(uv_texture, vec2<i32>(p1.x, p0.y), 0).rg;
    let c = textureLoad(uv_texture, vec2<i32>(p0.x, p1.y), 0).rg;
    let d = textureLoad(uv_texture, vec2<i32>(p1.x, p1.y), 0).rg;
    return mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
}
