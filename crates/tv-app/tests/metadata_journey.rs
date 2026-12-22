use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::{Data, base_registry};
use tv_core::media::{MediaId, MediaKind};
use tv_core::registry::{Config, MemoryCredentials, ProviderEntry};

struct Fake {
    base: String,
    lines: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

const SEARCH: &str = r#"{"results":[{"id":1,"title":"Evening Orchestra","release_date":"2023-05-01","overview":"A conductor returns home.","poster_path":"/eo.jpg"},{"id":2,"title":"Evening Orchestra Live","release_date":"2023-06-01","overview":"The concert film.","poster_path":"/eol.jpg"}]}"#;

fn movie_body(id: &str) -> String {
    let (title, plot) = if id == "2" {
        ("Evening Orchestra Live", "The concert film.")
    } else {
        ("Evening Orchestra", "A conductor returns home.")
    };
    format!(
        r#"{{"id":{id},"title":"{title}","release_date":"2023-05-01","runtime":118,"overview":"{plot}","vote_average":7.4,"genres":[{{"name":"Drama"}}],"poster_path":"/eo.jpg","backdrop_path":"/eob.jpg","credits":{{"cast":[{{"name":"Mara Ellison"}}]}}}}"#
    )
}

fn serve() -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let lines = Arc::new(Mutex::new(Vec::new()));
    let (flag, log) = (stop.clone(), lines.clone());
    std::thread::spawn(move || {
        for s in listener.incoming() {
            if flag.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut s) = s else { continue };
            let log = log.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let line = head.lines().next().unwrap_or("").to_string();
                log.lock().unwrap().push(line.clone());
                let body = if line.contains("/configuration") {
                    r#"{"images":{"secure_base_url":"http://img.example/t/p/"}}"#.to_string()
                } else if line.contains("/search/movie") {
                    SEARCH.to_string()
                } else if line.contains("/movie/2?") {
                    movie_body("2")
                } else if line.contains("/movie/1?") {
                    movie_body("1")
                } else {
                    "{}".to_string()
                };
                let out = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = s.write_all(out.as_bytes());
            });
        }
    });
    Fake { base, lines, stop }
}

fn build_app(dir: &Path, media: &Path) -> (App, MediaId) {
    tv_app::config::override_config_dir_on_this_thread(Some(dir.to_path_buf()));
    let mut r = base_registry();
    let cfg = Config::parse("[[provider]]\nid='demo'\ntype='demo'\nname='Demo'\n").unwrap();
    r.build(&cfg, &MemoryCredentials::default());
    tv_app::data::attach_metadata(&mut r, dir);
    let lf = tv_providers::local_folder::LocalFolder::open(
        "folder",
        "Films",
        media,
        media.join(".state.json"),
    );
    let entry = ProviderEntry {
        id: "folder".into(),
        kind: "local_folder".into(),
        enabled: true,
        name: Some("Films".into()),
        url: None,
        path: Some(media.display().to_string()),
        credentials: None,
        options: Default::default(),
    };
    let enricher = tv_app::data::metadata_enricher(dir).unwrap();
    r.add_instance(
        entry,
        tv_core::metadata::wrapper::Enriched::wrap(Arc::new(lf), enricher),
    );
    let mut app = App::with_data(Data::new(r));
    app.wait_loaded();
    let ctx = tv_core::provider::Ctx::default();
    let id = app
        .env
        .data
        .registry
        .get("folder")
        .unwrap()
        .browse()
        .map(|b| {
            pollster::block_on(b.section_items(
                &ctx,
                "movies",
                tv_core::provider::PageRequest::first(10),
            ))
            .unwrap()
            .items
            .into_iter()
            .find(|i| i.kind == MediaKind::Movie)
            .unwrap()
            .id
        })
        .unwrap();
    (app, id)
}

fn pump(a: &mut App) {
    for _ in 0..600 {
        a.step(1.0 / 60.0);
        if !a.panel_testing() && !a.is_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    a.step(1.0 / 60.0);
}

fn to_row(a: &mut App, title: &str) {
    for _ in 0..40 {
        let rows = a.panel_rows();
        let at = rows
            .iter()
            .position(|r| r.title == title)
            .unwrap_or_else(|| {
                panic!(
                    "no row {title}: {:?}",
                    rows.iter().map(|r| &r.title).collect::<Vec<_>>()
                )
            });
        let now = a.panel_selected();
        if at == now {
            return;
        }
        a.press(if at > now { Key::Down } else { Key::Up });
    }
    panic!("cannot reach {title}");
}

fn value(a: &App, title: &str) -> String {
    a.panel_rows()
        .into_iter()
        .find(|r| r.title == title)
        .map(|r| r.value)
        .unwrap_or_default()
}

fn media_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-meta-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("Evening Orchestra (2023)")).unwrap();
    std::fs::write(
        d.join("Evening Orchestra (2023)/Evening Orchestra (2023).mp4"),
        "x",
    )
    .unwrap();
    d
}

#[test]
fn the_key_to_poster_journey_survives_a_restart() {
    let fake = serve();
    let cfg = tempfile::tempdir().unwrap();
    let media = media_dir("journey");
    {
        let store = tv_core::store::config_store(cfg.path()).unwrap();
        store.set_meta("metadata_tmdb_url", &fake.base).unwrap();
    }
    let (mut app, id) = build_app(cfg.path(), &media);

    app.open_details(&id);
    assert!(app.details_item().unwrap().overview.is_none());
    assert!(app.details_buttons().iter().all(|b| b != "Fix match"));
    assert!(
        fake.lines.lock().unwrap().is_empty(),
        "nothing is sent while off"
    );

    app.open_metadata();
    assert!(app.panel_open());
    assert_eq!(value(&app, "Films"), "Off");
    to_row(&mut app, "Films");
    app.press(Key::Select);
    assert_eq!(value(&app, "Films"), "TMDB");

    to_row(&mut app, "Test TMDB");
    app.press(Key::Select);
    pump(&mut app);
    assert_eq!(value(&app, "Test TMDB"), "Failed");

    to_row(&mut app, "TMDB read access token");
    app.press(Key::Select);
    app.type_text("testkey1234");
    app.press(Key::Back);
    assert!(app.panel_open());
    to_row(&mut app, "TMDB read access token");
    app.press(Key::Select);
    app.type_text("testkey1234");
    app.panel_submit();
    assert_eq!(value(&app, "TMDB read access token"), "Saved, ends 1234");

    to_row(&mut app, "Test TMDB");
    app.press(Key::Select);
    pump(&mut app);
    assert_eq!(value(&app, "Test TMDB"), "OK");
    assert!(
        fake.lines
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("GET /search/movie?") && l.contains("&query=Copper%20Tide")),
        "the test action asked one sample title"
    );
    assert!(
        !fake
            .lines
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("Evening") || l.contains(media.to_str().unwrap())),
        "no file names left the box"
    );
    app.press(Key::Back);
    assert!(!app.panel_open());

    app.open_details(&id);
    let item = app.details_item().unwrap().clone();
    assert_eq!(item.overview.as_deref(), Some("A conductor returns home."));
    assert_eq!(item.metadata_from.as_deref(), Some("TMDB"));
    assert!(
        item.artwork
            .iter()
            .any(|a| a.url.as_deref().is_some_and(|u| u.contains("/eo.jpg")))
    );
    assert!(app.details_buttons().iter().any(|b| b == "Fix match"));
    drop(app);

    let sent = fake.lines.lock().unwrap().len();
    tv_core::store::forget_cached(cfg.path());
    let (mut again, id2) = build_app(cfg.path(), &media);
    again.open_details(&id2);
    let item = again.details_item().unwrap().clone();
    assert_eq!(item.overview.as_deref(), Some("A conductor returns home."));
    assert_eq!(
        fake.lines.lock().unwrap().len(),
        sent,
        "the restart read the cache and did not call out"
    );
    tv_app::config::override_config_dir_on_this_thread(None);
}

#[test]
fn fix_match_picks_another_title_and_the_choice_survives_a_restart() {
    let fake = serve();
    let cfg = tempfile::tempdir().unwrap();
    let media = media_dir("fix");
    {
        let store = tv_core::store::config_store(cfg.path()).unwrap();
        store.set_meta("metadata_tmdb_url", &fake.base).unwrap();
        store.set_secret("metadata.tmdb", "testkey1234").unwrap();
        tv_core::metadata::enricher::set_mode(&store, "folder", tv_core::metadata::Mode::Tmdb)
            .unwrap();
    }
    let (mut app, id) = build_app(cfg.path(), &media);
    app.open_details(&id);
    assert_eq!(
        app.details_item().unwrap().overview.as_deref(),
        Some("A conductor returns home.")
    );

    let buttons = app.details_buttons();
    let at = buttons.iter().position(|b| b == "Fix match").unwrap();
    for _ in 0..at {
        app.press(Key::Right);
    }
    app.press(Key::Select);
    assert!(app.panel_open());
    pump(&mut app);
    let titles: Vec<String> = app.panel_rows().into_iter().map(|r| r.title).collect();
    assert!(
        titles.iter().any(|t| t == "Evening Orchestra Live (2023)"),
        "{titles:?}"
    );
    to_row(&mut app, "Evening Orchestra Live (2023)");
    app.press(Key::Select);
    pump(&mut app);
    assert!(!app.panel_open());
    assert_eq!(
        app.details_item().unwrap().overview.as_deref(),
        Some("The concert film."),
        "the chosen match is applied at once"
    );
    drop(app);

    tv_core::store::forget_cached(cfg.path());
    let (mut again, id2) = build_app(cfg.path(), &media);
    again.open_details(&id2);
    pump(&mut again);
    let key = id2.to_string();
    let e = tv_app::data::metadata_enricher(cfg.path()).unwrap();
    assert_eq!(
        e.choice(&key).unwrap().unwrap().id,
        "2",
        "the stored choice outlives the restart"
    );
    tv_app::config::override_config_dir_on_this_thread(None);
}
