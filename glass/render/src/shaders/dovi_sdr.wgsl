@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let y = textureSample(y_texture, tex_sampler, in.tex_coord).r;
    let uv = chroma_bilinear(uv_texture, in.tex_coord);
    let sdr = dv_tone(dv_light_nits(y, uv)) / params.a.w;
    let r = 1.6605 * sdr.r - 0.5876 * sdr.g - 0.0728 * sdr.b;
    let g = -0.1246 * sdr.r + 1.1329 * sdr.g - 0.0083 * sdr.b;
    let b = -0.0182 * sdr.r - 0.1006 * sdr.g + 1.1187 * sdr.b;
    let lin = clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(srgb_oetf(lin.r), srgb_oetf(lin.g), srgb_oetf(lin.b), 1.0);
}
