@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let y = textureSample(y_texture, tex_sampler, in.tex_coord).r;
    let uv = chroma_bilinear(uv_texture, in.tex_coord);
    return vec4<f32>(dv_tone(dv_light_nits(y, uv)) / SDR_WHITE, 1.0);
}
