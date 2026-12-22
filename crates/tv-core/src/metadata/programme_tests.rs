use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tv_store::{ConfigStore, LibraryStore};

use super::enricher::*;
use super::programme::*;
use super::service::*;
use crate::media::ImageKind;

struct Fake {
    id: &'static str,
    rows: Vec<(String, String, Option<u16>)>,
    calls: Mutex<Vec<String>>,
    searches: AtomicUsize,
}

impl Fake {
    fn new(id: &'static str, rows: &[(&str, &str, Option<u16>)]) -> Arc<Fake> {
        Arc::new(Fake {
            id,
            rows: rows
                .iter()
                .map(|(i, t, y)| (i.to_string(), t.to_string(), *y))
                .collect(),
            calls: Mutex::new(Vec::new()),
            searches: AtomicUsize::new(0),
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
        kind: SearchKind,
        title: &str,
        year: Option<u16>,
    ) -> MetadataResult<Vec<Candidate>> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("search {} {title} {year:?}", kind.key()));
        self.searches.fetch_add(1, Ordering::SeqCst);
        Ok(self
            .rows
            .iter()
            .map(|(i, t, y)| Candidate {
                service: self.id.into(),
                id: i.clone(),
                kind,
                title: t.clone(),
                year: *y,
                overview: None,
                poster_url: None,
            })
            .collect())
    }
    fn fetch(&self, _k: SearchKind, id: &str) -> MetadataResult<Metadata> {
        self.calls.lock().unwrap().push(format!("fetch {id}"));
        let (_, t, y) = self
            .rows
            .iter()
            .find(|r| r.0 == id)
            .ok_or(MetadataError::NotFound)?;
        Ok(Metadata {
            service: self.id.into(),
            id: id.into(),
            title: t.clone(),
            year: *y,
            overview: Some(format!("About {t}")),
            cast: vec!["First Actor".into(), "Second Actor".into()],
            genres: vec!["Drama".into()],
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
            title: Some(format!("Episode {e} name")),
            overview: Some("About the episode.".into()),
            still_url: Some(format!("http://img/{show}-{s}-{e}.jpg")),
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
    now: Arc<AtomicI64>,
    _dir: tempfile::TempDir,
}

fn rig(rows: &[(&str, &str, Option<u16>)]) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let config = ConfigStore::open(dir.path()).unwrap();
    let library = LibraryStore::open(dir.path()).unwrap();
    let tmdb = Fake::new(TMDB, rows);
    let a = tmdb.clone();
    let services: Services = Arc::new(move |id| match id {
        TMDB => Some(a.clone() as Arc<dyn MetadataService>),
        _ => None,
    });
    let now = Arc::new(AtomicI64::new(1_000_000));
    let n = now.clone();
    let clock: Clock = Arc::new(move || n.load(Ordering::SeqCst));
    Rig {
        enricher: Enricher::new(config, library, services, clock),
        tmdb,
        now,
        _dir: dir,
    }
}

fn on(r: &Rig) {
    set_mode(r.enricher.config(), "sat", Mode::Tmdb).unwrap();
}

fn query(title: &str, genre: &str) -> ProgrammeQuery {
    ProgrammeQuery {
        title: title.into(),
        genre: genre.into(),
        ..ProgrammeQuery::default()
    }
}

#[test]
fn nothing_is_sent_while_online_metadata_is_off() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    let o = r
        .enricher
        .programme("sat", &query("Evening Orchestra (2023)", "Movie"), true);
    assert_eq!(o, ProgrammeOutcome::Off);
    assert!(r.tmdb.calls().is_empty());
}

#[test]
fn a_film_is_matched_by_title_and_year_and_gets_artwork_and_cast() {
    let r = rig(&[
        ("1", "Evening Orchestra", Some(2023)),
        ("2", "Other", Some(1990)),
    ]);
    on(&r);
    let o = r
        .enricher
        .programme("sat", &query("Evening Orchestra (2023)", "Movie"), true);
    let ProgrammeOutcome::Found(info) = o else {
        panic!("{o:?}")
    };
    assert_eq!(info.poster_url.as_deref(), Some("http://img/1.jpg"));
    assert_eq!(
        info.cast,
        vec!["First Actor".to_string(), "Second Actor".to_string()]
    );
    assert_eq!(info.service, "TMDB");
    assert!(
        r.tmdb.calls()[0].starts_with("search movie Evening Orchestra Some(2023)"),
        "{:?}",
        r.tmdb.calls()
    );
}

#[test]
fn a_five_minute_zap_back_does_not_call_the_service_again() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r);
    let q = query("Evening Orchestra (2023)", "Movie");
    r.enricher.programme("sat", &q, true);
    let calls = r.tmdb.calls().len();
    assert!(calls >= 2);
    r.now.fetch_add(300, Ordering::SeqCst);
    let again = r.enricher.programme("sat", &q, true);
    assert!(matches!(again, ProgrammeOutcome::Found(_)));
    assert_eq!(r.tmdb.calls().len(), calls);
}

#[test]
fn a_non_match_is_remembered_for_a_week_and_keeps_the_genre_tile() {
    let r = rig(&[("9", "Something Else Entirely", Some(1950))]);
    on(&r);
    let q = query("Evening Orchestra (2023)", "Movie");
    assert_eq!(
        r.enricher.programme("sat", &q, true),
        ProgrammeOutcome::NoMatch
    );
    let calls = r.tmdb.calls().len();
    assert_eq!(
        r.enricher.programme("sat", &q, true),
        ProgrammeOutcome::NoMatch
    );
    assert_eq!(r.tmdb.calls().len(), calls);
    r.now.fetch_add(8 * 86_400, Ordering::SeqCst);
    r.enricher.programme("sat", &q, true);
    assert!(r.tmdb.calls().len() > calls);
}

#[test]
fn a_series_episode_comes_from_the_marker_in_the_text() {
    let r = rig(&[("5", "Harbour Lights", Some(2019))]);
    on(&r);
    let q = ProgrammeQuery {
        title: "Harbour Lights".into(),
        description: "S2E4 The keeper returns.".into(),
        genre: "Entertainment".into(),
        ..ProgrammeQuery::default()
    };
    let ProgrammeOutcome::Found(info) = r.enricher.programme("sat", &q, true) else {
        panic!()
    };
    assert_eq!((info.season, info.episode), (Some(2), Some(4)));
    assert_eq!(info.episode_title.as_deref(), Some("Episode 4 name"));
    assert_eq!(info.still_url.as_deref(), Some("http://img/5-2-4.jpg"));
    assert!(
        r.tmdb
            .calls()
            .iter()
            .any(|c| c.starts_with("search tv Harbour Lights"))
    );
}

#[test]
fn the_series_crid_shares_one_show_lookup_across_episodes() {
    let r = rig(&[("5", "Harbour Lights", Some(2019))]);
    on(&r);
    let mut q = ProgrammeQuery {
        title: "Harbour Lights".into(),
        description: "S1E1".into(),
        crid_series: "/SERIES9".into(),
        crid_episode: "/EP1".into(),
        ..ProgrammeQuery::default()
    };
    r.enricher.programme("sat", &q, true);
    let searches = r.tmdb.searches.load(Ordering::SeqCst);
    q.description = "S1E2".into();
    q.crid_episode = "/EP2".into();
    let ProgrammeOutcome::Found(info) = r.enricher.programme("sat", &q, true) else {
        panic!()
    };
    assert_eq!(info.episode, Some(2));
    assert_eq!(r.tmdb.searches.load(Ordering::SeqCst), searches);
}

#[test]
fn news_and_other_genres_are_never_looked_up() {
    let r = rig(&[("1", "Evening News", Some(2023))]);
    on(&r);
    assert_eq!(
        r.enricher
            .programme("sat", &query("Evening News", "News"), true),
        ProgrammeOutcome::Skipped
    );
    assert!(r.tmdb.calls().is_empty());
}

#[test]
fn no_network_means_pending_until_cached() {
    let r = rig(&[("1", "Evening Orchestra", Some(2023))]);
    on(&r);
    let q = query("Evening Orchestra (2023)", "Movie");
    assert_eq!(
        r.enricher.programme("sat", &q, false),
        ProgrammeOutcome::Pending
    );
    assert!(r.tmdb.calls().is_empty());
    r.enricher.programme("sat", &q, true);
    assert!(matches!(
        r.enricher.programme("sat", &q, false),
        ProgrammeOutcome::Found(_)
    ));
}
