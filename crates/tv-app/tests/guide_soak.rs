use std::sync::Arc;
use std::time::{Duration, Instant};

use tv_app::app::App;
use tv_app::data::Data;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, Kind, Service};
use tv_providers::tuner::mpegts::{PACKET, Polarisation};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

const CAPTURE: &[u8] =
    include_bytes!("../../tv-providers/tests/fixtures/satip/astra_10847_v_tables.ts");

struct Air;
struct Feed {
    data: Vec<u8>,
    at: usize,
}

impl TsStream for Feed {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        if self.at >= self.data.len() {
            std::thread::sleep(wait.min(Duration::from_millis(5)));
            return Err(TunerError::Timeout);
        }
        let end = (self.at + PACKET * 7).min(self.data.len());
        let out = self.data[self.at..end].to_vec();
        self.at = end;
        Ok(out)
    }
    fn signal(&self) -> Option<Reading> {
        None
    }
}

impl TunerBackend for Air {
    fn kind(&self) -> &'static str {
        "air"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, tune: &Tune, _pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        let data = if tune.freq_khz == 10_847_000 {
            CAPTURE.to_vec()
        } else {
            Vec::new()
        };
        Ok(Box::new(Feed { data, at: 0 }))
    }
    fn stream_url(&self, _tune: &Tune, _pids: &[u16]) -> String {
        String::new()
    }
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap_or(0)
}

fn threads() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("Threads:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0)
}

fn thread_ticks() -> u64 {
    let s = std::fs::read_to_string("/proc/thread-self/stat").unwrap_or_default();
    let after = s.rsplit(')').next().unwrap_or("");
    let f: Vec<&str> = after.split_whitespace().collect();
    let u: u64 = f.get(11).and_then(|v| v.parse().ok()).unwrap_or(0);
    let k: u64 = f.get(12).and_then(|v| v.parse().ok()).unwrap_or(0);
    u + k
}

#[test]
#[ignore]
fn live_screen_with_the_guide_worker_keeps_memory_flat_and_idles_quietly() {
    let secs: u64 = std::env::var("TVBENCH_SOAK_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(180);
    let dir = std::env::temp_dir().join(format!("tvb-soak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir.clone()));
    let mut services = Vec::new();
    for i in 0..60u16 {
        services.push(Service {
            key: format!("s{i}"),
            name: format!("Channel {i}"),
            number: i as u32 + 1,
            kind: Kind::Tv,
            scrambled: false,
            service_id: 6000 + i,
            tune: Some(Tune::satellite(
                10_847_000 + (i as u32 % 3) * 100_000,
                Polarisation::Vertical,
                23_000,
                true,
            )),
            pids: vec![],
            url: None,
            provider: String::new(),
            bouquets: Vec::new(),
            lcn: None,
            hd: false,
        });
    }
    ChannelBook {
        services,
        ..ChannelBook::default()
    }
    .save(&book::path_for("bg"))
    .unwrap();
    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "bg".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Air".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(
            Tuner::new("bg", "Air", Arc::new(Air))
                .with_paths(book::path_for("bg"), book::guide_path_for("bg"))
                .with_dwells(Duration::from_millis(300), Duration::from_millis(300)),
        ),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.persist_to(&dir);
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Live.index());
    let start = Instant::now();
    let first = rss_kb();
    println!("t=0s rss={first} kB threads={}", threads());
    let mut next_print = 5u64;
    let mut idle_from: Option<(Instant, u64, u64)> = None;
    let mut frames = 0u64;
    while start.elapsed() < Duration::from_secs(secs) {
        a.step(0.25);
        frames += 1;
        std::thread::sleep(Duration::from_millis(250));
        let t = start.elapsed().as_secs();
        if t >= next_print {
            println!(
                "t={t}s rss={} kB threads={} steps_started={}",
                rss_kb(),
                threads(),
                a.guide.steps_started
            );
            next_print += 5;
        }
        if idle_from.is_none() && t >= 20 {
            idle_from = Some((Instant::now(), thread_ticks(), frames));
        }
    }
    let (at, ticks0, frames0) = idle_from.unwrap();
    let wall = at.elapsed().as_secs_f64();
    let ticks = thread_ticks() - ticks0;
    println!(
        "main thread cpu over {wall:.0}s idle: {:.2}% ({} frames stepped, {:.1} per second)",
        ticks as f64 / 100.0 / wall * 100.0,
        frames - frames0,
        (frames - frames0) as f64 / wall
    );
    println!("rss before {first} kB after {} kB", rss_kb());
    let _ = std::fs::remove_dir_all(dir);
}
