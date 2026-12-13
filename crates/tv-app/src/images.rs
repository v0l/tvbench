use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

pub trait Fetcher: Send + Sync {
    fn fetch(&self, source: &ImageSource) -> Result<Vec<u8>, String>;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageSource {
    Url(String),
    Sheet(String),
    Generated { seed: u64, kind: u8 },
}

impl ImageSource {
    pub fn cache_key(&self, w: u32, h: u32) -> String {
        let raw = match self {
            ImageSource::Url(u) => format!("u:{u}:{w}x{h}"),
            ImageSource::Sheet(u) => format!("s:{u}"),
            ImageSource::Generated { seed, kind } => format!("g:{seed}:{kind}:{w}x{h}"),
        };
        format!("{:016x}", tv_core::media::fnv(&raw))
    }
}

#[derive(Clone, Debug)]
pub struct Decoded {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

pub struct DiskCache {
    dir: PathBuf,
    cap_bytes: u64,
}

impl DiskCache {
    pub fn new(dir: PathBuf, cap_bytes: u64) -> DiskCache {
        let _ = fs::create_dir_all(&dir);
        DiskCache { dir, cap_bytes }
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.rgba"))
    }

    pub fn get(&self, key: &str) -> Option<Decoded> {
        let bytes = fs::read(self.path(key)).ok()?;
        if bytes.len() < 8 {
            return None;
        }
        let w = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
        let h = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        if bytes.len() != 8 + (w as usize) * (h as usize) * 4 {
            let _ = fs::remove_file(self.path(key));
            return None;
        }
        let _ = fs::File::open(self.path(key)).and_then(|f| f.set_modified(SystemTime::now()));
        Some(Decoded {
            w,
            h,
            rgba: bytes[8..].to_vec(),
        })
    }

    pub fn put(&self, key: &str, d: &Decoded) {
        let mut out = Vec::with_capacity(8 + d.rgba.len());
        out.extend_from_slice(&d.w.to_le_bytes());
        out.extend_from_slice(&d.h.to_le_bytes());
        out.extend_from_slice(&d.rgba);
        let tmp = self.dir.join(format!("{key}.tmp"));
        if fs::write(&tmp, &out).is_ok() {
            let _ = fs::rename(&tmp, self.path(key));
        }
        self.trim();
    }

    pub fn size(&self) -> u64 {
        self.entries().iter().map(|(_, s, _)| *s).sum()
    }

    fn entries(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        let Ok(rd) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        rd.filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|x| x == "rgba").unwrap_or(false))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((e.path(), m.len(), m.modified().ok()?))
            })
            .collect()
    }

    pub fn trim(&self) {
        let mut entries = self.entries();
        let mut total: u64 = entries.iter().map(|(_, s, _)| *s).sum();
        if total <= self.cap_bytes {
            return;
        }
        entries.sort_by_key(|(_, _, t)| *t);
        for (p, s, _) in entries {
            if total <= self.cap_bytes {
                break;
            }
            if fs::remove_file(&p).is_ok() {
                total -= s;
            }
        }
    }
}

pub fn decode_whole(bytes: &[u8]) -> Result<Decoded, String> {
    let rgba = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    Ok(Decoded {
        w: rgba.width(),
        h: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub const DOWNSCALE_FILTER: image::imageops::FilterType = image::imageops::FilterType::Lanczos3;

fn fit(img: image::DynamicImage, w: u32, h: u32) -> image::DynamicImage {
    let (sw, sh) = (img.width(), img.height());
    if h == 0 {
        let tw = w.min(sw).max(1);
        if tw == sw {
            return img;
        }
        let th = ((sh as u64 * tw as u64).div_ceil(sw as u64) as u32).max(1);
        return img.resize_exact(tw, th, DOWNSCALE_FILTER);
    }
    let want = w as f64 / h as f64;
    let (cw, ch) = if sw as f64 / sh as f64 > want {
        (((sh as f64 * want).round() as u32).clamp(1, sw), sh)
    } else {
        (sw, ((sw as f64 / want).round() as u32).clamp(1, sh))
    };
    let cropped = if (cw, ch) == (sw, sh) {
        img
    } else {
        img.crop_imm((sw - cw) / 2, (sh - ch) / 2, cw, ch)
    };
    if cw > w {
        cropped.resize_exact(w, h, DOWNSCALE_FILTER)
    } else {
        cropped
    }
}

pub fn decode_and_fit(bytes: &[u8], w: u32, h: u32) -> Result<Decoded, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let img = fit(img, w, h);
    let rgba = img.to_rgba8();
    Ok(Decoded {
        w: rgba.width(),
        h: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub struct Request {
    pub id: u64,
    pub source: ImageSource,
    pub w: u32,
    pub h: u32,
}

pub struct Loaded {
    pub id: u64,
    pub result: Result<Decoded, String>,
}

pub struct ImagePipeline {
    tx: Sender<Request>,
    rx: Receiver<Loaded>,
    pending: HashMap<u64, ()>,
    next: u64,
    pub requested: u64,
}

impl ImagePipeline {
    pub fn new(fetcher: Arc<dyn Fetcher>, cache: DiskCache, workers: usize) -> ImagePipeline {
        let (tx, rx_req) = channel::<Request>();
        let (tx_out, rx) = channel::<Loaded>();
        let rx_req = Arc::new(Mutex::new(rx_req));
        let cache = Arc::new(cache);
        for _ in 0..workers.max(1) {
            let rx_req = rx_req.clone();
            let tx_out = tx_out.clone();
            let fetcher = fetcher.clone();
            let cache = cache.clone();
            std::thread::spawn(move || {
                loop {
                    let req = match rx_req.lock().unwrap().recv() {
                        Ok(r) => r,
                        Err(_) => return,
                    };
                    let key = req.source.cache_key(req.w, req.h);
                    let result = if let Some(d) = cache.get(&key) {
                        log::trace!("image cache hit {}x{}", req.w, req.h);
                        Ok(d)
                    } else {
                        let sheet = matches!(req.source, ImageSource::Sheet(_));
                        let started = std::time::Instant::now();
                        fetcher
                            .fetch(&req.source)
                            .and_then(|b| {
                                let fetched_ms = started.elapsed().as_millis();
                                let decoded = if sheet {
                                    decode_whole(&b)
                                } else {
                                    decode_and_fit(&b, req.w, req.h)
                                };
                                log::debug!(
                                    "image miss: {} bytes fetched in {fetched_ms} ms, decoded to {}x{} in {} ms",
                                    b.len(),
                                    req.w,
                                    req.h,
                                    started.elapsed().as_millis() - fetched_ms
                                );
                                decoded
                            })
                            .inspect(|d| cache.put(&key, d))
                            .inspect_err(|e| log::debug!("image load failed: {}", tv_core::redact::redact(e)))
                    };
                    if tx_out.send(Loaded { id: req.id, result }).is_err() {
                        return;
                    }
                    crate::wake::notify();
                }
            });
        }
        ImagePipeline {
            tx,
            rx,
            pending: HashMap::new(),
            next: 1,
            requested: 0,
        }
    }

    pub fn request(&mut self, source: ImageSource, w: u32, h: u32) -> u64 {
        let id = self.next;
        self.next += 1;
        self.requested += 1;
        self.pending.insert(id, ());
        let _ = self.tx.send(Request { id, source, w, h });
        id
    }

    pub fn poll(&mut self, max: usize) -> Vec<Loaded> {
        let mut out = Vec::new();
        while out.len() < max {
            match self.rx.try_recv() {
                Ok(l) => {
                    self.pending.remove(&l.id);
                    out.push(l);
                }
                Err(_) => break,
            }
        }
        out
    }

    pub fn in_flight(&self) -> usize {
        self.pending.len()
    }
}

pub fn default_cache_dir() -> PathBuf {
    if let Ok(d) = std::env::var("TVBENCH_CACHE") {
        return PathBuf::from(d);
    }
    let base = std::env::var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(|h| Path::new(&h).join(".cache")))
        .unwrap_or_else(|_| PathBuf::from("/tmp"));
    base.join("tvbench").join("images")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tvb-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 99, 255]));
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn decode_resizes_to_card_size() {
        let d = decode_and_fit(&png(1000, 500), 240, 360).unwrap();
        assert_eq!((d.w, d.h), (240, 360));
        assert_eq!(d.rgba.len(), 240 * 360 * 4);
    }

    #[test]
    fn corrupt_bytes_are_an_error_not_a_panic() {
        assert!(decode_and_fit(b"not an image", 10, 10).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn disk_cache_round_trips_and_enforces_the_cap_evicting_oldest() {
        let dir = tmp("cap");
        let cache = DiskCache::new(dir.clone(), 3 * (8 + 100 * 4) as u64);
        let d = Decoded {
            w: 10,
            h: 10,
            rgba: vec![7; 400],
        };
        for i in 0..3 {
            cache.put(&format!("k{i}"), &d);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(cache.get("k0").is_some());
        std::thread::sleep(std::time::Duration::from_millis(20));
        cache.put("k3", &d);
        assert!(cache.size() <= 3 * 408);
        assert!(cache.get("k1").is_none(), "oldest untouched entry evicted");
        assert!(cache.get("k0").is_some(), "recently read entry kept");
        assert!(cache.get("k3").is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn truncated_cache_file_is_discarded() {
        let dir = tmp("trunc");
        let cache = DiskCache::new(dir.clone(), 1 << 20);
        fs::write(dir.join("bad.rgba"), [1, 0, 0, 0, 1, 0, 0, 0, 5]).unwrap();
        assert!(cache.get("bad").is_none());
        assert!(!dir.join("bad.rgba").exists());
        let _ = fs::remove_dir_all(dir);
    }

    struct Gated {
        open: Arc<std::sync::atomic::AtomicBool>,
        fetches: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Fetcher for Gated {
        fn fetch(&self, _s: &ImageSource) -> Result<Vec<u8>, String> {
            use std::sync::atomic::Ordering::SeqCst;
            self.fetches.fetch_add(1, SeqCst);
            while !self.open.load(SeqCst) {
                std::thread::yield_now();
            }
            Ok(png(64, 96))
        }
    }

    #[test]
    fn pipeline_delivers_off_thread_and_second_load_hits_the_cache() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        let dir = tmp("pipe");
        let open = Arc::new(AtomicBool::new(false));
        let fetches = Arc::new(AtomicUsize::new(0));
        let fetcher = Gated { open: open.clone(), fetches: fetches.clone() };
        let mut p = ImagePipeline::new(Arc::new(fetcher), DiskCache::new(dir.clone(), 1 << 24), 2);
        let src = ImageSource::Url("http://x/a.png".into());
        let id = p.request(src.clone(), 32, 48);
        assert!(p.poll(8).is_empty(), "request returns while the fetch is held");
        open.store(true, SeqCst);
        let mut got = Vec::new();
        while got.is_empty() {
            got = p.poll(8);
            std::thread::yield_now();
        }
        assert_eq!(fetches.load(SeqCst), 1);
        assert_eq!(got[0].id, id);
        assert_eq!(got[0].result.as_ref().unwrap().w, 32);
        p.request(src, 32, 48);
        let mut again = Vec::new();
        while again.is_empty() {
            again = p.poll(8);
            std::thread::yield_now();
        }
        assert_eq!(fetches.load(SeqCst), 1, "the second load is served from the cache");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failing_fetch_reports_an_error_for_that_request_only() {
        struct Bad;
        impl Fetcher for Bad {
            fn fetch(&self, s: &ImageSource) -> Result<Vec<u8>, String> {
                match s {
                    ImageSource::Url(u) if u.contains("bad") => Err("offline".into()),
                    _ => Ok(png(8, 8)),
                }
            }
        }
        let dir = tmp("fail");
        let mut p = ImagePipeline::new(Arc::new(Bad), DiskCache::new(dir.clone(), 1 << 20), 1);
        let a = p.request(ImageSource::Url("bad".into()), 8, 8);
        let b = p.request(ImageSource::Url("good".into()), 8, 8);
        let mut all = Vec::new();
        while all.len() < 2 {
            all.extend(p.poll(8));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(all.iter().find(|l| l.id == a).unwrap().result.is_err());
        assert!(all.iter().find(|l| l.id == b).unwrap().result.is_ok());
        let _ = fs::remove_dir_all(dir);
    }
}
