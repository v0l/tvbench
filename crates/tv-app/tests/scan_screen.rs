use std::sync::Arc;
use std::time::Duration;

use glasswork_core::focus::Key;
use glasswork_render::Gpu;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::scenes::violations;
use tv_app::stage::Stage;
use tv_app::view_scan::ScanJob;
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
static SIGNAL_CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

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
        let n = SIGNAL_CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some(Reading {
            locked: true,
            strength: 60 + (n % 30) as u8,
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
        std::thread::sleep(Duration::from_millis(300));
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

fn wait_until(a: &mut App, what: &str, mut f: impl FnMut() -> bool) {
    tv_wait::until(what, || {
        a.step(1.0 / 60.0);
        f()
    });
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
    tv_wait::until("two service rows", || {
        a.step(1.0 / 60.0);
        a.panel_rows().len() >= 2
    });
    let rows = a.panel_rows();
    assert!(rows.len() >= 2, "{rows:?}");
    assert!(rows[0].detail.contains("new service"), "{rows:?}");
    assert!(rows[0].detail.contains("quality 73%"), "{rows:?}");
    assert!(
        rows[0].title.contains("H") && rows[0].title.contains("22000"),
        "{rows:?}"
    );
    assert!(rows[0].detail.starts_with("locked"), "{rows:?}");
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
            provider: String::new(),
            bouquets: Vec::new(),
            lcn: None,
            hd: false,
        }],
        progress: book::Progress {
            plan: "plan".into(),
            done: vec![(10_714_000, "1 new services".into())],
            queued: plan().into_iter().skip(1).collect(),
            complete: false,
        },
        tot_offset_minutes: None,
        favourites: Vec::new(),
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
            provider: String::new(),
            bouquets: Vec::new(),
            lcn: None,
            hd: false,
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
            provider: String::new(),
            bouquets: Vec::new(),
            lcn: None,
            hd: false,
        }],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    a.open_channels();
    for _ in 0..300 {
        a.step(1.0 / 60.0);
        if a.live_view().is_some_and(|v| v.model.count() > 0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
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
fn the_current_block_shows_the_live_signal_and_services_appear_while_scanning() {
    let mut a = app_with("live", Arc::new(SlowSky));
    a.open_scan_with(job(Arc::new(SlowSky)));
    a.press(Key::Select);
    let mut saw_reading = false;
    let mut grew_while_running = false;
    wait_until(&mut a, "a live reading and a service", || {
        let v = scan_view();
        if let Some(c) = &v.board.current
            && c.reading.is_some_and(|r| r.locked && r.strength >= 60)
        {
            saw_reading = true;
        }
        if v.running && !v.board.found.is_empty() && v.board.current.is_some() {
            grew_while_running = true;
        }
        saw_reading && grew_while_running
    });
    let v = scan_view();
    let cur = v.board.rows.last().or(None);
    assert!(cur.is_none_or(|r| r.took_ms > 0), "{cur:?}");
    cancel_scan();
    wait_until(&mut a, "stop", || !scan_view().running);
}

#[test]
fn scan_screen_still_when_asked() {
    let Ok(dir) = std::env::var("TVBENCH_STILLS_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut a = app_with("still", Arc::new(SlowSky));
    a.open_scan_with(job(Arc::new(SlowSky)));
    a.press(Key::Select);
    wait_until(&mut a, "services", || scan_view().board.found.len() >= 6);
    cancel_scan();
    wait_until(&mut a, "stop", || !scan_view().running);
    a.press(Key::Right);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1280.0_f32, 720.0_f32), (390.0, 844.0)] {
        for _ in 0..30 {
            a.step(1.0 / 60.0);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        glasswork_render::image_out::write_png(
            &dir.join(format!("scan_{w}x{h}.png")),
            fw,
            fh,
            &rgba,
        )
        .unwrap();
    }
}

#[derive(Default)]
struct HeldSky {
    tables: std::sync::atomic::AtomicUsize,
    released: std::sync::atomic::AtomicBool,
}

impl TunerBackend for HeldSky {
    fn kind(&self) -> &'static str {
        SlowSky.kind()
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        SlowSky.describe()
    }
    fn open(&self, tune: &Tune, pids: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        use std::sync::atomic::Ordering::SeqCst;
        if pids.contains(&PID_SDT) && self.tables.fetch_add(1, SeqCst) >= 3 {
            tv_wait::until("the held scan to be released", || {
                self.released.load(SeqCst)
            });
        }
        SlowSky.open(tune, pids)
    }
    fn stream_url(&self, tune: &Tune, pids: &[u16]) -> String {
        SlowSky.stream_url(tune, pids)
    }
}

#[test]
fn journey_move_to_the_services_select_one_and_back_keeps_them() {
    let mut a = app_with("services", Arc::new(SlowSky));
    let sky = Arc::new(HeldSky::default());
    a.open_scan_with(job(sky.clone()));
    a.press(Key::Select);
    wait_until(&mut a, "services", || scan_view().board.found.len() >= 3);
    a.press(Key::Right);
    a.press(Key::Down);
    a.press(Key::Select);
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    for _ in 0..3 {
        a.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(&mut st, 1280.0, 720.0);
    }
    let p = a.paint(&mut st, 1280.0, 720.0);
    let boxes = st.r.measured_text_boxes(&p);
    assert!(
        boxes
            .iter()
            .any(|b| b.0.contains("service id") && b.0.contains("pids")),
        "no detail line: {:?}",
        boxes.iter().map(|b| b.0.clone()).collect::<Vec<_>>()
    );
    assert!(scan_view().running);
    a.press(Key::Back);
    assert!(a.panel_open());
    sky.released
        .store(true, std::sync::atomic::Ordering::SeqCst);
    wait_until(&mut a, "the scan to stop", || !scan_view().running);
    let stored = ChannelBook::load(&book::path_for("sat"));
    assert!(stored.services.len() >= 3, "{}", stored.services.len());
    assert!(scan_view().board.found.len() >= 3);
}

#[test]
fn scan_screens_fit_and_write_stills() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").ok();
    let mut failures = Vec::new();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
    ] {
        let mut a = app_with(&format!("still{w}"), Arc::new(SlowSky));
        a.open_scan_with(job(Arc::new(SlowSky)));
        a.press(Key::Select);
        wait_until(&mut a, "progress", || scan_view().done >= 3);
        let mut seen = None;
        tv_wait::until("a tuning line or the end of the scan", || {
            a.settle(0.1);
            st.begin_frame(1.0 / 60.0);
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let tuning = boxes.iter().any(|b| b.0.starts_with("Tuning "));
            seen = Some((p, boxes));
            tuning || !scan_view().running
        });
        let (p, boxes) = seen.unwrap();
        for v in violations(&boxes, w, h, 0.0) {
            failures.push(format!("scan {w}x{h}: {v}"));
        }
        if !boxes.iter().any(|b| b.0.starts_with("Transponder ")) {
            failures.push(format!("scan {w}x{h}: no progress line drawn"));
        }
        if scan_view().running && !boxes.iter().any(|b| b.0.starts_with("Tuning ")) {
            failures.push(format!("scan {w}x{h}: no current block drawn"));
        }
        if !boxes.iter().any(|b| b.0.contains(" elapsed ")) {
            failures.push(format!("scan {w}x{h}: no footer drawn"));
        }
        if let Some(dir) = &shots {
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(dir).join(format!("scan_{w}x{h}.png"));
            glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
        cancel_scan();
        wait_until(&mut a, "stop", || !scan_view().running);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_scan_that_cannot_save_shows_the_store_cause_on_two_lines_and_fits() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").ok();
    let mut failures = Vec::new();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let mut a = app_with(&format!("store{w}"), Arc::new(SlowSky));
        let dir = book::dir();
        std::fs::write(dir.join(tv_store::library::FILE), b"not a database").unwrap();
        tv_core::store::forget_cached(&dir);
        a.open_scan_with(job(Arc::new(SlowSky)));
        a.press(Key::Select);
        wait_until(&mut a, "the scan to fail", || {
            let v = scan_view();
            !v.running && v.error.is_some()
        });
        let v = scan_view();
        assert_eq!(
            v.error.as_deref(),
            Some("The channel list could not be saved on this box")
        );
        let detail = v.error_detail.clone().unwrap();
        assert!(detail.contains("not a database"), "{detail}");
        let mut seen = None;
        tv_wait::until("the store failure on screen", || {
            a.settle(0.1);
            st.begin_frame(1.0 / 60.0);
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let shown = boxes
                .iter()
                .any(|b| b.0 == "The channel list could not be saved on this box");
            seen = Some((p, boxes));
            shown
        });
        let (p, boxes) = seen.unwrap();
        let texts: Vec<String> = boxes.iter().map(|b| b.0.clone()).collect();
        if !texts
            .iter()
            .any(|t| t == "The channel list could not be saved on this box")
        {
            failures.push(format!("{w}x{h}: no plain reason in {texts:?}"));
        }
        if !texts.iter().any(|t| t == &detail) {
            failures.push(format!("{w}x{h}: no technical line in {texts:?}"));
        }
        if texts.iter().any(|t| t.contains("refused")) {
            failures.push(format!("{w}x{h}: still blames the tuner: {texts:?}"));
        }
        for v in violations(&boxes, w, h, 0.0) {
            failures.push(format!("store {w}x{h}: {v}"));
        }
        if let Some(dir) = &shots {
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(dir).join(format!("scan_store_{w}x{h}.png"));
            glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
        let _ = std::fs::remove_file(dir.join(tv_store::library::FILE));
        tv_core::store::forget_cached(&dir);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn shot(st: &mut Stage, a: &mut App, w: f32, h: f32, name: &str) -> Vec<String> {
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    let texts =
        st.r.measured_text_boxes(&p)
            .into_iter()
            .map(|b| b.0)
            .collect::<Vec<String>>();
    if let (Ok(dir), false) = (std::env::var("TVBENCH_SHOTS"), name == "frame") {
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("scan_phase_{name}_{w}x{h}.png"));
        glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
    texts
}

#[test]
fn the_scan_screen_names_the_phase_and_never_says_not_tuning_once_started() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let mut a = app_with("phase", Arc::new(SlowSky));
    a.open_scan_with(job(Arc::new(SlowSky)));
    let sizes = [(1280.0, 720.0), (390.0, 844.0)];
    let mut said = Vec::new();
    let mut moment = |st: &mut Stage, a: &mut App, name: &str| {
        let mut all = Vec::new();
        for (w, h) in sizes.into_iter().take(if name == "frame" { 1 } else { 2 }) {
            all.extend(shot(st, a, w, h, name));
        }
        if all.iter().any(|t| t == "Not tuning") {
            said.push(format!(
                "{name}: running {}, done {}",
                scan_view().running,
                scan_view().done
            ));
        }
        all
    };
    assert!(
        moment(&mut st, &mut a, "ready")
            .iter()
            .any(|t| t == "Ready to tune")
    );
    a.press(Key::Select);
    a.step(1.0 / 60.0);
    moment(&mut st, &mut a, "starting");
    let mut tuned = false;
    let mut between = false;
    loop {
        let before = scan_view().done;
        a.step(1.0 / 60.0);
        let v = scan_view();
        if !tuned && v.board.current.is_some() {
            tuned = true;
            moment(&mut st, &mut a, "tuning");
        } else if !between && v.done >= 1 && before == 0 {
            between = true;
            moment(&mut st, &mut a, "between");
        } else {
            moment(&mut st, &mut a, "frame");
        }
        if !v.running {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    a.step(1.0 / 60.0);
    let end = moment(&mut st, &mut a, "finished");
    assert!(
        said.is_empty(),
        "Not tuning was painted after Select: {said:?}"
    );
    assert!(
        end.iter().any(|t| t.starts_with("Finished")),
        "a finished scan should say so: {end:?}"
    );
}

#[test]
#[ignore]
fn real_minisatip_scan_stills_every_two_seconds() {
    let Ok(address) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let dir = std::env::var("TVBENCH_SHOTS").unwrap_or_else(|_| "/tmp".into());
    let satip = tv_providers::tuner::satip::SatIp::from_address(&address).unwrap();
    let table: Vec<Tune> = tv_providers::tuner::plan::transponders("astra-28.2e")
        .unwrap()
        .into_iter()
        .skip(
            std::env::var("TVBENCH_SCAN_SKIP")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
        )
        .take(6)
        .collect();
    let backend: Arc<dyn TunerBackend> = Arc::new(satip);
    let mut a = app_with("real", backend.clone());
    a.open_scan_with(ScanJob {
        id: "sat".into(),
        plan: "astra-28.2e".into(),
        backend,
        table,
        timing: Collect {
            lock_wait: Duration::from_secs(4),
            table_wait: Duration::from_secs(10),
        },
    });
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    a.press(Key::Select);
    let mut n = 0;
    let mut last = std::time::Instant::now() - Duration::from_secs(2);
    loop {
        a.step(1.0 / 60.0);
        if last.elapsed() >= Duration::from_secs(2) {
            last = std::time::Instant::now();
            st.begin_frame(1.0 / 60.0);
            let p = a.paint(&mut st, 1280.0, 720.0);
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(&dir).join(format!("real_{n:03}.png"));
            glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
            n += 1;
        }
        let v = scan_view();
        if v.running && v.done >= 6 {
            cancel_scan();
        }
        if !v.running && v.done >= 6 {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    println!("{n} stills, {:?}", scan_view().board.rows);
}
