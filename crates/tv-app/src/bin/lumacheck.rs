use std::path::PathBuf;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    for p in &a {
        let img = image::open(PathBuf::from(p)).unwrap().to_rgb8();
        let (w, h) = img.dimensions();
        let mut sum = [0f64; 3];
        let mut band = [[0f64; 3]; 4];
        let mut cnt = [0f64; 4];
        for (x, y, px) in img.enumerate_pixels() {
            let _ = x;
            for c in 0..3 {
                sum[c] += px[c] as f64;
            }
            let b = ((y * 4) / h) as usize;
            for c in 0..3 {
                band[b][c] += px[c] as f64;
            }
            cnt[b] += 1.0;
        }
        let n = (w * h) as f64;
        let lum = |s: &[f64; 3], n: f64| (0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2]) / n;
        print!("{p}: mean luma {:.2}", lum(&sum, n));
        for b in 0..4 {
            print!("  band{b} {:.1}", lum(&band[b], cnt[b]));
        }
        println!();
    }
}
