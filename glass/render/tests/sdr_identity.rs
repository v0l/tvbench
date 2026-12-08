use std::sync::Arc;

use glass_bench_render::showcase::showcase;
use glass_bench_render::{Gpu, Renderer};

fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[test]
fn sdr_showcase_is_byte_identical_to_the_pinned_hash() {
    let mut r = Renderer::new(Arc::new(Gpu::headless().unwrap())).unwrap();
    let p = showcase(&mut r, 640.0, 360.0);
    r.render(&p).unwrap();
    let (_, _, px) = r.read_rgba().unwrap();
    let h = fnv(&px);
    eprintln!("sdr showcase hash {h:016x}");
    assert_eq!(h, 0x5c3b2e22c9d1c1e8, "{h:016x}");
}
