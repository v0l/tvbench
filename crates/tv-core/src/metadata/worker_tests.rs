use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use tv_store::work::{PRIORITY_SWEEP, PRIORITY_VISIBLE, WorkState};
use tv_store::{ConfigStore, LibraryStore};

use super::enricher::*;
use super::programme::ProgrammeQuery;
use super::service::*;
use super::worker::*;
use crate::media::{ImageKind, MediaId, MediaItem, MediaKind};

struct Fake {
    catalogue: Vec<Candidate>,
    calls: Mutex<Vec<String>>,
    script: Mutex<VecDeque<MetadataError>>,
}

impl Fake {
    fn new(rows: &[(&str, &str, Option<u16>)]) -> Arc<Fake> {
        Arc::new(Fake {
            catalogue: rows
                .iter()
                .map(|(i, t, y)| Candidate {
                    service: TMDB.into(),
                    id: (*i).into(),
                    kind: SearchKind::Movie,
                    title: (*t).into(),
                    year: *y,
                    overview: None,
                    poster_url: None,
                })
                .collect(),
            calls: Mutex::new(Vec::new()),
            script: Mutex::new(VecDeque::new()),
        })
    }

    fn fail_next(&self, e: MetadataError) {
        self.script.lock().unwrap().push_back(e);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn enter(&self, what: String) -> MetadataResult<()> {
        self.calls.lock().unwrap().push(what);
        match self.script.lock().unwrap().pop_front() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

impl MetadataService for Fake {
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
        self.enter(format!("search {title} {year:?}"))?;
        Ok(self.catalogue.clone())
    }
    fn fetch(&self, _: SearchKind, id: &str) -> MetadataResult<Metadata> {
        self.enter(format!("fetch {id}"))?;
        let c = self
            .catalogue
            .iter()
            .find(|c| c.id == id)
            .ok_or(MetadataError::NotFound)?;
        Ok(Metadata {
            service: TMDB.into(),
            id: id.into(),
            title: c.title.clone(),
            year: c.year,
            overview: Some(format!("About {}", c.title)),
            poster_url: Some(format!("http://img/{id}.jpg")),
            backdrop_url: Some(format!("http://img/{id}b.jpg")),
            ..Metadata::default()
        })
    }
    fn episode(&self, _: &str, _: u32, _: u32) -> MetadataResult<EpisodeMeta> {
        Ok(EpisodeMeta::default())
    }
    fn image(&self, url: &str, _: ImageKind) -> MetadataResult<Vec<u8>> {
        self.enter(format!("image {url}"))?;
        Ok(vec![1, 2, 3])
    }
    fn test(&self) -> MetadataResult<String> {
        Ok("ok".into())
    }
}

struct Switches {
    playing: AtomicBool,
    network: AtomicBool,
    metered: AtomicBool,
    battery: AtomicBool,
}

impl Conditions for Switches {
    fn playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }
    fn network_up(&self) -> bool {
        self.network.load(Ordering::SeqCst)
    }
    fn metered(&self) -> bool {
        self.metered.load(Ordering::SeqCst)
    }
    fn on_battery(&self) -> bool {
        self.battery.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct Images(Mutex<Vec<String>>);

impl ImageSink for Images {
    fn has(&self, url: &str, _: ImageKind) -> bool {
        self.0.lock().unwrap().iter().any(|u| u == url)
    }
    fn store(&self, url: &str, _: ImageKind, _: &[u8]) -> Result<(), String> {
        self.0.lock().unwrap().push(url.into());
        Ok(())
    }
}

struct Rig {
    worker: Worker,
    enricher: Enricher,
    fake: Arc<Fake>,
    switches: Arc<Switches>,
    images: Arc<Images>,
    now: Arc<AtomicI64>,
    dir: tempfile::TempDir,
}

fn rig(rows: &[(&str, &str, Option<u16>)]) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    build(dir, rows)
}

fn build(dir: tempfile::TempDir, rows: &[(&str, &str, Option<u16>)]) -> Rig {
    let config = ConfigStore::open(dir.path()).unwrap();
    let library = LibraryStore::open(dir.path()).unwrap();
    let fake = Fake::new(rows);
    let f = fake.clone();
    let services: Services =
        Arc::new(move |id| (id == TMDB).then(|| f.clone() as Arc<dyn MetadataService>));
    let now = Arc::new(AtomicI64::new(10 * DAY_SECS));
    let n = now.clone();
    let clock: Clock = Arc::new(move || n.load(Ordering::SeqCst));
    let enricher = Enricher::new(config, library, services, clock);
    set_mode(enricher.config(), "folder", Mode::Tmdb).unwrap();
    let switches = Arc::new(Switches {
        playing: AtomicBool::new(false),
        network: AtomicBool::new(true),
        metered: AtomicBool::new(false),
        battery: AtomicBool::new(false),
    });
    let images = Arc::new(Images::default());
    let worker = Worker::new(&enricher, switches.clone(), images.clone());
    Rig {
        worker,
        enricher,
        fake,
        switches,
        images,
        now,
        dir,
    }
}

fn queue(r: &Rig, title: &str) -> String {
    let id = MediaId::new("folder", title);
    let item = MediaItem::new(id.clone(), MediaKind::Movie, title);
    r.enricher
        .library()
        .work_push(
            "folder",
            &id.to_string(),
            "item",
            queue_priority(),
            &serde_json::to_string(&Subject::of(&item, None)).unwrap(),
            r.now.load(Ordering::SeqCst),
        )
        .unwrap();
    id.to_string()
}

fn state(r: &Rig, key: &str) -> WorkState {
    r.enricher.library().work_get("folder", key).unwrap().state
}

#[test]
fn a_queued_item_is_filled_and_its_images_are_stored() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    assert_eq!(r.worker.tick(), Tick::Worked);
    assert_eq!(state(&r, &key), WorkState::Done);
    let row = r.enricher.library().work_get("folder", &key).unwrap();
    assert_eq!(row.detail, "tmdb:1");
    assert_eq!(r.images.0.lock().unwrap().len(), 2);
    assert!(matches!(r.worker.tick(), Tick::Idle { .. }));
}

#[test]
fn nothing_is_requested_while_every_source_is_off() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    set_mode(r.enricher.config(), "folder", Mode::Off).unwrap();
    for _ in 0..5 {
        assert!(matches!(r.worker.tick(), Tick::Idle { .. }));
    }
    assert!(r.fake.calls().is_empty());
    assert_eq!(state(&r, &key), WorkState::Pending);
}

#[test]
fn the_exact_requests_carry_only_title_and_year() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    queue(&r, "Evening Orchestra (2023)");
    r.worker.tick();
    let calls = r.fake.calls();
    assert_eq!(calls[0], "search Evening Orchestra Some(2023)");
    assert_eq!(calls[1], "fetch 1");
    assert!(calls[2].starts_with("image http://img/"));
    assert!(calls.iter().all(|c| !c.contains("folder")));
}

#[test]
fn a_429_with_retry_after_holds_the_service_for_that_long() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    r.fake.fail_next(MetadataError::RateLimited {
        retry_after_secs: Some(120),
    });
    r.worker.tick();
    let row = r.enricher.library().work_get("folder", &key).unwrap();
    assert_eq!(row.state, WorkState::Pending);
    assert_eq!(row.next_try_at, 10 * DAY_SECS + 120);
    let before = r.fake.calls().len();
    assert!(matches!(r.worker.tick(), Tick::Idle { .. }));
    assert_eq!(r.fake.calls().len(), before, "no request during the hold");
    r.now.fetch_add(121, Ordering::SeqCst);
    assert_eq!(r.worker.tick(), Tick::Worked);
    assert_eq!(state(&r, &key), WorkState::Done);
}

#[test]
fn a_5xx_backs_off_exponentially_with_jitter_then_fails() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    let mut waits = Vec::new();
    for _ in 0..MAX_ATTEMPTS {
        r.fake.fail_next(MetadataError::ServerError(503));
        let at = r.now.load(Ordering::SeqCst);
        assert_eq!(r.worker.tick(), Tick::Worked);
        let row = r.enricher.library().work_get("folder", &key).unwrap();
        waits.push(row.next_try_at - at);
        r.now.store(row.next_try_at, Ordering::SeqCst);
    }
    assert_eq!(state(&r, &key), WorkState::Failed);
    assert!(waits[1] > waits[0] && waits[2] > waits[1], "{waits:?}");
    assert!(waits[0] >= BACKOFF_BASE_SECS * 3 / 4 && waits[0] <= BACKOFF_BASE_SECS * 5 / 4);
    assert_ne!(backoff_secs("a", 3), backoff_secs("b", 3));
}

#[test]
fn network_down_parks_the_queue_without_burning_attempts_and_resumes() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    r.switches.network.store(false, Ordering::SeqCst);
    assert_eq!(r.worker.tick(), Tick::Gated(Gate::NetworkDown));
    assert!(r.fake.calls().is_empty());
    r.switches.network.store(true, Ordering::SeqCst);
    r.fake.fail_next(MetadataError::Offline);
    assert_eq!(r.worker.tick(), Tick::Worked);
    let row = r.enricher.library().work_get("folder", &key).unwrap();
    assert_eq!((row.state, row.attempts), (WorkState::Pending, 0));
    assert_eq!(r.worker.tick(), Tick::Gated(Gate::NetworkDown));
    r.now.fetch_add(NETWORK_RETRY_SECS + 1, Ordering::SeqCst);
    assert_eq!(r.worker.tick(), Tick::Worked);
    assert_eq!(state(&r, &key), WorkState::Done);
}

#[test]
fn an_exhausted_daily_budget_stops_requests_until_tomorrow() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    r.enricher
        .config()
        .set_setting(
            &tv_store::settings::METADATA_BUDGET,
            &std::collections::BTreeMap::from([(TMDB.to_string(), 1u32)]),
        )
        .unwrap();
    let key = queue(&r, "Evening Orchestra (2023)");
    r.worker.tick();
    assert_eq!(r.fake.calls().len(), 1, "the one allowed request");
    assert_eq!(state(&r, &key), WorkState::Pending);
    assert_eq!(r.worker.tick(), Tick::Gated(Gate::Budget));
    assert_eq!(r.fake.calls().len(), 1);
    assert_eq!(r.worker.status().used_today[TMDB], 1);
    r.now.fetch_add(DAY_SECS, Ordering::SeqCst);
    r.worker.tick();
    assert!(r.fake.calls().len() > 1);
}

#[test]
fn a_low_confidence_match_is_skipped_with_its_candidates_stored() {
    let mut r = rig(&[("9", "The Evening Star", Some(1996))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    r.worker.tick();
    let row = r.enricher.library().work_get("folder", &key).unwrap();
    assert_eq!(row.state, WorkState::Skipped);
    assert_eq!(row.last_error, LOW_CONFIDENCE);
    assert!(row.detail.contains("The Evening Star"), "{}", row.detail);
}

#[test]
fn a_stored_choice_wins_and_is_never_overwritten() {
    let mut r = rig(&[
        ("1", "Evening Orchestra", Some(2023)),
        ("2", "Other Film", Some(2000)),
    ]);
    let key = queue(&r, "Evening Orchestra (2023)");
    r.enricher
        .choose(
            &key,
            &Choice {
                service: TMDB.into(),
                kind: SearchKind::Movie,
                id: "2".into(),
            },
        )
        .unwrap();
    r.worker.tick();
    assert_eq!(
        r.enricher
            .library()
            .work_get("folder", &key)
            .unwrap()
            .detail,
        "tmdb:2"
    );
    assert!(r.fake.calls().iter().all(|c| !c.starts_with("search")));
    assert_eq!(r.enricher.choice(&key).unwrap().unwrap().id, "2");
}

#[test]
fn a_sidecar_field_is_never_replaced_by_the_service() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let mut item = MediaItem::new(
        MediaId::new("folder", "a"),
        MediaKind::Movie,
        "Evening Orchestra (2023)",
    );
    item.overview = Some("Mine".into());
    r.enricher.enrich("folder", &mut item, None, true);
    assert_eq!(item.overview.as_deref(), Some("Mine"));
}

#[test]
fn playing_video_holds_the_worker_unless_the_setting_allows_it() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    queue(&r, "Evening Orchestra (2023)");
    r.switches.playing.store(true, Ordering::SeqCst);
    assert_eq!(r.worker.tick(), Tick::Gated(Gate::Playing));
    assert!(r.fake.calls().is_empty());
    r.enricher
        .config()
        .set_setting(&tv_store::settings::METADATA_WHILE_PLAYING, &true)
        .unwrap();
    assert_eq!(r.worker.tick(), Tick::Worked);
}

#[test]
fn the_worker_waits_on_a_metered_connection_or_on_battery_and_resumes_after() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    queue(&r, "Evening Orchestra (2023)");
    r.switches.metered.store(true, Ordering::SeqCst);
    assert_eq!(r.worker.tick(), Tick::Gated(Gate::Metered));
    r.switches.metered.store(false, Ordering::SeqCst);
    r.switches.battery.store(true, Ordering::SeqCst);
    assert_eq!(r.worker.tick(), Tick::Gated(Gate::Battery));
    assert!(r.fake.calls().is_empty());
    r.switches.battery.store(false, Ordering::SeqCst);
    assert_eq!(r.worker.tick(), Tick::Worked);
}

#[test]
fn pause_stops_requests_and_resume_continues() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    queue(&r, "Evening Orchestra (2023)");
    r.worker.set_paused(true);
    assert_eq!(r.worker.tick(), Tick::Gated(Gate::Paused));
    assert!(r.fake.calls().is_empty());
    r.worker.set_paused(false);
    assert_eq!(r.worker.tick(), Tick::Worked);
}

#[test]
fn rows_come_out_visible_first_then_browsed_then_sweep_then_oldest() {
    let r = rig(&[]);
    let lib = r.enricher.library();
    lib.work_push("folder", "folder:s1", "item", PRIORITY_SWEEP, "{}", 1)
        .unwrap();
    lib.work_push(
        "folder",
        "folder:b1",
        "item",
        tv_store::work::PRIORITY_BROWSED,
        "{}",
        2,
    )
    .unwrap();
    lib.work_push("folder", "folder:s2", "item", PRIORITY_SWEEP, "{}", 3)
        .unwrap();
    lib.work_push("folder", "folder:v1", "item", PRIORITY_VISIBLE, "{}", 4)
        .unwrap();
    lib.work_boost("folder", &["folder:s2".to_string()], PRIORITY_VISIBLE)
        .unwrap();
    let src = vec!["folder".to_string()];
    let order: Vec<String> = (0..4)
        .map(|_| lib.work_lease(&src, 1000, 60).unwrap().unwrap().key)
        .collect();
    assert_eq!(order, ["folder:s2", "folder:v1", "folder:b1", "folder:s1"]);
}

#[test]
fn queue_state_machine_every_transition() {
    let r = rig(&[]);
    let lib = r.enricher.library();
    let src = vec!["folder".to_string()];
    let step = |key: &str| lib.work_get("folder", key).unwrap();

    lib.work_push("folder", "k", "item", 50, "{}", 100).unwrap();
    assert_eq!(step("k").state, WorkState::Pending);

    let row = lib.work_lease(&src, 100, 60).unwrap().unwrap();
    assert_eq!(
        (step("k").state, step("k").attempts),
        (WorkState::Leased, 1)
    );

    lib.work_retry(row.id, "boom", 500, 101).unwrap();
    assert_eq!(
        (step("k").state, step("k").next_try_at),
        (WorkState::Pending, 500)
    );
    assert!(lib.work_lease(&src, 499, 60).unwrap().is_none());

    let row = lib.work_lease(&src, 500, 60).unwrap().unwrap();
    lib.work_park(row.id, 600, 501).unwrap();
    assert_eq!(
        (step("k").state, step("k").attempts),
        (WorkState::Pending, 1)
    );

    let row = lib.work_lease(&src, 600, 60).unwrap().unwrap();
    lib.work_fail(row.id, "dead", 601).unwrap();
    assert_eq!(step("k").state, WorkState::Failed);
    assert!(lib.work_lease(&src, 10_000, 60).unwrap().is_none());

    assert_eq!(lib.work_retry_failed(700).unwrap(), 1);
    assert_eq!(
        (step("k").state, step("k").attempts),
        (WorkState::Pending, 0)
    );

    let row = lib.work_lease(&src, 700, 60).unwrap().unwrap();
    lib.work_skip(row.id, LOW_CONFIDENCE, "[]", 701).unwrap();
    assert_eq!(step("k").state, WorkState::Skipped);

    lib.work_push("folder", "d", "item", 50, "{}", 800).unwrap();
    let row = lib.work_lease(&src, 800, 60).unwrap().unwrap();
    assert_eq!(row.key, "d");
    lib.work_done(row.id, "tmdb:1", 801).unwrap();
    assert_eq!(step("d").state, WorkState::Done);
    assert!(!lib.work_push("folder", "d", "item", 50, "{}", 900).unwrap());
    assert_eq!(step("d").state, WorkState::Done);
}

#[test]
fn a_lease_expires_so_a_crashed_row_is_picked_up_again() {
    let r = rig(&[]);
    let lib = r.enricher.library();
    let src = vec!["folder".to_string()];
    lib.work_push("folder", "k", "item", 50, "{}", 100).unwrap();
    lib.work_lease(&src, 100, LEASE_SECS).unwrap().unwrap();
    assert!(
        lib.work_lease(&src, 100 + LEASE_SECS - 1, LEASE_SECS)
            .unwrap()
            .is_none()
    );
    let again = lib
        .work_lease(&src, 100 + LEASE_SECS, LEASE_SECS)
        .unwrap()
        .unwrap();
    assert_eq!(again.key, "k");
    assert_eq!(again.attempts, 2);
    assert_eq!(lib.work_counts().total(), 1);
}

#[test]
fn a_crash_mid_row_retries_it_after_a_restart_without_a_duplicate() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    let src = vec!["folder".to_string()];
    r.enricher
        .library()
        .work_lease(&src, r.now.load(Ordering::SeqCst), LEASE_SECS)
        .unwrap()
        .unwrap();
    assert_eq!(
        r.worker.tick(),
        Tick::Idle {
            next_due: Some(10 * DAY_SECS + LEASE_SECS)
        }
    );
    let dir = r.dir;
    let now = r.now.load(Ordering::SeqCst);
    drop(r.worker);
    drop(r.enricher);
    let mut again = build(dir, &[("1", "Evening Orchestra", Some(2023))]);
    again.now.store(now + LEASE_SECS + 1, Ordering::SeqCst);
    assert_eq!(again.worker.tick(), Tick::Worked);
    assert_eq!(state(&again, &key), WorkState::Done);
    assert_eq!(again.enricher.library().work_counts().total(), 1);
}

#[test]
fn a_restart_resumes_pending_rows() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let key = queue(&r, "Evening Orchestra (2023)");
    let dir = r.dir;
    drop(r.worker);
    drop(r.enricher);
    let mut again = build(dir, &[("1", "Evening Orchestra", Some(2023))]);
    assert_eq!(state(&again, &key), WorkState::Pending);
    assert_eq!(again.worker.tick(), Tick::Worked);
    assert_eq!(state(&again, &key), WorkState::Done);
}

#[test]
fn a_programme_is_matched_once_per_title_so_a_zap_does_not_call_again() {
    let mut r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let q = ProgrammeQuery {
        title: "Evening Orchestra (2023)".into(),
        genre: "Movie".into(),
        ..ProgrammeQuery::default()
    };
    assert!(r.enricher.queue_programme("folder", &q, 50));
    assert!(!r.enricher.queue_programme("folder", &q, 50));
    r.worker.tick();
    let sent = r.fake.calls().len();
    assert!(sent >= 2);
    assert!(!r.enricher.queue_programme("folder", &q, 50));
    assert!(matches!(r.worker.tick(), Tick::Idle { .. }));
    assert_eq!(r.fake.calls().len(), sent);
}

#[test]
fn a_programme_with_no_series_or_movie_hint_is_not_queued() {
    let r = rig(&[]);
    let q = ProgrammeQuery {
        title: "Evening News".into(),
        ..ProgrammeQuery::default()
    };
    assert!(!r.enricher.queue_programme("folder", &q, 50));
}

#[test]
fn a_logo_is_fetched_by_channel_key_and_only_when_a_source_is_on() {
    struct Set;
    impl LogoSet for Set {
        fn url(&self, key: &str) -> Option<String> {
            (key == "bbcone").then(|| "http://logos/bbcone.png".to_string())
        }
    }
    let mut r = rig(&[]);
    let enricher = r.enricher.clone();
    r.worker =
        Worker::new(&enricher, r.switches.clone(), r.images.clone()).with_logos(Arc::new(Set));
    assert!(enricher.queue_logo("folder", "bbcone"));
    assert!(enricher.queue_logo("folder", "unknown"));
    r.worker.tick();
    r.worker.tick();
    assert_eq!(
        r.images.0.lock().unwrap().as_slice(),
        ["http://logos/bbcone.png"]
    );
    assert_eq!(state(&r, "logo:unknown"), WorkState::Skipped);
    set_mode(enricher.config(), "folder", Mode::Off).unwrap();
    assert!(!enricher.queue_logo("folder", "other"));
}
