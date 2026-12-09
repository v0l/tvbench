use std::sync::Arc;
use std::time::Duration;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::scenes::violations;
use tv_app::stage::Stage;
use tv_app::view_scan::ScanJob;
use tv_core::focus::Key;
use tv_core::media::MediaId;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, Kind, Service};
use tv_providers::tuner::connector::{cancel_scan, scan_view};
use tv_providers::tuner::mpegts::build::*;
use tv_providers::tuner::mpegts::{PID_NIT, PID_PAT, PID_SDT, Polarisation};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::scan::Collect;
use tv_providers::tuner::status::{FrontendStatus, NO_FREE_FRONTEND};
use tv_providers::tuner::{
    FrontendCaps, Reading, System, TsStream, Tune, TunerBackend, TunerError,
};

static TUNED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

struct SlowSky;

struct Feed {
    data: Vec<u8>,
    sent: bool,
}

impl TsStream for Feed {
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>, TunerError> {
        if self.sent {
            std::thread::sleep(wait.min(Duration::from_millis(20)));
            return Err(TunerError::Timeout);
        }
        self.sent = true;
        Ok(self.data.clone())
    }
    fn signal(&self) -> Option<Reading> {
        Some(Reading {
            locked: true,
            strength: 80,
            quality: 73,
        })
    }
}

impl TunerBackend for SlowSky {
    fn kind(&self) -> &'static str {
        "slow"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, tune: &Tune, pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        std::thread::sleep(Duration::from_millis(120));
        if pids.contains(&PID_SDT) {
            TUNED.lock().unwrap().push(tune.freq_khz);
        }
        let mhz = tune.freq_khz / 1000;
        let ts = mhz as u16;
        let sid = mhz as u16;
        let mut out = Vec::new();
        let mut c = [0u8; 4];
        if pids.contains(&PID_PAT) {
            out.extend(packets(
                PID_PAT,
                &pat(ts, 16, &[(sid, 256 + sid)]),
                &mut c[0],
            ));
        }
        if pids.contains(&PID_NIT) {
            let d = satellite_descriptor(tune.freq_khz, 282, 0, false, 22_000);
            out.extend(packets(PID_NIT, &nit(1, "Sky", &[(ts, 2, d)]), &mut c[1]));
        }
        if pids.contains(&PID_SDT) {
            let svc = vec![(
                sid,
                false,
                service_descriptor(0x01, "P", &format!("Channel {mhz}")),
            )];
            out.extend(packets(PID_SDT, &sdt(ts, 2, &svc), &mut c[2]));
        }
        if pids.contains(&(256 + sid)) {
            out.extend(packets(
                256 + sid,
                &pmt(sid, 300, &[(0x1B, 300, vec![])], false),
                &mut c[3],
            ));
        }
        Ok(Box::new(Feed {
            data: out,
            sent: false,
        }))
    }
    fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
}

struct AllBusy;

impl TunerBackend for AllBusy {
    fn kind(&self) -> &'static str {
        "busy"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 2)],
        })
    }
    fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        Err(TunerError::Busy)
    }
    fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
    fn frontends(&self) -> Result<Vec<FrontendStatus>, TunerError> {
        let text = include_str!("../../tv-providers/tests/fixtures/satip/minisatip_state.json")
            .replacen("\"ad_freq\":[0,0,", "\"ad_freq\":[10714,11000,", 1)
            .replacen(
                "\"ad_pids\":[\"\",\"\",",
                "\"ad_pids\":[\"0,17\",\"0,18\",",
                1,
            );
        tv_providers::tuner::status::parse_minisatip_state(&text)
            .ok_or_else(|| TunerError::Protocol("state".into()))
    }
}

fn plan() -> Vec<Tune> {
    (0..6)
        .map(|i| {
            Tune::satellite(
                10_714_000 + i * 100_000,
                Polarisation::Horizontal,
                22_000,
                false,
            )
        })
        .collect()
}

fn app_with(name: &str, backend: Arc<dyn TunerBackend>) -> App {
    let dir = std::env::temp_dir().join(format!("tvb-scan-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "sat".into(),
            kind: "tuner".into(),
            enabled: true,
            name: Some("Dish".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(Tuner::new("sat", "Dish", backend)),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.wait_loaded();
    a
}

fn job(backend: Arc<dyn TunerBackend>) -> ScanJob {
    ScanJob {
        id: "sat".into(),
        plan: "plan".into(),
        backend,
        table: plan(),
        timing: Collect {
            lock_wait: Duration::from_millis(300),
            table_wait: Duration::from_millis(300),
        },
    }
}

fn wait_until(a: &mut App, what: &str, f: impl Fn() -> bool) {
    for _ in 0..600 {
        a.step(1.0 / 60.0);
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}: {:?}", scan_view());
}

#[test]
fn journey_start_a_scan_see_progress_cancel_and_resume() {
    let mut a = app_with("journey", Arc::new(SlowSky));
    TUNED.lock().unwrap().clear();
    a.open_scan_with(job(Arc::new(SlowSky)));
    assert!(a.panel_open());
    assert!(a.panel_rows().is_empty());
    a.press(Key::Select);
    wait_until(&mut a, "the first transponders", || scan_view().done >= 2);
    let rows = a.panel_rows();
    assert!(rows.len() >= 2, "{rows:?}");
    assert!(rows[0].detail.contains("new services"), "{rows:?}");
    assert!(rows[0].detail.contains("quality 73%"), "{rows:?}");
    assert_eq!(rows[0].meter, Some(73));
    let v = scan_view();
    assert!(v.running && v.total == 6 && v.found >= 2, "{v:?}");

    a.press(Key::Back);
    assert!(a.panel_open(), "Back while scanning only stops the scan");
    wait_until(&mut a, "the scan to stop", || !scan_view().running);
    let stopped = scan_view();
    assert!(stopped.done < 6, "{stopped:?}");
    let stored = ChannelBook::load(&book::path_for("sat"));
    assert!(!stored.progress.complete);
    assert_eq!(stored.progress.done.len() as u32, stopped.done);
    assert!(stored.services.len() as u32 >= 2);

    a.press(Key::Back);
    assert!(!a.panel_open());

    a.open_scan_with(job(Arc::new(SlowSky)));
    a.press(Key::Select);
    wait_until(&mut a, "the resumed scan to finish", || {
        let v = scan_view();
        !v.running && v.done == 6
    });
    let done = ChannelBook::load(&book::path_for("sat"));
    assert!(done.progress.complete);
    assert_eq!(done.services.len(), 6);
    let freqs: Vec<u32> = done.progress.done.iter().map(|d| d.0).collect();
    let mut sorted = freqs.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(freqs.len(), sorted.len(), "a transponder was tuned twice");
    let mut tuned = TUNED.lock().unwrap().clone();
    tuned.sort_unstable();
    let before = tuned.len();
    tuned.dedup();
    assert_eq!(
        before,
        tuned.len(),
        "resume tuned a finished transponder again: {before} tunings, {} frequencies",
        tuned.len()
    );
    assert_eq!(tuned.len(), 6);
    cancel_scan();
}

#[test]
fn the_resume_hint_names_how_far_the_last_scan_got() {
    let mut a = app_with("hint", Arc::new(SlowSky));
    ChannelBook {
        services: vec![Service {
            key: "k".into(),
            name: "One".into(),
            number: 1,
            kind: Kind::Tv,
            scrambled: false,
            service_id: 1,
            tune: None,
            pids: vec![],
            url: None,
        }],
        progress: book::Progress {
            plan: "plan".into(),
            done: vec![(10_714_000, "1 new services".into())],
            queued: plan().into_iter().skip(1).collect(),
            complete: false,
        },
        tot_offset_minutes: None,
    }
    .save(&book::path_for("sat"))
    .unwrap();
    assert_eq!(
        tv_providers::tuner::connector::resume_hint("sat", "plan").as_deref(),
        Some("1 of 6 transponders done. Scan again to carry on")
    );
    assert_eq!(
        tv_providers::tuner::connector::resume_hint("sat", "other"),
        None
    );
    a.open_scan_with(job(Arc::new(SlowSky)));
    assert!(a.panel_open());
    a.press(Key::Back);
    assert!(!a.panel_open());
}

#[test]
fn a_channel_with_every_frontend_busy_says_what_to_do() {
    let dir = std::env::temp_dir().join(format!("tvb-busy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    ChannelBook {
        services: vec![Service {
            key: "a".into(),
            name: "BBC One".into(),
            number: 1,
            kind: Kind::Tv,
            scrambled: false,
            service_id: 100,
            tune: Some(Tune::satellite(
                10_847_000,
                Polarisation::Horizontal,
                23_000,
                true,
            )),
            pids: vec![0],
            url: Some("http://10.0.0.2:8875/?src=1".into()),
        }],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    let provider = Tuner::new("sat", "Dish", Arc::new(AllBusy));
    let id = MediaId::new("sat", "a");
    let ctx = tv_core::provider::Ctx::new(1);
    let err = pollster::block_on(
        tv_core::provider::Provider::playable(&provider)
            .unwrap()
            .streams(&ctx, &id),
    )
    .unwrap_err();
    assert!(err.to_string().contains("No free tuner"), "{err}");
    assert!(err.to_string().contains("Stop the other stream"), "{err}");
    assert_eq!(err.to_string(), NO_FREE_FRONTEND);
}

#[test]
fn the_busy_channel_error_reaches_the_player_as_a_clear_message() {
    let mut a = app_with("busyui", Arc::new(AllBusy));
    ChannelBook {
        services: vec![Service {
            key: "a".into(),
            name: "BBC One".into(),
            number: 1,
            kind: Kind::Tv,
            scrambled: false,
            service_id: 100,
            tune: Some(Tune::satellite(
                10_847_000,
                Polarisation::Horizontal,
                23_000,
                true,
            )),
            pids: vec![0],
            url: Some("http://10.0.0.2:8875/?src=1".into()),
        }],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    a.open_channels();
    for _ in 0..300 {
        a.step(1.0 / 60.0);
        if !a.panel_rows().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    a.press(Key::Select);
    a.start_playback_for_scene_wait();
    for _ in 0..60 {
        a.step(1.0 / 60.0);
    }
    let shown = a.failure_text();
    assert!(shown.contains("No free tuner"), "{shown}");
    assert!(shown.contains("Stop the other stream"), "{shown}");
}

#[test]
fn scan_screens_fit_and_write_stills() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").ok();
    let mut failures = Vec::new();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut a = app_with(&format!("still{w}"), Arc::new(SlowSky));
        a.open_scan_with(job(Arc::new(SlowSky)));
        a.press(Key::Select);
        wait_until(&mut a, "progress", || scan_view().done >= 3);
        for _ in 0..4 {
            a.settle(0.1);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        let p = a.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        for v in violations(&boxes, w, h, 0.0) {
            failures.push(format!("scan {w}x{h}: {v}"));
        }
        if !boxes.iter().any(|b| b.0.starts_with("Transponder ")) {
            failures.push(format!("scan {w}x{h}: no progress line drawn"));
        }
        if let Some(dir) = &shots {
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(dir).join(format!("scan_{w}x{h}.png"));
            glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
        cancel_scan();
        wait_until(&mut a, "stop", || !scan_view().running);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
