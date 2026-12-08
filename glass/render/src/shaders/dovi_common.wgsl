@group(0) @binding(4) var<uniform> dv: array<vec4<f32>, 184>;

fn dv_component(c: u32, sig: vec3<f32>) -> f32 {
    let base = 10u + c * 58u;
    var s = sig.x;
    if (c == 1u) {
        s = sig.y;
    } else if (c == 2u) {
        s = sig.z;
    }
    var idx = 0u;
    for (var i = 0u; i < 8u; i = i + 1u) {
        let pv = dv[base + i / 4u][i % 4u];
        if (s >= pv) {
            idx = idx + 1u;
        }
    }
    let coeffs = dv[base + 2u + idx];
    if (coeffs.w == 0.0) {
        return (coeffs.z * s + coeffs.y) * s + coeffs.x;
    }
    let order = u32(coeffs.w);
    let slot = base + 10u + idx * 6u;
    let sig_x = vec4<f32>(sig.x * sig.y, sig.x * sig.z, sig.y * sig.z, sig.x * sig.y * sig.z);
    var r = coeffs.x;
    r = r + dot(dv[slot].xyz, sig) + dot(dv[slot + 1u], sig_x);
    if (order >= 2u) {
        let sig2 = sig * sig;
        let sig_x2 = sig_x * sig_x;
        r = r + dot(dv[slot + 2u].xyz, sig2) + dot(dv[slot + 3u], sig_x2);
        if (order >= 3u) {
            r = r + dot(dv[slot + 4u].xyz, sig2 * sig) + dot(dv[slot + 5u], sig_x2 * sig_x);
        }
    }
    return r;
}

fn dv_reshape(code: vec3<f32>) -> vec3<f32> {
    let sig = clamp(code * dv[9].w, dv[7].xyz, dv[8].xyz);
    return clamp(
        vec3<f32>(dv_component(0u, sig), dv_component(1u, sig), dv_component(2u, sig)),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
}

fn dv_light_nits(y: f32, uv: vec2<f32>) -> vec3<f32> {
    let ycc = dv_reshape(vec3<f32>(y, uv.x, uv.y));
    let v = ycc - dv[3].xyz;
    let nl = vec3<f32>(dot(dv[0].xyz, v), dot(dv[1].xyz, v), dot(dv[2].xyz, v));
    let lms = vec3<f32>(pq_eotf(nl.x), pq_eotf(nl.y), pq_eotf(nl.z)) * PQ_PEAK;
    return max(
        vec3<f32>(dot(dv[4].xyz, lms), dot(dv[5].xyz, lms), dot(dv[6].xyz, lms)),
        vec3<f32>(0.0),
    );
}

fn dv_tone(light: vec3<f32>) -> vec3<f32> {
    let luma = KR * light.r + KG * light.g + KB * light.b;
    var scale = 0.0;
    if (luma > 1e-6) {
        scale = bt2390_eetf(luma, params.a.y, params.a.z, params.a.w) / luma;
    }
    return light * scale;
}
