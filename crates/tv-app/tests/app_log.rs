use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime};

use log::{Level, Log, Record};
use tv_app::app_log::{self, FileSink, LineWriter, RollingFile, TeeLogger};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-applog-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[derive(Clone, Default)]
struct Recorder {
    lines: Arc<Mutex<Vec<String>>>,
    flushes: Arc<Mutex<Vec<(Instant, usize)>>>,
}

impl LineWriter for Recorder {
    fn write_line(&mut self, line: &str) {
        self.lines.lock().unwrap().push(line.to_string());
    }

    fn flush(&mut self) {
        let n = self.lines.lock().unwrap().len();
        self.flushes.lock().unwrap().push((Instant::now(), n));
    }
}

struct Blocked {
    gate: mpsc::Receiver<()>,
    inner: Recorder,
    opened: bool,
}

impl LineWriter for Blocked {
    fn write_line(&mut self, line: &str) {
        if !self.opened {
            let _ = self.gate.recv();
            self.opened = true;
        }
        self.inner.write_line(line);
    }

    fn flush(&mut self) {
        self.inner.flush();
    }
}

fn record<'a>(level: Level, target: &'a str, args: std::fmt::Arguments<'a>) -> Record<'a> {
    Record::builder().level(level).target(target).args(args).build()
}

#[test]
fn a_line_is_utc_millis_level_target_thread_message() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_millis(1_797_098_591_123);
    let line = app_log::format_line(at, Level::Info, "tv_app::playback", "main", "first frame");
    assert_eq!(line, "2026-12-12T18:03:11.123Z INFO tv_app::playback [main] first frame\n");
    assert!(!line.contains('\x1b'));
}

#[test]
fn a_line_hides_tokens_in_urls() {
    let line = app_log::format_line(
        SystemTime::UNIX_EPOCH,
        Level::Warn,
        "tv_providers::jellyfin",
        "w",
        "GET https://jf.lan/Items?api_key=CANARY42 failed",
    );
    assert!(line.ends_with("GET https://jf.lan/Items?api_key=* failed\n"), "{line}");
}

#[test]
fn rotation_keeps_k_files_and_none_passes_n_bytes() {
    let dir = scratch("rotate");
    let path = dir.join("tvbench.log");
    let (n, k) = (300u64, 3usize);
    let mut f = RollingFile::open(&path, n, k);
    for i in 0..500 {
        f.write_line(&format!("line {i:05} {}\n", "x".repeat(i % 40)));
    }
    f.flush();
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    assert_eq!(files.len(), k, "{files:?}");
    for p in &files {
        let len = p.metadata().unwrap().len();
        assert!(len <= n, "{} is {len} bytes", p.display());
        assert!(len > 0);
    }
    let newest = std::fs::read_to_string(&path).unwrap();
    assert!(newest.contains("line 00499"));
    let oldest = std::fs::read_to_string(app_log::rotated_path(&path, k - 1)).unwrap();
    assert!(!oldest.contains("line 00499"));
}

#[test]
fn a_line_longer_than_the_limit_is_cut_not_written_past_it() {
    let dir = scratch("long");
    let path = dir.join("tvbench.log");
    let mut f = RollingFile::open(&path, 64, 2);
    f.write_line(&format!("{}\n", "é".repeat(100)));
    f.flush();
    assert!(path.metadata().unwrap().len() <= 64);
}

#[test]
fn the_writer_flushes_at_once_on_error_and_within_a_second_otherwise() {
    let rec = Recorder::default();
    let sink = FileSink::spawn(Box::new(rec.clone()), 64);
    sink.push(Level::Info, "quiet\n".into());
    std::thread::sleep(Duration::from_millis(150));
    let before = rec.flushes.lock().unwrap().iter().filter(|(_, n)| *n >= 1).count();
    assert_eq!(before, 0, "an info line alone waits for the timer");
    let at = Instant::now();
    sink.push(Level::Error, "broken\n".into());
    let deadline = at + Duration::from_millis(500);
    loop {
        if rec.flushes.lock().unwrap().iter().any(|(_, n)| *n >= 2) {
            break;
        }
        assert!(Instant::now() < deadline, "error line was not flushed promptly");
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("error flushed after {:?}", at.elapsed());
    sink.push(Level::Info, "later\n".into());
    let at = Instant::now();
    loop {
        if rec.flushes.lock().unwrap().iter().any(|(_, n)| *n >= 3) {
            break;
        }
        assert!(at.elapsed() < app_log::FLUSH_EVERY * 2, "info line never flushed");
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("info flushed after {:?}", at.elapsed());
}

#[test]
fn a_blocked_writer_never_stalls_the_caller_and_drops_details_first() {
    let (open, gate) = mpsc::channel();
    let rec = Recorder::default();
    let cap = 64;
    let sink = FileSink::spawn(
        Box::new(Blocked {
            gate,
            inner: rec.clone(),
            opened: false,
        }),
        cap,
    );
    let at = Instant::now();
    for i in 0..10_000 {
        sink.push(Level::Debug, format!("detail {i}\n"));
    }
    for i in 0..cap / 4 {
        sink.push(Level::Warn, format!("warning {i}\n"));
    }
    let spent = at.elapsed();
    println!("{} pushes against a blocked writer took {spent:?}", 10_000 + cap / 4);
    assert!(spent < Duration::from_millis(500));
    assert!(sink.dropped() > 9_000, "dropped {}", sink.dropped());
    open.send(()).unwrap();
    assert!(sink.flush_wait(Duration::from_secs(5)));
    let lines = rec.lines.lock().unwrap().clone();
    let warnings = lines.iter().filter(|l| l.starts_with("warning")).count();
    assert_eq!(warnings, cap / 4, "warnings are kept while details are shed");
    let note = lines.iter().find(|l| l.contains("dropped ")).expect("a dropped line");
    assert!(note.contains(" WARN "), "{note}");
    println!("{}", note.trim_end());
}

#[test]
fn the_file_level_follows_the_saved_setting() {
    let rec = Recorder::default();
    let logger = TeeLogger::file_only(&app_log::saved_spec("info"), FileSink::spawn(Box::new(rec.clone()), 64));
    logger.log(&record(Level::Debug, "tv_app::nav", format_args!("hidden at info")));
    logger.log(&record(Level::Info, "tv_app::nav", format_args!("shown at info")));
    logger.log(&record(Level::Info, "wgpu_core::device", format_args!("dependency chatter")));
    logger.set_spec(&app_log::saved_spec("debug"));
    logger.log(&record(Level::Debug, "tv_core::scan", format_args!("shown at debug")));
    logger.log(&record(Level::Trace, "tv_core::scan", format_args!("hidden at debug")));
    assert!(logger.flush_wait(Duration::from_secs(2)));
    let text = rec.lines.lock().unwrap().join("");
    assert!(text.contains("shown at info"));
    assert!(text.contains("shown at debug"));
    assert!(!text.contains("hidden at"), "{text}");
    assert!(!text.contains("dependency chatter"));
}

#[test]
fn a_message_repeated_with_new_numbers_is_held_to_the_rate_and_counted() {
    let n = app_log::REPEATS_PER_SECOND;
    let mut limit = app_log::RepeatLimiter::default();
    let t0 = Instant::now();
    let mut passed = 0;
    for i in 0..1000u32 {
        let at = t0 + Duration::from_micros(i as u64 * 900);
        let msg = format!("Buffer underrun #{i} at t={}ms", 1_797_024_628_055u64 + i as u64);
        if let app_log::Admit::Pass(None) = limit.admit("lumina_video_core::sync_metrics", &msg, at) {
            passed += 1;
        }
    }
    assert_eq!(passed, n);
    assert!(matches!(limit.admit("tv_app::playback", "first frame after 5394 ms", t0), app_log::Admit::Pass(None)));
    let next = t0 + Duration::from_millis(1000);
    match limit.admit("lumina_video_core::sync_metrics", "Buffer underrun #1000 at t=1ms", next) {
        app_log::Admit::Pass(Some(note)) => {
            assert!(note.contains(&format!("{} more", 1000 - n)), "{note}");
            assert!(note.contains("Buffer underrun"), "{note}");
        }
        _ => panic!("the first line of the next second passes with the count"),
    }
}

#[test]
fn the_repeat_rate_keeps_thirty_minutes_in_the_file_budget() {
    let budget = app_log::ROTATE_BYTES * (app_log::KEEP_FILES as u64 - 1);
    let flood = app_log::REPEATS_PER_SECOND as u64
        * app_log::FLOOD_KEYS as u64
        * app_log::LINE_BYTES as u64
        * app_log::COVER_SECS;
    assert!(flood <= budget, "{flood} > {budget}");
    const { assert!(app_log::REPEATS_PER_SECOND >= 1) };
}

#[test]
fn the_logger_writes_a_flood_as_a_few_lines_and_a_count() {
    let rec = Recorder::default();
    let logger = TeeLogger::file_only(&app_log::saved_spec("info"), FileSink::spawn(Box::new(rec.clone()), 4096));
    for i in 0..2000 {
        logger.log(&record(Level::Warn, "lumina_video_core::sync_metrics", format_args!("Decode stall #{i} (total stalls: {i})")));
    }
    assert!(logger.flush_wait(Duration::from_secs(2)));
    let lines = rec.lines.lock().unwrap().len();
    assert!(lines <= app_log::REPEATS_PER_SECOND * 2 + 2, "{lines} lines");
}

#[test]
fn rust_log_wins_then_tvbench_trace_then_the_setting() {
    assert_eq!(app_log::filter_spec(Some("tv_app=debug"), Some("trace"), Some("info")), "tv_app=debug");
    assert_eq!(app_log::filter_spec(None, Some("trace"), Some("info")), "trace");
    assert_eq!(app_log::filter_spec(Some(" "), None, Some("debug")), app_log::ours_at("debug"));
    assert_eq!(app_log::filter_spec(None, None, None), app_log::ours_at("info"));
    assert!(app_log::ours_at("info").starts_with("warn,"));
    assert!(app_log::ours_at("info").contains("tv_providers=info"));
}

struct Global {
    path: PathBuf,
    refresh_ms: f64,
}

fn global() -> &'static Global {
    static G: OnceLock<Global> = OnceLock::new();
    G.get_or_init(|| {
        let dir = scratch("global");
        let path = dir.join("logs").join(app_log::FILE_NAME);
        let sink = FileSink::spawn(Box::new(RollingFile::open(&path, app_log::ROTATE_BYTES, 2)), app_log::QUEUE_LINES);
        app_log::install(TeeLogger::file_only(&app_log::ours_at("info"), sink)).expect("one logger");
        Global { path, refresh_ms: 1000.0 / 60.0 }
    })
}

#[test]
fn the_disabled_trace_path_costs_nothing_against_the_frame_budget() {
    let g = global();
    let n = 100_000;
    let at = Instant::now();
    for i in 0..n {
        log::trace!("frame {i} pts {}", i * 2);
    }
    let disabled = at.elapsed();
    let at = Instant::now();
    for i in 0..1000 {
        log::info!(target: "tv_app::bench", "enabled line {}", line_name(i));
    }
    let enabled = at.elapsed();
    let per_disabled_ns = disabled.as_nanos() as f64 / n as f64;
    let per_enabled_us = enabled.as_secs_f64() * 1e6 / 1000.0;
    println!(
        "disabled: {n} trace calls in {:.3} ms ({per_disabled_ns:.2} ns each); enabled: 1000 info lines in {:.3} ms ({per_enabled_us:.2} us each); frame budget {:.2} ms",
        disabled.as_secs_f64() * 1000.0,
        enabled.as_secs_f64() * 1000.0,
        g.refresh_ms
    );
    assert!(disabled.as_secs_f64() * 1000.0 < g.refresh_ms);
    app_log::flush();
    let text = std::fs::read_to_string(&g.path).unwrap();
    assert!(!text.contains("frame 1 pts"));
    assert!(text.contains(&format!("enabled line {}", line_name(999))));
}

fn line_name(i: u32) -> String {
    i.to_string().chars().map(|c| (b'a' + c.to_digit(10).unwrap() as u8) as char).collect()
}

const CHILD: &str = "TVB_APPLOG_PANIC_CHILD";

#[test]
fn panic_child() {
    let Ok(dir) = std::env::var(CHILD) else { return };
    let dir = Path::new(&dir);
    app_log::init(dir).expect("logger");
    tv_app::diag::install_panic_hook(None);
    log::info!(target: "tv_app::child", "child up");
    let v: Option<u8> = std::env::var("TVB_APPLOG_NEVER_SET").ok().map(|_| 1);
    v.expect("tuner lock lost in child");
}

#[test]
fn the_panic_hook_writes_the_panic_to_the_log_file() {
    let dir = scratch("panic");
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "panic_child", "--nocapture", "--test-threads=1"])
        .env(CHILD, &dir)
        .env("TVBENCH_CONFIG_DIR", &dir)
        .env_remove("RUST_LOG")
        .env_remove("TVBENCH_TRACE")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let text = std::fs::read_to_string(app_log::log_path(&dir)).unwrap();
    assert!(text.contains("child up"), "{text}");
    assert!(text.contains(" ERROR "), "{text}");
    assert!(text.contains("tuner lock lost in child"), "{text}");
    assert!(text.contains("app_log.rs"), "place missing: {text}");
    assert!(text.contains("app_log::panic_child"), "backtrace missing: {text}");
    std::io::stdout().write_all(text.lines().take(3).collect::<Vec<_>>().join("\n").as_bytes()).unwrap();
}
