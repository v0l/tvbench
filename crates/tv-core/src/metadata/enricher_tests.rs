use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tv_store::{ConfigStore, LibraryStore};

use super::enricher::*;
use super::service::*;
use crate::media::{ImageKind, MediaId, MediaItem, MediaKind};

struct Fake {
    id: &'static str,
    catalogue: Vec<Candidate>,
    calls: Mutex<Vec<String>>,
    down: Mutex<bool>,
    fetches: AtomicUsize,
}

impl Fake {
    fn new(id: &'static str, rows: &[(&str, &str, Option<u16>)]) -> Arc<Fake> {
        Arc::new(Fake {
            id,
            catalogue: rows
                .iter()
                .map(|(i, t, y)| Candidate {
                    service: id.into(),
                    id: (*i).into(),
                    kind: SearchKind::Movie,
                    title: (*t).into(),
                    year: *y,
                    overview: None,
                    poster_url: None,
                })
                .collect(),
            calls: Mutex::new(Vec::new()),
            down: Mutex::new(false),
            fetches: AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl MetadataService for Fake {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        service_name(self.id)
    }
    fn attribution(&self) -> &'static str {
        notice_of(self.id)
    }
    fn search(
        &self,
        _k: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("search {title} {year:?}"));
        if *self.down.lock().unwrap() {
            return Err(MetadataError::Offline);
        }
        Ok(self.catalogue.clone())
    }
    fn fetch(&self, _k: SearchKind, id: &str) -> MetadataResult<Metadata> {
        self.calls.lock().unwrap().push(format!("fetch {id}"));
        self.fetches.fetch_add(1, Ordering::SeqCst);
        if *self.down.lock().unwrap() {
            return Err(MetadataError::Offline);
        }
        let c = self
            .catalogue
            .iter()
            .find(|c| c.id == id)
            .ok_or(MetadataError::NotFound)?;
        Ok(Metadata {
            service: self.id.into(),
            id: id.into(),
            title: c.title.clone(),
            year: c.year,
            overview: Some(format!("About {}", c.title)),
            runtime_secs: Some(6000),
            rating: Some(7.5),
            genres: vec!["Drama".into()],
            cast: vec!["A Person".into()],
            poster_url: Some(format!("http://img/{id}.jpg")),
            backdrop_url: Some(format!("http://img/{id}b.jpg")),
            ..Metadata::default()
        })
    }
    fn episode(&self, show: &str, s: u32, e: u32) -> MetadataResult<EpisodeMeta> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("episode {show} {s} {e}"));
        Ok(EpisodeMeta {
            title: Some(format!("Ep {e} name")),
            overview: Some("An episode.".into()),
            ..EpisodeMeta::default()
        })
    }
    fn image(&self, _u: &str, _k: ImageKind) -> MetadataResult<Vec<u8>> {
        Ok(Vec::new())
    }
    fn test(&self) -> MetadataResult<String> {
        Ok("ok".into())
    }
}

struct Rig {
    enricher: Enricher,
    tmdb: Arc<Fake>,
    tvdb: Arc<Fake>,
    now: Arc<AtomicI64>,
    _dir: tempfile::TempDir,
}

fn rig(tmdb_rows: &[(&str, &str, Option<u16>)]) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let config = ConfigStore::open(dir.path()).unwrap();
    let library = LibraryStore::open(dir.path()).unwrap();
    let tmdb = Fake::new(TMDB, tmdb_rows);
    let tvdb = Fake::new(TVDB, &[("900", "Fallback Film", Some(2001))]);
    let (a, b) = (tmdb.clone(), tvdb.clone());
    let services: Services = Arc::new(move |id| match id {
        TMDB => Some(a.clone() as Arc<dyn MetadataService>),
        TVDB => Some(b.clone() as Arc<dyn MetadataService>),
        _ => None,
    });
    let now = Arc::new(AtomicI64::new(1_000_000));
    let n = now.clone();
    let clock: Clock = Arc::new(move || n.load(Ordering::SeqCst));
    Rig {
        enricher: Enricher::new(config, library, services, clock),
        tmdb,
        tvdb,
        now,
        _dir: dir,
    }
}

fn movie(title: &str) -> MediaItem {
    MediaItem::new(MediaId::new("folder", title), MediaKind::Movie, title)
}

fn on(r: &Rig, mode: Mode) {
    set_mode(r.enricher.config(), "folder", mode).unwrap();
}

#[test]
fn nothing_is_sent_while_the_setting_is_off() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let mut m = movie("Evening Orchestra (2023)");
    assert_eq!(
        r.enricher.enrich("folder", &mut m, None, true),
        Outcome::Off
    );
    assert!(r.tmdb.calls().is_empty());
    assert!(m.overview.is_none());
}

#[test]
fn a_confident_match_fills_the_item() {
    let r = rig(&[
        ("1", "Evening Orchestra", Some(2023)),
        ("2", "Other Film", Some(1999)),
    ]);
    on(&r, Mode::Tmdb);
    let mut m = movie("Evening Orchestra (2023)");
    let o = r.enricher.enrich("folder", &mut m, None, true);
    assert!(matches!(o, Outcome::Filled { .. }), "{o:?}");
    assert_eq!(m.overview.as_deref(), Some("About Evening Orchestra"));
    assert_eq!(m.metadata_from.as_deref(), Some("TMDB"));
    assert!(
        m.artwork
            .iter()
            .any(|i| i.kind == ImageKind::Poster && i.url.is_some())
    );
    assert_eq!(m.genres, vec!["Drama".to_string()]);
}

#[test]
fn local_data_always_wins() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    let mut m = movie("Evening Orchestra (2023)");
    m.overview = Some("My own plot.".into());
    m.genres = vec!["Thriller".into()];
    r.enricher.enrich("folder", &mut m, None, true);
    assert_eq!(m.overview.as_deref(), Some("My own plot."));
    assert_eq!(m.genres, vec!["Thriller".to_string()]);
    assert_eq!(m.rating, Some(7.5));
}

#[test]
fn a_wrong_match_stays_unmatched() {
    let pairs = [
        ("Evening Orchestra (2023)", "The Evening Star", Some(1996)),
        ("Paper Harbour (2017)", "Paper Moon", Some(1973)),
        ("Salt and Signal (2021)", "Signal", Some(2021)),
        ("Lighthouse Row", "Lighthouse", Some(2019)),
        ("Ember (1995)", "Ember", Some(2013)),
    ];
    for (name, cand, year) in pairs {
        let r = rig(&[("9", cand, year)]);
        on(&r, Mode::Tmdb);
        let mut m = movie(name);
        let o = r.enricher.enrich("folder", &mut m, None, true);
        assert!(
            matches!(o, Outcome::Unmatched { .. }),
            "{name} vs {cand}: {o:?}"
        );
        assert!(m.overview.is_none(), "{name} was filled from {cand}");
    }
}

#[test]
fn right_matches_survive_punctuation_and_case() {
    let pairs = [
        (
            "The.Lantern.Maze.1999.1080p.BluRay.x264-GRP.mkv",
            "The Lantern Maze",
            Some(1999),
        ),
        ("Star-Weaver (2002)", "Star-Weaver", Some(2002)),
        ("TIN-PILOT (2008)", "Tin·Pilot", Some(2008)),
        ("Celine (2001)", "Céline", Some(2001)),
        ("Copper.Tide.2.2017.mkv", "Copper Tide 2", Some(2017)),
        ("Evening Orchestra (2023)", "Evening Orchestra", Some(2024)),
    ];
    for (name, cand, year) in pairs {
        let r = rig(&[("9", cand, year)]);
        on(&r, Mode::Tmdb);
        let mut m = movie(name);
        let o = r.enricher.enrich("folder", &mut m, None, true);
        assert!(
            matches!(o, Outcome::Filled { .. }),
            "{name} vs {cand}: {o:?}"
        );
    }
}

#[test]
fn the_default_threshold_sits_between_the_right_and_wrong_pairs() {
    let right = [
        confidence(
            "The Lantern Maze",
            Some(1999),
            &cand("The Lantern Maze", Some(1999)),
        ),
        confidence("Celine", Some(2001), &cand("Céline", Some(2001))),
        confidence(
            "Evening Orchestra",
            Some(2023),
            &cand("Evening Orchestra", Some(2024)),
        ),
        confidence("Star Weaver", Some(2002), &cand("Star-Weaver", Some(2002))),
    ];
    let wrong = [
        confidence(
            "Evening Orchestra",
            Some(2023),
            &cand("The Evening Star", Some(1996)),
        ),
        confidence("Paper Harbour", Some(2017), &cand("Paper Moon", Some(1973))),
        confidence("Ember", Some(1995), &cand("Ember", Some(2013))),
        confidence("Lighthouse Row", None, &cand("Lighthouse", Some(2019))),
    ];
    let lowest_right = *right.iter().min().unwrap();
    let highest_wrong = *wrong.iter().max().unwrap();
    assert!(highest_wrong < DEFAULT_THRESHOLD, "{wrong:?}");
    assert!(lowest_right >= DEFAULT_THRESHOLD, "{right:?}");
}

fn cand(title: &str, year: Option<u16>) -> Candidate {
    Candidate {
        service: TMDB.into(),
        id: "1".into(),
        kind: SearchKind::Movie,
        title: title.into(),
        year,
        overview: None,
        poster_url: None,
    }
}

#[test]
fn a_raised_threshold_leaves_a_borderline_pair_unmatched() {
    let r = rig(&[("1", "Evening Orchestra", Some(2024))]);
    on(&r, Mode::Tmdb);
    r.enricher
        .config()
        .set_setting(&tv_store::settings::METADATA_THRESHOLD, &100)
        .unwrap();
    let mut m = movie("Evening Orchestra (2023)");
    assert!(matches!(
        r.enricher.enrich("folder", &mut m, None, true),
        Outcome::Unmatched { .. }
    ));
}

#[test]
fn an_id_hint_beats_the_search() {
    let r = rig(&[
        ("1", "Evening Orchestra", Some(2023)),
        ("777", "Completely Different", Some(1960)),
    ]);
    on(&r, Mode::Tmdb);
    let mut m = movie("Evening Orchestra (2023) {tmdb-777}");
    let o = r.enricher.enrich("folder", &mut m, None, true);
    assert_eq!(
        o,
        Outcome::Filled {
            service: TMDB.into(),
            id: "777".into()
        }
    );
    assert_eq!(m.overview.as_deref(), Some("About Completely Different"));
    assert!(r.tmdb.calls().iter().all(|c| !c.starts_with("search")));
}

#[test]
fn a_chosen_match_is_stored_and_survives_a_new_enricher() {
    let r = rig(&[
        ("1", "Evening Orchestra", Some(2023)),
        ("2", "Evening Orchestras", Some(2023)),
    ]);
    on(&r, Mode::Tmdb);
    let m = movie("Evening Orchestra (2023)");
    let key = m.id.to_string();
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
    let mut a = m.clone();
    let o = r.enricher.enrich("folder", &mut a, None, true);
    assert_eq!(
        o,
        Outcome::Filled {
            service: TMDB.into(),
            id: "2".into()
        }
    );

    let again = Enricher::new(
        r.enricher.config().clone(),
        r.enricher.library().clone(),
        {
            let t = r.tmdb.clone();
            Arc::new(move |_| Some(t.clone() as Arc<dyn MetadataService>))
        },
        system_clock(),
    );
    assert_eq!(
        again.choice(&key),
        Some(Some(Choice {
            service: TMDB.into(),
            kind: SearchKind::Movie,
            id: "2".into()
        }))
    );
}

#[test]
fn declining_a_match_keeps_the_item_bare() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    let mut m = movie("Evening Orchestra (2023)");
    r.enricher.choose_none(&m.id.to_string()).unwrap();
    assert_eq!(
        r.enricher.enrich("folder", &mut m, None, true),
        Outcome::Skipped
    );
    assert!(m.overview.is_none());
}

#[test]
fn the_second_lookup_comes_from_the_cache() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    r.enricher
        .enrich("folder", &mut movie("Evening Orchestra (2023)"), None, true);
    let before = r.tmdb.calls().len();
    r.enricher
        .enrich("folder", &mut movie("Evening Orchestra (2023)"), None, true);
    assert_eq!(r.tmdb.calls().len(), before);
}

#[test]
fn an_expired_entry_is_fetched_again() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    r.enricher
        .enrich("folder", &mut movie("Evening Orchestra (2023)"), None, true);
    r.now
        .fetch_add(META_TTL + SEARCH_TTL + 10, Ordering::SeqCst);
    r.enricher
        .enrich("folder", &mut movie("Evening Orchestra (2023)"), None, true);
    assert_eq!(r.tmdb.fetches.load(Ordering::SeqCst), 2);
}

#[test]
fn a_stale_cache_serves_when_the_network_is_down() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    r.enricher
        .enrich("folder", &mut movie("Evening Orchestra (2023)"), None, true);
    r.now
        .fetch_add(META_TTL + SEARCH_TTL + 10, Ordering::SeqCst);
    *r.tmdb.down.lock().unwrap() = true;
    let mut m = movie("Evening Orchestra (2023)");
    let o = r.enricher.enrich("folder", &mut m, None, true);
    assert!(matches!(o, Outcome::Filled { .. }), "{o:?}");
    assert!(m.overview.is_some());
}

#[test]
fn an_empty_cache_with_no_network_fails_without_filling() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    *r.tmdb.down.lock().unwrap() = true;
    let mut m = movie("Evening Orchestra (2023)");
    let o = r.enricher.enrich("folder", &mut m, None, true);
    assert_eq!(o, Outcome::Failed(MetadataError::Offline));
    assert!(m.overview.is_none());
}

#[test]
fn a_cache_only_pass_never_calls_out_and_queues_the_item() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    let mut m = movie("Evening Orchestra (2023)");
    assert_eq!(
        r.enricher.enrich("folder", &mut m, None, false),
        Outcome::Pending
    );
    assert!(r.tmdb.calls().is_empty());
    assert_eq!(r.enricher.library().queue_len(), 1);
}

#[test]
fn clearing_the_cache_empties_it() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    r.enricher
        .enrich("folder", &mut movie("Evening Orchestra (2023)"), None, true);
    assert!(r.enricher.cache_bytes() > 0);
    r.enricher.clear_cache().unwrap();
    assert_eq!(r.enricher.cache_bytes(), 0);
}

#[test]
fn tmdb_then_tvdb_falls_through_to_the_second_service() {
    let r = rig(&[("1", "Unrelated Thing", Some(1950))]);
    on(&r, Mode::TmdbThenTvdb);
    let mut m = movie("Fallback Film (2001)");
    let o = r.enricher.enrich("folder", &mut m, None, true);
    assert_eq!(
        o,
        Outcome::Filled {
            service: TVDB.into(),
            id: "900".into()
        }
    );
    assert_eq!(m.metadata_from.as_deref(), Some("TheTVDB"));
    assert!(!r.tvdb.calls().is_empty());
}

#[test]
fn a_filled_item_is_not_looked_up_again() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r, Mode::Tmdb);
    let mut m = movie("Evening Orchestra (2023)");
    r.enricher.enrich("folder", &mut m, None, true);
    let n = r.tmdb.calls().len();
    assert_eq!(
        r.enricher.enrich("folder", &mut m, None, true),
        Outcome::Skipped
    );
    assert_eq!(r.tmdb.calls().len(), n);
}

#[test]
fn episodes_take_their_name_from_the_show_lookup() {
    let r = rig(&[("5", "Lighthouse Row", Some(2020))]);
    on(&r, Mode::Tmdb);
    let mut e = MediaItem::new(
        MediaId::new("folder", "e1"),
        MediaKind::Episode,
        "Episode 2",
    );
    e.season_number = Some(1);
    e.episode_number = Some(2);
    let show = ShowRef {
        key: "folder:show".into(),
        title: "Lighthouse Row".into(),
        year: None,
    };
    let o = r.enricher.enrich("folder", &mut e, Some(&show), true);
    assert!(matches!(o, Outcome::Filled { .. }), "{o:?}");
    assert_eq!(e.title, "Ep 2 name");
    assert_eq!(e.overview.as_deref(), Some("An episode."));
}

#[test]
fn other_kinds_are_skipped() {
    let r = rig(&[]);
    on(&r, Mode::Tmdb);
    let mut c = MediaItem::new(MediaId::new("tv", "c1"), MediaKind::Channel, "BBC One");
    assert_eq!(
        r.enricher.enrich("folder", &mut c, None, true),
        Outcome::Skipped
    );
}

#[test]
fn the_mode_defaults_to_off_and_round_trips() {
    let r = rig(&[]);
    assert_eq!(r.enricher.mode("folder"), Mode::Off);
    on(&r, Mode::TmdbThenTvdb);
    assert_eq!(r.enricher.mode("folder"), Mode::TmdbThenTvdb);
    on(&r, Mode::Off);
    assert_eq!(r.enricher.mode("folder"), Mode::Off);
}

#[test]
fn the_token_bucket_spends_then_waits_and_honours_a_penalty() {
    let mut b = TokenBucket::new(2, 1.0);
    assert_eq!(b.wait_needed(0.0), 0.0);
    assert_eq!(b.wait_needed(0.0), 0.0);
    assert!(b.wait_needed(0.0) > 0.0);
    assert_eq!(b.wait_needed(5.0), 0.0);
    b.penalise(5.0, 30.0);
    assert!(b.wait_needed(6.0) > 20.0);
}
