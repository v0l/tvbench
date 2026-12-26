use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::images::{DiskCache, Fetcher, ImageSource};
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgModel};
use tv_core::media::MediaId;
use tv_core::metadata::Mode;

const NAMES: [&str; 20] = [
    "BBC Two HD",
    "STV",
    "BBC Three HD",
    "ITV4 HD",
    "Sky History",
    "Discovery",
    "Challenge",
    "U&W",
    "Crime+Inv",
    "U&Drama",
    "Food Network",
    "TRUE CRIME",
    "TRUE CRIME X",
    "LEGEND",
    "Quest Red",
    "ID",
    "U&Yesterday",
    "BLAZE",
    "Disc.Turbo",
    "Disc.History",
];

struct Counting {
    requests: AtomicUsize,
    log: Mutex<Vec<String>>,
}

impl Fetcher for Counting {
    fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let ImageSource::Url(u) = s else {
            return Err("not a url".into());
        };
        let bytes = tv_app::textures::http_get(u)?;
        let fmt = image::guess_format(&bytes)
            .map(|f| format!("{f:?}"))
            .unwrap_or_else(|_| "unknown".into());
        let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        self.log.lock().unwrap().push(format!(
            "{} {} bytes {} {}x{}",
            u.rsplit('/').next().unwrap(),
            bytes.len(),
            fmt,
            img.width(),
            img.height()
        ));
        Ok(bytes)
    }
}

fn frames(a: &mut App, st: &mut Stage, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, 1280.0, 720.0);
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
#[ignore]
fn five_real_logos_are_fetched_decoded_cached_and_not_fetched_twice() {
    let Ok(shots) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    let root = std::env::temp_dir().join(format!("tvb-logo-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cfg = root.join("cfg");
    let cache_dir = root.join("cache");
    std::fs::create_dir_all(&cfg).unwrap();
    tv_app::config::override_config_dir_on_this_thread(Some(cfg.clone()));
    let config = tv_core::store::config_store(&cfg).unwrap();
    let library = tv_core::store::library_store(&cfg).unwrap();
    tv_core::metadata::enricher::set_mode(&config, "sat", Mode::Tmdb).unwrap();

    let names: Vec<String> = NAMES.iter().map(|s| s.to_string()).collect();
    let urls = tv_providers::logos::logo_urls(
        &config,
        &library,
        "sat",
        &names,
        tv_core::metadata::enricher::system_clock()(),
        &tv_providers::logos::fetch_logo_text,
    );
    let resolved = urls.iter().filter(|u| u.is_some()).count();
    println!("E2E resolved {resolved} of {}", names.len());

    let chosen: Vec<usize> = urls
        .iter()
        .enumerate()
        .filter(|(_, u)| u.is_some())
        .map(|(i, _)| i)
        .take(5)
        .collect();
    let mut order: Vec<usize> = chosen.clone();
    order.extend((0..NAMES.len()).filter(|i| !chosen.contains(i)));
    let channels: Vec<EpgChannel> = order
        .iter()
        .enumerate()
        .map(|(slot, i)| {
            EpgChannel::new(
                MediaId::new("sat", format!("k{slot}")),
                100 + slot as u32,
                NAMES[*i],
            )
        })
        .collect();
    let logos: Vec<(MediaId, String)> = chosen
        .iter()
        .enumerate()
        .map(|(slot, i)| (channels[slot].id.clone(), urls[*i].clone().unwrap()))
        .collect();
    let mut model = EpgModel::new(channels.clone(), 1_800_000_000, 3 * 3600);
    model.set_logos(&logos);

    let cap: u64 = 1 << 20;
    let fetcher = Arc::new(Counting {
        requests: AtomicUsize::new(0),
        log: Mutex::new(Vec::new()),
    });
    let mut st = Stage::with_fetcher(
        Arc::new(Gpu::headless().unwrap()),
        fetcher.clone(),
        DiskCache::new(cache_dir.clone(), cap),
    )
    .unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(model.clone());
    a.settle(0.3);
    for _ in 0..40 {
        frames(&mut a, &mut st, 10);
        if fetcher.requests.load(Ordering::SeqCst) >= 5 && fetcher.log.lock().unwrap().len() >= 5 {
            break;
        }
    }
    frames(&mut a, &mut st, 30);
    let first = fetcher.requests.load(Ordering::SeqCst);
    for l in fetcher.log.lock().unwrap().iter() {
        println!("E2E image {l}");
    }
    println!("E2E first view requests {first}");
    assert!(first >= 5, "{first}");

    st.begin_frame(1.0 / 60.0);
    let p = a.paint(&mut st, 1280.0, 720.0);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    glass_bench_render::image_out::write_png(
        &std::path::Path::new(&shots).join("e2e_real_logos_1280x720.png"),
        fw,
        fh,
        &rgba,
    )
    .unwrap();

    frames(&mut a, &mut st, 30);
    assert_eq!(
        fetcher.requests.load(Ordering::SeqCst),
        first,
        "same session, second view"
    );

    let files: Vec<_> = std::fs::read_dir(&cache_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .collect();
    let size: u64 = files
        .iter()
        .map(|f| f.metadata().map(|m| m.len()).unwrap_or(0))
        .sum();
    println!("E2E cache files {} bytes {size} cap {cap}", files.len());
    assert!(files.len() >= 5);
    assert!(size <= cap);

    drop(st);
    drop(a);
    let again = Arc::new(Counting {
        requests: AtomicUsize::new(0),
        log: Mutex::new(Vec::new()),
    });
    let mut st2 = Stage::with_fetcher(
        Arc::new(Gpu::headless().unwrap()),
        again.clone(),
        DiskCache::new(cache_dir, cap),
    )
    .unwrap();
    let mut b = App::new();
    b.wait_loaded();
    b.open_live_with_model(model);
    b.settle(0.3);
    frames(&mut b, &mut st2, 60);
    println!(
        "E2E second session requests {}",
        again.requests.load(Ordering::SeqCst)
    );
    assert_eq!(
        again.requests.load(Ordering::SeqCst),
        0,
        "served from the poster cache"
    );
}
