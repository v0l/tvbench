struct Out {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> Out {
    var o: Out;
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    o.position = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    return o;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let code = floor(in.position.x);
    let value = (code + 0.37) / 1023.0;
    return vec4<f32>(value, value, value, 1.0);
}
