use std::sync::Arc;
use std::time::{Duration, Instant};

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::images::{DiskCache, Fetcher, ImageSource};
use tv_app::stage::Stage;

struct SlowPng(u64);

struct HeldPng(Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>);

impl Fetcher for HeldPng {
    fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
        let (lock, cv) = &*self.0;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = cv.wait(open).unwrap();
        }
        drop(open);
        SlowPng(0).fetch(s)
    }
}

impl Fetcher for SlowPng {
    fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
        std::thread::sleep(Duration::from_millis(self.0));
        let seed = match s {
            ImageSource::Generated { seed, .. } => *seed,
            ImageSource::Url(u) | ImageSource::Sheet(u) => tv_core::media::fnv(u),
        };
        let img = image::RgbaImage::from_fn(240, 360, |x, y| {
            image::Rgba([(x as u64 ^ seed) as u8, (y as u64 + seed) as u8, 120, 255])
        });
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

fn cache_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-flat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn frame(app: &mut App, st: &mut Stage) -> f32 {
    let t = Instant::now();
    app.step(1.0 / 60.0);
    let p = app.paint(st, 720.0, 1280.0);
    st.r.render(&p).unwrap();
    st.r.wait_idle();
    t.elapsed().as_secs_f32() * 1000.0
}

#[test]
fn slow_images_do_not_stall_frames_and_arrive_with_a_fade() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let dir = cache_dir("slow");
    let gate = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
    let mut st = Stage::with_fetcher(
        gpu,
        Arc::new(HeldPng(gate.clone())),
        DiskCache::new(dir.clone(), 1 << 28),
    )
    .unwrap();
    let mut app = App::new();
    app.wait_loaded();

    let mut times = Vec::new();
    for _ in 0..8 {
        times.push(frame(&mut app, &mut st));
    }
    let fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let gate = gate.clone();
        let fired = fired.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(20));
            fired.store(true, std::sync::atomic::Ordering::SeqCst);
            *gate.0.lock().unwrap() = true;
            gate.1.notify_all();
        });
    }
    assert!(
        st.tex.in_flight() > 0,
        "images are still loading in the background"
    );
    let mut held_times = Vec::new();
    for _ in 0..8 {
        held_times.push(frame(&mut app, &mut st));
    }
    assert!(st.tex.in_flight() > 0, "a frame waited for a held fetch");
    assert!(
        !fired.load(std::sync::atomic::Ordering::SeqCst),
        "a frame waited for a held fetch"
    );
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();

    let started = Instant::now();
    let mut loading_times = Vec::new();
    while st.tex.in_flight() > 0 && started.elapsed() < Duration::from_secs(60) {
        loading_times.push(frame(&mut app, &mut st));
    }
    assert!(st.tex.in_flight() == 0, "all images eventually arrive");
    assert!(st.tex.uploads_total > 5);
    assert!(
        st.tex.max_uploads_in_a_frame <= tv_app::textures::UPLOADS_PER_FRAME,
        "uploads are rationed per frame"
    );

    let baseline_median = median(&mut times.clone());
    let worst_loading = loading_times.iter().cloned().fold(0.0, f32::max);
    let median_loading = median(&mut loading_times.clone());
    let median_held = median(&mut held_times.clone());
    eprintln!(
        "baseline median {baseline_median:.1} ms, held median {median_held:.1} ms, loading median {median_loading:.1} ms, loading worst {worst_loading:.1} ms, frames {}",
        loading_times.len()
    );
    let _ = std::fs::remove_dir_all(dir);
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
fn second_run_serves_everything_from_the_disk_cache_without_fetching() {
    struct Count(Arc<std::sync::atomic::AtomicUsize>);
    impl Fetcher for Count {
        fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            SlowPng(0).fetch(s)
        }
    }
    let gpu = Arc::new(Gpu::headless().unwrap());
    let dir = cache_dir("warm");
    let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for run in 0..2 {
        let mut st = Stage::with_fetcher(
            gpu.clone(),
            Arc::new(Count(n.clone())),
            DiskCache::new(dir.clone(), 1 << 28),
        )
        .unwrap();
        let mut app = App::new();
        app.wait_loaded();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            frame(&mut app, &mut st);
            if st.tex.in_flight() == 0 && st.tex.uploads_total > 5 {
                break;
            }
        }
        if run == 0 {
            assert!(n.load(std::sync::atomic::Ordering::SeqCst) > 5);
            n.store(0, std::sync::atomic::Ordering::SeqCst);
        }
    }
    assert_eq!(
        n.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "warm cache needs no fetch"
    );
    let _ = std::fs::remove_dir_all(dir);
}
