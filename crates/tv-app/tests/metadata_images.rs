use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tv_app::app::App;
use tv_app::data::Data;
use tv_app::images::{DiskCache, ImageSource};
use tv_app::metadata_runner::{DiskImages, Options};
use tv_core::media::{ImageKind, MediaId, MediaItem, MediaKind};
use tv_core::metadata::enricher::{Enricher, Services, set_mode, system_clock};
use tv_core::metadata::worker::{Conditions, ImageSink, Tick, Worker};
use tv_core::metadata::*;
use tv_core::registry::Registry;

fn png(w: u32, h: u32, shade: u8) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([shade, (x % 255) as u8, (y % 255) as u8, 255])
    });
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

struct ImageServer {
    base: String,
    hits: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for ImageServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

fn serve_images() -> ImageServer {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let hits = Arc::new(Mutex::new(Vec::new()));
    let (flag, log) = (stop.clone(), hits.clone());
    std::thread::spawn(move || {
        for s in listener.incoming() {
            if flag.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut s) = s else { continue };
            let log = log.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let line = head.lines().next().unwrap_or("").to_string();
                log.lock().unwrap().push(line.clone());
                let shade = line.bytes().fold(0u8, |a, b| a.wrapping_add(b));
                let body = png(600, 900, shade);
                let out = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(out.as_bytes());
                let _ = s.write_all(&body);
            });
        }
    });
    ImageServer { base, hits, stop }
}

struct Svc {
    base: String,
}

impl MetadataService for Svc {
    fn id(&self) -> &'static str {
        TMDB
    }
    fn name(&self) -> &'static str {
        "TMDB"
    }
    fn attribution(&self) -> &'static str {
        ""
    }
    fn search(
        &self,
        _: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>> {
        Ok(vec![Candidate {
            service: TMDB.into(),
            id: title.replace(' ', "_"),
            kind: SearchKind::Movie,
            title: title.into(),
            year,
            overview: None,
            poster_url: None,
        }])
    }
    fn fetch(&self, _: SearchKind, id: &str) -> MetadataResult<Metadata> {
        Ok(Metadata {
            service: TMDB.into(),
            id: id.into(),
            title: id.into(),
            overview: Some("Plot".into()),
            poster_url: Some(format!("{}/{id}/poster.png", self.base)),
            backdrop_url: Some(format!("{}/{id}/backdrop.png", self.base)),
            ..Metadata::default()
        })
    }
    fn episode(&self, _: &str, _: u32, _: u32) -> MetadataResult<EpisodeMeta> {
        Ok(EpisodeMeta::default())
    }
    fn image(&self, url: &str, _: ImageKind) -> MetadataResult<Vec<u8>> {
        tv_providers::logos::fetch_bytes(url).map_err(|_| MetadataError::Offline)
    }
    fn test(&self) -> MetadataResult<String> {
        Ok("ok".into())
    }
}

struct Up;

impl Conditions for Up {
    fn playing(&self) -> bool {
        false
    }
}

fn setup(base: &str, on: bool) -> (Enricher, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let config = tv_core::store::config_store(dir.path()).unwrap();
    let library = tv_core::store::library_store(dir.path()).unwrap();
    let svc = Arc::new(Svc {
        base: base.to_string(),
    });
    let services: Services = Arc::new(move |_| Some(svc.clone() as Arc<dyn MetadataService>));
    let e = Enricher::new(config, library, services, system_clock());
    if on {
        set_mode(e.config(), "folder", Mode::Tmdb).unwrap();
    }
    (e, dir)
}

fn queue(e: &Enricher, names: &[&str]) {
    for n in names {
        let item = MediaItem::new(MediaId::new("folder", *n), MediaKind::Movie, *n);
        e.queue_items("folder", std::slice::from_ref(&item), 50);
    }
}

fn drain(w: &mut Worker) {
    for _ in 0..50 {
        if matches!(w.tick(), Tick::Idle { .. } | Tick::Gated(_)) {
            return;
        }
    }
}

fn key_for(url: &str, w: u32, h: u32) -> String {
    ImageSource::Url(url.to_string()).cache_key(w, h)
}

#[test]
fn a_poster_and_a_backdrop_are_fetched_once_and_resized_once_into_the_real_cache() {
    let server = serve_images();
    let (e, _d) = setup(&server.base, true);
    let cache_dir = tempfile::tempdir().unwrap();
    let images = Arc::new(DiskImages::new(cache_dir.path().to_path_buf()));
    let mut w = Worker::new(&e, Arc::new(Up), images.clone());
    queue(&e, &["Quiet_Harbour_2020"]);
    drain(&mut w);
    let hits = server.hits.lock().unwrap().clone();
    assert_eq!(
        hits.iter().filter(|l| l.contains("poster.png")).count(),
        1,
        "{hits:?}"
    );
    assert_eq!(
        hits.iter().filter(|l| l.contains("backdrop.png")).count(),
        1,
        "{hits:?}"
    );
    let line = hits
        .iter()
        .find(|l| l.contains("poster.png"))
        .unwrap()
        .clone();
    let path = line.split_whitespace().nth(1).unwrap().to_string();
    let poster = format!("{}{}", server.base, path);
    let backdrop = poster.replace("poster.png", "backdrop.png");
    let probe = DiskCache::new(cache_dir.path().to_path_buf(), 1 << 30);
    let p = probe
        .get(&key_for(&poster, 240, 360))
        .expect("poster at the card size");
    assert_eq!((p.w, p.h), (240, 360));
    let b = probe
        .get(&key_for(&backdrop, 512, 288))
        .expect("backdrop at the backdrop size");
    assert_eq!((b.w, b.h), (512, 288));
    assert!(
        probe.get(&key_for(&poster, 600, 900)).is_none(),
        "the full size is never kept"
    );

    e.library().clear_metadata().unwrap();
    drain(&mut w);
    let hits = server.hits.lock().unwrap().clone();
    assert_eq!(
        hits.iter().filter(|l| l.contains("poster.png")).count(),
        1,
        "a second pass refetched an image already in the cache: {hits:?}"
    );
}

#[test]
fn the_cache_cap_evicts_the_least_recently_used_image_first() {
    let server = serve_images();
    let (e, _d) = setup(&server.base, true);
    let cache_dir = tempfile::tempdir().unwrap();
    let one = (8 + 240 * 360 * 4) as u64;
    let images = Arc::new(DiskImages::with_cap(
        cache_dir.path().to_path_buf(),
        one * 3,
    ));
    let mut w = Worker::new(&e, Arc::new(Up), images.clone());
    let titles = ["Alpha_One", "Beta_Two", "Gamma_Three", "Delta_Four"];
    for t in titles {
        queue(&e, &[t]);
        drain(&mut w);
        std::thread::sleep(Duration::from_millis(30));
    }
    let probe = DiskCache::new(cache_dir.path().to_path_buf(), 1 << 30);
    let has = |t: &str| {
        probe
            .get(&key_for(
                &format!("{}/{t}/poster.png", server.base),
                240,
                360,
            ))
            .is_some()
    };
    assert!(!has("Alpha_One"), "the oldest poster should be gone");
    assert!(has("Delta_Four"), "the newest poster should stay");
    assert!(images.cache().size() <= one * 3 + 8 * 1000);
}

#[test]
fn no_image_is_fetched_when_the_source_setting_is_off() {
    let server = serve_images();
    let (e, _d) = setup(&server.base, false);
    let cache_dir = tempfile::tempdir().unwrap();
    let images = Arc::new(DiskImages::new(cache_dir.path().to_path_buf()));
    let mut w = Worker::new(&e, Arc::new(Up), images.clone());
    queue(&e, &["Quiet_Harbour_2020"]);
    e.library()
        .work_push("folder", "folder:forced", "item", 50, "{\"kind\":\"movie\",\"title\":\"Forced\",\"year\":null,\"season\":null,\"episode\":null,\"show\":null}", 1)
        .unwrap();
    drain(&mut w);
    assert!(server.hits.lock().unwrap().is_empty());
    assert!(!images.has(
        &format!("{}/Forced/poster.png", server.base),
        ImageKind::Poster
    ));
}

#[test]
fn opening_details_queues_that_item_ahead_of_everything_else() {
    let server = serve_images();
    let (e, d) = setup(&server.base, true);
    tv_app::config::override_config_dir_on_this_thread(Some(d.path().to_path_buf()));
    let others: Vec<(String, String)> = (0..50)
        .map(|i| {
            (
                format!("folder:other{i}"),
                "{\"kind\":\"movie\",\"title\":\"Other\",\"year\":null,\"season\":null,\"episode\":null,\"show\":null}".to_string(),
            )
        })
        .collect();
    e.library()
        .work_push_many("folder", &others, "item", 50, 1)
        .unwrap();
    let mut a = App::with_data(Data::new(Registry::new()));
    a.start_metadata_with(
        e.clone(),
        Arc::new(tv_core::metadata::worker::NoImages),
        Options {
            power: Arc::new(tv_app::power_gate::NoPowerInfo),
            logos: None,
            fetcher: None,
        },
    );
    set_mode(e.config(), "folder", Mode::Off).unwrap();
    let item = MediaItem::new(
        MediaId::new("folder", "focused"),
        MediaKind::Movie,
        "Focused Film",
    );
    a.open_details_item(item);
    for _ in 0..60 {
        a.step(1.0 / 60.0);
    }
    assert!(
        e.library().work_get("folder", "folder:focused").is_none(),
        "nothing is queued while the setting is off"
    );
    set_mode(e.config(), "folder", Mode::Tmdb).unwrap();
    let item = MediaItem::new(
        MediaId::new("folder", "focused2"),
        MediaKind::Movie,
        "Focused Film",
    );
    a.open_details_item(item);
    let mut found = None;
    tv_wait::until("the details item to be queued", || {
        a.step(1.0 / 60.0);
        found = e.library().work_get("folder", "folder:focused2");
        found.is_some()
    });
    let row = found.expect("the details item was queued");
    assert!(
        row.priority >= tv_store::work::PRIORITY_DETAILS
            || row.state != tv_store::WorkState::Pending
    );
    let counts = Arc::new(AtomicUsize::new(0));
    let _ = counts;
    tv_app::config::override_config_dir_on_this_thread(None);
}
