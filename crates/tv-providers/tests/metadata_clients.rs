use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tv_core::media::ImageKind;
use tv_core::metadata::*;
use tv_providers::tmdb::Tmdb;
use tv_providers::tvdb::{SeasonType, Tvdb};

struct Req {
    line: String,
    headers: Vec<(String, String)>,
    body: String,
}

struct Reply {
    status: u16,
    retry_after: Option<u32>,
    body: String,
    delay: Duration,
}

fn ok(body: &str) -> Reply {
    Reply {
        status: 200,
        retry_after: None,
        body: body.into(),
        delay: Duration::ZERO,
    }
}

fn status(c: u16) -> Reply {
    Reply {
        status: c,
        retry_after: None,
        body: String::new(),
        delay: Duration::ZERO,
    }
}

struct Fake {
    base: String,
    log: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

impl Fake {
    fn lines(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.line.clone())
            .collect()
    }
    fn header(&self, i: usize, name: &str) -> Option<String> {
        self.log.lock().unwrap()[i]
            .headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    }
}

fn read(stream: &mut TcpStream) -> Option<Req> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let mut lines = head.lines();
    let line = lines.next()?.to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
        .collect();
    let len: usize = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[end + 4..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Some(Req {
        line,
        headers,
        body: String::from_utf8_lossy(&body).to_string(),
    })
}

fn serve<F>(handler: F) -> Fake
where
    F: Fn(&Req) -> Reply + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let log = Arc::new(Mutex::new(Vec::new()));
    let (flag, logger, handler) = (stop.clone(), log.clone(), Arc::new(handler));
    thread::spawn(move || {
        for stream in listener.incoming() {
            if flag.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut stream) = stream else { continue };
            let (handler, logger) = (handler.clone(), logger.clone());
            thread::spawn(move || {
                let Some(req) = read(&mut stream) else { return };
                let r = handler(&req);
                logger.lock().unwrap().push(req);
                thread::sleep(r.delay);
                let retry = r
                    .retry_after
                    .map(|s| format!("Retry-After: {s}\r\n"))
                    .unwrap_or_default();
                let out = format!(
                    "HTTP/1.1 {} X\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    r.status,
                    retry,
                    r.body.len(),
                    r.body
                );
                let _ = stream.write_all(out.as_bytes());
            });
        }
    });
    Fake { base, log, stop }
}

const CONFIG: &str =
    r#"{"images":{"secure_base_url":"https://img.example/t/p/","poster_sizes":["w185","w500"]}}"#;
const SEARCH_MOVIE: &str = r#"{"page":1,"results":[
{"id":78,"title":"Copper Tide","release_date":"1982-06-25","overview":"A salvage crew outruns the tide.","poster_path":"/br.jpg"},
{"id":335984,"title":"Copper Tide 2","release_date":"2017-10-04","overview":"Thirty years later.","poster_path":"/br49.jpg"}],"total_results":2}"#;
const MOVIE: &str = r#"{"id":78,"title":"Copper Tide","release_date":"1982-06-25","runtime":117,"overview":"A salvage crew outruns the tide.","vote_average":7.9,"original_language":"en","genres":[{"id":878,"name":"Science Fiction"},{"id":18,"name":"Drama"}],"poster_path":"/br.jpg","backdrop_path":"/brb.jpg","credits":{"cast":[{"name":"Tomas Reyes"},{"name":"Anke Dorsen"}]},"release_dates":{"results":[{"iso_3166_1":"US","release_dates":[{"certification":"R"}]}]}}"#;
const TV_EPISODE: &str = r#"{"name":"Pilot","overview":"It begins.","runtime":45,"vote_average":8.1,"still_path":"/s.jpg"}"#;

fn tmdb_handler(r: &Req) -> Reply {
    if r.line.contains("/configuration") {
        ok(CONFIG)
    } else if r.line.contains("/search/movie") {
        ok(SEARCH_MOVIE)
    } else if r.line.contains("/movie/78?") {
        ok(MOVIE)
    } else if r.line.contains("/episode/") {
        ok(TV_EPISODE)
    } else {
        status(404)
    }
}

fn tmdb(f: &Fake) -> Tmdb {
    Tmdb::with_base(&f.base, "abc123key", "en-US", Duration::from_secs(2))
}

#[test]
fn tmdb_search_reads_candidates_and_builds_poster_urls() {
    let f = serve(tmdb_handler);
    let c = tmdb(&f)
        .search(SearchKind::Movie, "Copper Tide", Some(1982))
        .unwrap();
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].id, "78");
    assert_eq!(c[0].year, Some(1982));
    assert_eq!(
        c[0].poster_url.as_deref(),
        Some("https://img.example/t/p/w185/br.jpg")
    );
}

#[test]
fn tmdb_fetch_reads_details_credits_and_certification() {
    let f = serve(tmdb_handler);
    let m = tmdb(&f).fetch(SearchKind::Movie, "78").unwrap();
    assert_eq!(m.title, "Copper Tide");
    assert_eq!(m.runtime_secs, Some(117 * 60));
    assert_eq!(m.genres, vec!["Science Fiction", "Drama"]);
    assert_eq!(m.cast, vec!["Tomas Reyes", "Anke Dorsen"]);
    assert_eq!(m.content_rating.as_deref(), Some("R"));
    assert_eq!(
        m.backdrop_url.as_deref(),
        Some("https://img.example/t/p/w1280/brb.jpg")
    );
}

#[test]
fn tmdb_episode_reads_the_name_and_still() {
    let f = serve(tmdb_handler);
    let e = tmdb(&f).episode("1399", 1, 1).unwrap();
    assert_eq!(e.title.as_deref(), Some("Pilot"));
    assert_eq!(e.runtime_secs, Some(45 * 60));
    assert!(e.still_url.unwrap().ends_with("/w780/s.jpg"));
}

#[test]
fn tmdb_request_lines_and_headers_carry_only_title_year_and_key() {
    let f = serve(tmdb_handler);
    tmdb(&f)
        .search(SearchKind::Movie, "Copper Tide", Some(1982))
        .unwrap();
    let lines = f.lines();
    assert_eq!(
        lines[0],
        "GET /search/movie?language=en-US&query=Copper%20Tide&year=1982&api_key=abc123key HTTP/1.1"
    );
    assert!(lines[1].starts_with("GET /configuration?language=en-US&api_key=abc123key"));
    let ua = f.header(0, "user-agent").unwrap();
    assert!(ua.starts_with("tvbench/"), "{ua}");
    let names: Vec<String> = f.log.lock().unwrap()[0]
        .headers
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    for n in &names {
        assert!(
            ["host", "user-agent", "accept", "accept-encoding"].contains(&n.as_str()),
            "unexpected header {n}"
        );
    }
}

#[test]
fn a_long_token_goes_in_the_authorization_header_not_the_url() {
    let f = serve(tmdb_handler);
    let token = "eyJhbGciOiJIUzI1NiJ9.".to_string() + &"x".repeat(60);
    let t = Tmdb::with_base(&f.base, &token, "en-US", Duration::from_secs(2));
    t.search(SearchKind::Movie, "Copper Tide", None).unwrap();
    assert!(!f.lines()[0].contains("api_key"));
    assert_eq!(
        f.header(0, "authorization"),
        Some(format!("Bearer {token}"))
    );
}

#[test]
fn tmdb_maps_401_404_and_malformed_json() {
    let f = serve(|r| {
        if r.line.contains("/search/movie") {
            status(401)
        } else if r.line.contains("/movie/1?") {
            status(404)
        } else {
            ok("{not json")
        }
    });
    let t = tmdb(&f);
    assert_eq!(
        t.search(SearchKind::Movie, "x", None),
        Err(MetadataError::Unauthorised)
    );
    assert_eq!(
        t.fetch(SearchKind::Movie, "1"),
        Err(MetadataError::NotFound)
    );
    assert_eq!(
        t.fetch(SearchKind::Movie, "2"),
        Err(MetadataError::Malformed)
    );
}

#[test]
fn tmdb_429_reports_retry_after_and_blocks_the_next_call_without_sending_it() {
    let f = serve(|_| Reply {
        status: 429,
        retry_after: Some(120),
        body: String::new(),
        delay: Duration::ZERO,
    });
    let t = tmdb(&f);
    assert_eq!(
        t.search(SearchKind::Movie, "x", None),
        Err(MetadataError::RateLimited {
            retry_after_secs: Some(120)
        })
    );
    let sent = f.lines().len();
    assert!(matches!(
        t.search(SearchKind::Movie, "x", None),
        Err(MetadataError::RateLimited { .. })
    ));
    assert_eq!(f.lines().len(), sent);
}

#[test]
fn tmdb_times_out_on_a_stalled_server() {
    let f = serve(|_| Reply {
        status: 200,
        retry_after: None,
        body: "{}".into(),
        delay: Duration::from_secs(3),
    });
    let t = Tmdb::with_base(&f.base, "k", "en-US", Duration::from_millis(300));
    assert_eq!(
        t.search(SearchKind::Movie, "x", None),
        Err(MetadataError::Timeout)
    );
}

#[test]
fn tmdb_with_no_key_never_connects() {
    let f = serve(tmdb_handler);
    let t = Tmdb::with_base(&f.base, "  ", "en-US", Duration::from_secs(1));
    assert_eq!(
        t.search(SearchKind::Movie, "x", None),
        Err(MetadataError::NoKey)
    );
    assert!(f.lines().is_empty());
}

#[test]
fn tmdb_test_reports_a_sample_lookup() {
    let f = serve(tmdb_handler);
    let s = tmdb(&f).test().unwrap();
    assert!(s.contains("sample lookup found 2 results"), "{s}");
}

#[test]
fn tmdb_images_download_with_the_app_user_agent() {
    let f = serve(|_| ok("PNGDATA"));
    let b = tmdb(&f)
        .image(&format!("{}/t/p/w185/a.jpg", f.base), ImageKind::Poster)
        .unwrap();
    assert_eq!(b, b"PNGDATA");
    assert!(f.header(0, "user-agent").unwrap().starts_with("tvbench/"));
}

const LOGIN: &str = r#"{"status":"success","data":{"token":"tok-1"}}"#;
const TVDB_SEARCH: &str = r#"{"status":"success","data":[{"tvdb_id":"121361","name":"Crown of Ashes","year":"2011","overview":"Houses fight.","image_url":"https://art.example/p.jpg"}]}"#;
const TVDB_SERIES: &str = r#"{"status":"success","data":{"id":121361,"name":"Crown of Ashes","firstAired":"2011-04-17","overview":"Houses fight.","averageRuntime":57,"originalLanguage":"eng","genres":[{"name":"Drama"},{"name":"Fantasy"}],"characters":[{"peopleType":"Actor","personName":"Ines Varga"},{"peopleType":"Director","personName":"Someone"}],"artworks":[{"type":2,"image":"https://art.example/poster-low.jpg","score":10},{"type":2,"image":"https://art.example/poster-high.jpg","score":90},{"type":3,"image":"https://art.example/bg.jpg","score":5}]}}"#;
const TVDB_EPISODES: &str = r#"{"status":"success","data":{"episodes":[{"name":"The First Frost","number":1,"seasonNumber":1,"runtime":62,"overview":"A king arrives.","image":"https://art.example/e1.jpg"},{"name":"The Long Road","number":2,"seasonNumber":1}]}}"#;

fn tvdb_handler(r: &Req) -> Reply {
    if r.line.starts_with("POST /login") {
        ok(LOGIN)
    } else if r.line.contains("/search?") {
        ok(TVDB_SEARCH)
    } else if r.line.contains("/series/121361/extended") {
        ok(TVDB_SERIES)
    } else if r.line.contains("/episodes/") {
        ok(TVDB_EPISODES)
    } else {
        status(404)
    }
}

fn tvdb(f: &Fake) -> Tvdb {
    Tvdb::with_base(&f.base, "project-key", "", Duration::from_secs(2))
}

#[test]
fn tvdb_logs_in_once_and_reuses_the_bearer() {
    let f = serve(tvdb_handler);
    let t = tvdb(&f);
    t.search(SearchKind::Tv, "Crown of Ashes", Some(2011))
        .unwrap();
    t.fetch(SearchKind::Tv, "121361").unwrap();
    let lines = f.lines();
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.starts_with("POST /login"))
            .count(),
        1
    );
    assert_eq!(
        f.header(1, "authorization").as_deref(),
        Some("Bearer tok-1")
    );
    assert_eq!(f.log.lock().unwrap()[0].body, r#"{"apikey":"project-key"}"#);
    assert_eq!(
        lines[1],
        "GET /search?query=Crown%20of%20Ashes&type=series&year=2011 HTTP/1.1"
    );
}

#[test]
fn tvdb_sends_the_pin_only_when_set() {
    let f = serve(tvdb_handler);
    let t = Tvdb::with_base(&f.base, "k", "123456", Duration::from_secs(2));
    t.search(SearchKind::Tv, "x", None).unwrap();
    assert_eq!(
        f.log.lock().unwrap()[0].body,
        r#"{"apikey":"k","pin":"123456"}"#
    );
}

#[test]
fn tvdb_reads_series_extended_with_best_scored_artwork() {
    let f = serve(tvdb_handler);
    let m = tvdb(&f).fetch(SearchKind::Tv, "121361").unwrap();
    assert_eq!(m.year, Some(2011));
    assert_eq!(m.runtime_secs, Some(57 * 60));
    assert_eq!(m.cast, vec!["Ines Varga"]);
    assert_eq!(
        m.poster_url.as_deref(),
        Some("https://art.example/poster-high.jpg")
    );
    assert_eq!(
        m.backdrop_url.as_deref(),
        Some("https://art.example/bg.jpg")
    );
}

#[test]
fn tvdb_episode_uses_the_season_type_in_the_path() {
    let f = serve(tvdb_handler);
    let e = tvdb(&f).episode("121361", 1, 1).unwrap();
    assert_eq!(e.title.as_deref(), Some("The First Frost"));
    assert!(
        f.lines()
            .iter()
            .any(|l| l.starts_with("GET /series/121361/episodes/default?season=1&episodeNumber=1"))
    );

    let f = serve(tvdb_handler);
    let t = tvdb(&f).with_season_type(SeasonType::Dvd);
    t.episode("121361", 1, 2).unwrap();
    assert!(f.lines().iter().any(|l| l.contains("/episodes/dvd?")));

    let f = serve(tvdb_handler);
    let t = tvdb(&f).with_season_type(SeasonType::Absolute);
    let r = t.episode("121361", 1, 2);
    assert!(r.is_ok());
    let l = f.lines();
    assert!(
        l.iter()
            .any(|l| l.starts_with("GET /series/121361/episodes/absolute?episodeNumber=2")),
        "{l:?}"
    );
}

#[test]
fn tvdb_refreshes_an_expired_token_once() {
    let logins = Arc::new(Mutex::new(0));
    let l = logins.clone();
    let f = serve(move |r| {
        if r.line.starts_with("POST /login") {
            let mut n = l.lock().unwrap();
            *n += 1;
            return ok(&format!(r#"{{"data":{{"token":"tok-{n}"}}}}"#));
        }
        let auth = r
            .headers
            .iter()
            .find(|(k, _)| k == "authorization")
            .map(|(_, v)| v.clone());
        if auth.as_deref() == Some("Bearer tok-1") {
            status(401)
        } else {
            ok(TVDB_SEARCH)
        }
    });
    let c = tvdb(&f)
        .search(SearchKind::Tv, "Crown of Ashes", None)
        .unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(*logins.lock().unwrap(), 2);
}

#[test]
fn tvdb_a_refused_key_is_unauthorised() {
    let f = serve(|_| status(401));
    assert_eq!(
        tvdb(&f).search(SearchKind::Tv, "x", None),
        Err(MetadataError::Unauthorised)
    );
}

#[test]
fn tvdb_maps_404_429_and_bad_json() {
    let f = serve(|r| {
        if r.line.starts_with("POST") {
            ok(LOGIN)
        } else if r.line.contains("/series/1/") {
            status(404)
        } else if r.line.contains("/series/2/") {
            Reply {
                status: 429,
                retry_after: Some(7),
                body: String::new(),
                delay: Duration::ZERO,
            }
        } else {
            ok("oops")
        }
    });
    let t = tvdb(&f);
    assert_eq!(t.fetch(SearchKind::Tv, "3"), Err(MetadataError::Malformed));
    assert_eq!(t.fetch(SearchKind::Tv, "1"), Err(MetadataError::NotFound));
    assert_eq!(
        t.fetch(SearchKind::Tv, "2"),
        Err(MetadataError::RateLimited {
            retry_after_secs: Some(7)
        })
    );
}

#[test]
fn tvdb_times_out_and_with_no_key_never_connects() {
    let f = serve(|_| Reply {
        status: 200,
        retry_after: None,
        body: LOGIN.into(),
        delay: Duration::from_secs(3),
    });
    let t = Tvdb::with_base(&f.base, "k", "", Duration::from_millis(300));
    assert_eq!(
        t.search(SearchKind::Tv, "x", None),
        Err(MetadataError::Timeout)
    );
    let g = serve(tvdb_handler);
    let t = Tvdb::with_base(&g.base, " ", "", Duration::from_secs(1));
    assert_eq!(
        t.search(SearchKind::Tv, "x", None),
        Err(MetadataError::NoKey)
    );
    assert!(g.lines().is_empty());
}

#[test]
fn no_error_text_or_debug_output_ever_carries_the_key() {
    const KEY: &str = "k3y-SECRET-9f8e7d6c";
    let f = serve(|r| {
        if r.line.contains("query=a401") {
            status(401)
        } else if r.line.contains("query=a404") {
            status(404)
        } else if r.line.contains("query=a429") {
            Reply {
                status: 429,
                retry_after: Some(3),
                body: String::new(),
                delay: Duration::ZERO,
            }
        } else if r.line.contains("query=a500") {
            status(500)
        } else if r.line.contains("query=abad") {
            ok("{broken")
        } else {
            Reply {
                status: 200,
                retry_after: None,
                body: "{}".into(),
                delay: Duration::from_secs(3),
            }
        }
    });
    let t = Tmdb::with_base(&f.base, KEY, "en-US", Duration::from_millis(400));
    let mut errors = Vec::new();
    for q in ["a401", "a404", "a429", "a500", "abad", "aslow"] {
        errors.push(t.search(SearchKind::Movie, q, None).unwrap_err());
    }
    let dead = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    let refused = Tmdb::with_base(&dead, KEY, "en-US", Duration::from_secs(10));
    errors.push(refused.search(SearchKind::Movie, "x", None).unwrap_err());
    errors.push(refused.fetch(SearchKind::Movie, "1").unwrap_err());
    errors.push(refused.test().unwrap_err());
    let bad_scheme = Tmdb::with_base("ht!tp://bad host", KEY, "en-US", Duration::from_millis(400));
    errors.push(bad_scheme.search(SearchKind::Movie, "x", None).unwrap_err());
    assert!(errors.len() >= 10);
    for e in &errors {
        assert!(!e.to_string().contains(KEY), "display leaked: {e}");
        assert!(!format!("{e:?}").contains(KEY), "debug leaked: {e:?}");
    }
    assert!(errors.contains(&MetadataError::Unauthorised));
    assert!(errors.contains(&MetadataError::NotFound));
    assert!(errors.contains(&MetadataError::Malformed));
    assert!(errors.contains(&MetadataError::Timeout));
    assert!(errors.contains(&MetadataError::Offline));
}

#[test]
fn the_scrubber_removes_a_key_even_when_it_is_url_encoded() {
    let s = tv_providers::metadata_glue::scrub_for_tests(
        "GET /x?api_key=a%20b&q=1 failed, key a b",
        "a b",
    );
    assert!(!s.contains("a%20b") && !s.contains("a b"), "{s}");
}

#[test]
fn nothing_connects_on_construction() {
    let f = serve(tmdb_handler);
    let _t = tmdb(&f);
    let _v = tvdb(&f);
    assert!(f.lines().is_empty());
}
