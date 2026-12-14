use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

use log::{Level, LevelFilter, Log, Metadata, Record};

pub const FILE_NAME: &str = "tvbench.log";
pub const ROTATE_BYTES: u64 = 4 * 1024 * 1024;
pub const KEEP_FILES: usize = 5;
pub const QUEUE_LINES: usize = 4096;
pub const FLUSH_EVERY: Duration = Duration::from_secs(1);
pub const OUR_CRATES: [&str; 6] = [
    "tvbench",
    "tv_app",
    "tv_core",
    "tv_providers",
    "tv_store",
    "tv_update",
];
pub const LEVELS: [&str; 3] = ["info", "debug", "trace"];
pub const FLOOD_KEYS: usize = 4;
pub const LINE_BYTES: usize = 160;
pub const COVER_SECS: u64 = 30 * 60;
pub const REPEATS_PER_SECOND: usize = (ROTATE_BYTES * (KEEP_FILES as u64 - 1)
    / (FLOOD_KEYS as u64 * LINE_BYTES as u64 * COVER_SECS))
    as usize;
const MAX_TRACKED: usize = 256;

pub enum Admit {
    Pass(Option<String>),
    Drop,
}

struct Window {
    started: Instant,
    passed: usize,
    held: u64,
    sample: String,
}

#[derive(Default)]
pub struct RepeatLimiter {
    windows: std::collections::HashMap<String, Window>,
}

fn repeat_key(target: &str, message: &str) -> String {
    let mut key = String::with_capacity(target.len() + message.len() + 1);
    key.push_str(target);
    key.push(' ');
    key.extend(message.chars().filter(|c| !c.is_ascii_digit()));
    key
}

impl RepeatLimiter {
    pub fn admit(&mut self, target: &str, message: &str, now: Instant) -> Admit {
        let key = repeat_key(target, message);
        if self.windows.len() >= MAX_TRACKED && !self.windows.contains_key(&key) {
            self.windows.retain(|_, w| {
                now.saturating_duration_since(w.started) < Duration::from_secs(1) || w.held > 0
            });
            if self.windows.len() >= MAX_TRACKED {
                self.windows.clear();
            }
        }
        let w = self.windows.entry(key).or_insert_with(|| Window {
            started: now,
            passed: 0,
            held: 0,
            sample: String::new(),
        });
        let mut note = None;
        if now.saturating_duration_since(w.started) >= Duration::from_secs(1) {
            if w.held > 0 {
                note = Some(format!(
                    "{} more like \"{}\" in the last second",
                    w.held, w.sample
                ));
            }
            w.started = now;
            w.passed = 0;
            w.held = 0;
        }
        if w.passed < REPEATS_PER_SECOND {
            w.passed += 1;
            return Admit::Pass(note);
        }
        w.held += 1;
        w.sample.clear();
        w.sample.push_str(message);
        Admit::Drop
    }
}

pub fn log_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("logs")
}

pub fn log_path(config_dir: &Path) -> PathBuf {
    log_dir(config_dir).join(FILE_NAME)
}

pub fn rotated_path(base: &Path, n: usize) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(format!(".{n}"));
    PathBuf::from(name)
}

pub fn files_oldest_first(config_dir: &Path) -> Vec<PathBuf> {
    let base = log_path(config_dir);
    let mut out: Vec<PathBuf> = (1..KEEP_FILES.max(2))
        .rev()
        .map(|n| rotated_path(&base, n))
        .filter(|p| p.exists())
        .collect();
    if base.exists() {
        out.push(base);
    }
    out
}

pub fn ours_at(level: &str) -> String {
    let mut spec = String::from("warn");
    for c in OUR_CRATES {
        spec.push_str(&format!(",{c}={level}"));
    }
    spec
}

pub fn filter_spec(rust_log: Option<&str>, trace: Option<&str>, saved: Option<&str>) -> String {
    let given = [rust_log, trace]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty());
    if let Some(s) = given {
        return s.to_string();
    }
    saved_spec(saved.unwrap_or("info"))
}

pub fn saved_spec(saved: &str) -> String {
    let s = saved.trim();
    if s.is_empty() {
        ours_at("info")
    } else if LEVELS.contains(&s) || s == "warn" || s == "error" {
        ours_at(s)
    } else {
        s.to_string()
    }
}

pub fn from_env_and(saved: Option<&str>) -> String {
    filter_spec(
        std::env::var("RUST_LOG").ok().as_deref(),
        std::env::var("TVBENCH_TRACE").ok().as_deref(),
        saved,
    )
}

pub fn env_overrides() -> bool {
    ["RUST_LOG", "TVBENCH_TRACE"]
        .iter()
        .any(|k| std::env::var(k).is_ok_and(|v| !v.trim().is_empty()))
}

pub fn timestamp(at: SystemTime) -> String {
    let t: chrono::DateTime<chrono::Utc> = at.into();
    t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub fn format_line(
    at: SystemTime,
    level: Level,
    target: &str,
    thread: &str,
    message: &str,
) -> String {
    format!(
        "{} {level} {target} [{thread}] {}\n",
        timestamp(at),
        tv_core::redact::redact(message)
    )
}

fn thread_label() -> String {
    let t = std::thread::current();
    match t.name() {
        Some(n) => n.to_string(),
        None => format!("{:?}", t.id()),
    }
}

pub fn format_record(record: &Record<'_>) -> String {
    format_line(
        SystemTime::now(),
        record.level(),
        record.target(),
        &thread_label(),
        &record.args().to_string(),
    )
}

pub trait LineWriter: Send {
    fn write_line(&mut self, line: &str);
    fn flush(&mut self);
}

pub struct RollingFile {
    path: PathBuf,
    max_bytes: u64,
    keep: usize,
    file: Option<BufWriter<File>>,
    size: u64,
}

impl RollingFile {
    pub fn open(path: &Path, max_bytes: u64, keep: usize) -> RollingFile {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut r = RollingFile {
            path: path.to_path_buf(),
            max_bytes: max_bytes.max(1),
            keep: keep.max(1),
            file: None,
            size: 0,
        };
        r.reopen();
        r
    }

    fn reopen(&mut self) {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.size = file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map(|m| m.len())
            .unwrap_or(0);
        self.file = file.map(|f| BufWriter::with_capacity(64 * 1024, f));
    }

    fn rotate(&mut self) {
        if let Some(mut f) = self.file.take() {
            let _ = f.flush();
        }
        if self.keep <= 1 {
            let _ = std::fs::remove_file(&self.path);
        } else {
            let _ = std::fs::remove_file(rotated_path(&self.path, self.keep - 1));
            for n in (1..self.keep - 1).rev() {
                let _ =
                    std::fs::rename(rotated_path(&self.path, n), rotated_path(&self.path, n + 1));
            }
            let _ = std::fs::rename(&self.path, rotated_path(&self.path, 1));
        }
        self.reopen();
    }
}

impl LineWriter for RollingFile {
    fn write_line(&mut self, line: &str) {
        let mut line = line;
        if line.len() as u64 > self.max_bytes {
            let mut end = self.max_bytes as usize;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            line = &line[..end];
        }
        if self.size > 0 && self.size + line.len() as u64 > self.max_bytes {
            self.rotate();
        }
        if let Some(f) = &mut self.file
            && f.write_all(line.as_bytes()).is_ok()
        {
            self.size += line.len() as u64;
        }
    }

    fn flush(&mut self) {
        if let Some(f) = &mut self.file {
            let _ = f.flush();
        }
    }
}

struct Entry {
    level: Level,
    line: String,
}

#[derive(Default)]
struct Queue {
    lines: VecDeque<Entry>,
    unreported: u64,
    dropped_total: u64,
    flush_asked: u64,
    flushed: u64,
    closed: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    done: Condvar,
}

pub struct FileSink {
    shared: Arc<Shared>,
    cap: usize,
    writer: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl FileSink {
    pub fn spawn(writer: Box<dyn LineWriter>, cap: usize) -> FileSink {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            wake: Condvar::new(),
            done: Condvar::new(),
        });
        let s = shared.clone();
        let handle = std::thread::Builder::new()
            .name("log-writer".into())
            .spawn(move || write_loop(&s, writer))
            .ok();
        FileSink {
            shared,
            cap: cap.max(4),
            writer: Mutex::new(handle),
        }
    }

    pub fn push(&self, level: Level, line: String) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        let len = q.lines.len();
        let shed_details = len >= self.cap * 3 / 4 && level >= Level::Debug;
        if len >= self.cap || shed_details {
            q.unreported += 1;
            q.dropped_total += 1;
            return;
        }
        q.lines.push_back(Entry { level, line });
        drop(q);
        if level <= Level::Warn || len == 0 {
            self.shared.wake.notify_one();
        }
    }

    pub fn dropped(&self) -> u64 {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dropped_total
    }

    pub fn flush_wait(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.flush_asked += 1;
        let want = q.flush_asked;
        self.shared.wake.notify_one();
        while q.flushed < want {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            q = self
                .shared
                .done
                .wait_timeout(q, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        true
    }

    pub fn close(&self) {
        self.shared
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .closed = true;
        self.shared.wake.notify_one();
        if let Some(h) = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = h.join();
        }
    }
}

impl Drop for FileSink {
    fn drop(&mut self) {
        self.close();
    }
}

fn write_loop(shared: &Shared, mut out: Box<dyn LineWriter>) {
    let mut last_flush = Instant::now();
    let mut dirty = false;
    loop {
        let (batch, dropped, asked, closed) = {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            if q.lines.is_empty() && !q.closed && q.flush_asked == q.flushed && q.unreported == 0 {
                let wait = if dirty {
                    FLUSH_EVERY.saturating_sub(last_flush.elapsed())
                } else {
                    FLUSH_EVERY
                };
                q = shared
                    .wake
                    .wait_timeout(q, wait.max(Duration::from_millis(1)))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            let batch: Vec<Entry> = q.lines.drain(..).collect();
            let dropped = std::mem::take(&mut q.unreported);
            (batch, dropped, q.flush_asked, q.closed)
        };
        let mut urgent = false;
        if dropped > 0 {
            out.write_line(&format_line(
                SystemTime::now(),
                Level::Warn,
                "tv_app::app_log",
                "log-writer",
                &format!("dropped {dropped} lines"),
            ));
            urgent = true;
        }
        for e in &batch {
            out.write_line(&e.line);
            urgent |= e.level <= Level::Warn;
        }
        dirty |= dropped > 0 || !batch.is_empty();
        let asked_flush = {
            let q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.flushed < asked
        };
        if dirty && (urgent || asked_flush || closed || last_flush.elapsed() >= FLUSH_EVERY) {
            out.flush();
            dirty = false;
            last_flush = Instant::now();
        }
        {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.flushed = q.flushed.max(asked);
            shared.done.notify_all();
            if closed && q.lines.is_empty() {
                break;
            }
        }
    }
    out.flush();
}

fn console_logger(spec: &str, target: Option<Box<dyn Write + Send>>) -> env_logger::Logger {
    let mut b = env_logger::Builder::new();
    b.parse_filters(spec)
        .write_style(env_logger::WriteStyle::Never)
        .format(|buf, record| buf.write_all(format_record(record).as_bytes()));
    match target {
        Some(t) => b.target(env_logger::Target::Pipe(t)),
        None => b.target(env_logger::Target::Stderr),
    };
    b.build()
}

pub struct TeeLogger {
    console: RwLock<env_logger::Logger>,
    spec: RwLock<String>,
    file: Option<FileSink>,
    path: Option<PathBuf>,
    console_on: bool,
    repeats: Mutex<RepeatLimiter>,
}

impl TeeLogger {
    pub fn new(spec: &str, file: Option<FileSink>, path: Option<PathBuf>) -> TeeLogger {
        TeeLogger {
            console: RwLock::new(console_logger(spec, None)),
            spec: RwLock::new(spec.to_string()),
            file,
            path,
            console_on: true,
            repeats: Mutex::default(),
        }
    }

    pub fn file_only(spec: &str, file: FileSink) -> TeeLogger {
        TeeLogger {
            console: RwLock::new(console_logger(spec, Some(Box::new(std::io::sink())))),
            spec: RwLock::new(spec.to_string()),
            file: Some(file),
            path: None,
            console_on: false,
            repeats: Mutex::default(),
        }
    }

    pub fn max_level(&self) -> LevelFilter {
        self.console
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .filter()
    }

    pub fn spec(&self) -> String {
        self.spec.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_spec(&self, spec: &str) {
        let target: Option<Box<dyn Write + Send>> = if self.console_on {
            None
        } else {
            Some(Box::new(std::io::sink()))
        };
        *self.console.write().unwrap_or_else(|e| e.into_inner()) = console_logger(spec, target);
        *self.spec.write().unwrap_or_else(|e| e.into_inner()) = spec.to_string();
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn dropped(&self) -> u64 {
        self.file.as_ref().map(FileSink::dropped).unwrap_or(0)
    }

    pub fn flush_wait(&self, timeout: Duration) -> bool {
        self.file.as_ref().is_none_or(|f| f.flush_wait(timeout))
    }

    fn emit_note(
        &self,
        console: &env_logger::Logger,
        like: &Record<'_>,
        args: std::fmt::Arguments<'_>,
    ) {
        let held = Record::builder()
            .level(like.level())
            .target(like.target())
            .args(args)
            .build();
        if self.console_on {
            console.log(&held);
        }
        if let Some(f) = &self.file {
            f.push(like.level(), format_record(&held));
        }
    }
}

impl Log for TeeLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.console
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .enabled(metadata)
    }

    fn log(&self, record: &Record<'_>) {
        let console = self.console.read().unwrap_or_else(|e| e.into_inner());
        if !console.matches(record) {
            return;
        }
        let message = record.args().to_string();
        let admitted = self
            .repeats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .admit(record.target(), &message, Instant::now());
        let note = match admitted {
            Admit::Drop => return,
            Admit::Pass(note) => note,
        };
        if let Some(note) = &note {
            self.emit_note(&console, record, format_args!("{note}"));
        }
        if self.console_on {
            console.log(record);
        }
        drop(console);
        if let Some(f) = &self.file {
            f.push(record.level(), format_record(record));
        }
    }

    fn flush(&self) {
        self.console
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .flush();
        self.flush_wait(Duration::from_secs(2));
    }
}

static GLOBAL: OnceLock<&'static TeeLogger> = OnceLock::new();

pub fn global() -> Option<&'static TeeLogger> {
    GLOBAL.get().copied()
}

pub fn install(logger: TeeLogger) -> Option<&'static TeeLogger> {
    let leaked: &'static TeeLogger = Box::leak(Box::new(logger));
    if log::set_logger(leaked).is_err() {
        return None;
    }
    log::set_max_level(leaked.max_level());
    let _ = GLOBAL.set(leaked);
    Some(leaked)
}

pub fn saved_level(config_dir: &Path) -> Option<String> {
    if !config_dir.join("config.db").exists() {
        return None;
    }
    let store = tv_core::store::config_store(config_dir).ok()?;
    Some(store.setting(&tv_store::settings::LOG_LEVEL))
}

pub fn init_console() -> Option<&'static TeeLogger> {
    let spec = if env_overrides() {
        from_env_and(None)
    } else {
        "warn".to_string()
    };
    install(TeeLogger::new(&spec, None, None))
}

pub fn init(config_dir: &Path) -> Option<&'static TeeLogger> {
    let path = log_path(config_dir);
    let sink = FileSink::spawn(
        Box::new(RollingFile::open(&path, ROTATE_BYTES, KEEP_FILES)),
        QUEUE_LINES,
    );
    let logger = install(TeeLogger::new(&from_env_and(None), Some(sink), Some(path)))?;
    if !env_overrides()
        && let Some(saved) = saved_level(config_dir)
    {
        set_saved_level(&saved);
    }
    Some(logger)
}

pub fn set_saved_level(level: &str) {
    if env_overrides() {
        return;
    }
    if let Some(l) = global() {
        l.set_spec(&saved_spec(level));
        log::set_max_level(l.max_level());
        log::info!("log filter now {}", l.spec());
    }
}

pub fn flush() {
    if let Some(l) = global() {
        l.flush_wait(Duration::from_secs(2));
    }
}

pub fn current_path() -> Option<PathBuf> {
    global().and_then(|l| l.path().map(Path::to_path_buf))
}

pub fn git_sha() -> &'static str {
    option_env!("TVBENCH_GIT_SHA").unwrap_or("unknown")
}

pub fn os_release() -> String {
    let pretty = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|v| v.trim_matches('"').to_string())
        });
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|k| k.trim().to_string());
    match (pretty, kernel) {
        (Some(p), Some(k)) => format!("{p}, kernel {k}"),
        (Some(p), None) => p,
        (None, Some(k)) => format!("kernel {k}"),
        (None, None) => "unknown".into(),
    }
}

pub fn startup_lines(config_dir: &Path, data_dir: &Path) -> Vec<String> {
    vec![
        format!("{} starting", crate::about::banner()),
        format!(
            "platform {} {}, {}, {} cpus",
            std::env::consts::OS,
            std::env::consts::ARCH,
            os_release(),
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        ),
        format!("config dir {}", config_dir.display()),
        format!("data dir {}", data_dir.display()),
        format!(
            "log filter {}",
            global()
                .map(TeeLogger::spec)
                .unwrap_or_else(|| "none".into())
        ),
    ]
}

pub fn log_startup(config_dir: &Path, data_dir: &Path) {
    for line in startup_lines(config_dir, data_dir) {
        log::info!("{line}");
    }
}

pub fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(n);
    let mut out = lines[from..].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

pub fn read_all(config_dir: &Path) -> String {
    let mut out = String::new();
    for p in files_oldest_first(config_dir) {
        if let Ok(bytes) = std::fs::read(&p) {
            out.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    out
}

pub fn export(config_dir: &Path) -> String {
    let mut out = String::new();
    for p in files_oldest_first(config_dir) {
        if let Ok(bytes) = std::fs::read(&p) {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            out.push_str(&format!("==> {name} <==\n"));
            for line in String::from_utf8_lossy(&bytes).lines() {
                out.push_str(&tv_core::redact::redact(line));
                out.push('\n');
            }
        }
    }
    out
}

pub fn last_lines(config_dir: &Path, n: usize) -> Vec<String> {
    tail(&read_all(config_dir), n)
        .lines()
        .map(tv_core::redact::redact)
        .collect()
}

pub fn total_bytes(config_dir: &Path) -> u64 {
    files_oldest_first(config_dir)
        .iter()
        .filter_map(|p| p.metadata().ok())
        .map(|m| m.len())
        .sum()
}
