use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::Reading;
use super::progress::{Board, FoundService, Phase};
use super::scan::Watch;

pub struct ScanControl {
    pub generation: u64,
    pub source: String,
    pub cancel: AtomicBool,
    pub done: AtomicU32,
    pub total: AtomicU32,
    pub found: AtomicU32,
    pub label: Mutex<String>,
    pub lines: Mutex<Arc<Vec<(u32, String)>>>,
    pub error: Mutex<Option<String>>,
    pub error_detail: Mutex<Option<String>>,
    pub board: Mutex<Board>,
    pub rev: AtomicU32,
    started: Instant,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanView {
    pub generation: u64,
    pub running: bool,
    pub phase: Phase,
    pub done: u32,
    pub total: u32,
    pub found: u32,
    pub label: String,
    pub lines: Arc<Vec<(u32, String)>>,
    pub error: Option<String>,
    pub error_detail: Option<String>,
    pub board: Board,
    pub rev: u32,
    pub now_ms: u64,
}

impl ScanControl {
    fn new(generation: u64, source: &str, phase: Phase, lock_wait: Duration) -> ScanControl {
        let mut board = Board::new(0, lock_wait.as_millis() as u64);
        board.phase = phase;
        ScanControl {
            generation,
            source: source.to_string(),
            cancel: AtomicBool::new(false),
            done: AtomicU32::new(0),
            total: AtomicU32::new(0),
            found: AtomicU32::new(0),
            label: Mutex::new(String::new()),
            lines: Mutex::new(Arc::new(Vec::new())),
            error: Mutex::new(None),
            error_detail: Mutex::new(None),
            board: Mutex::new(board),
            rev: AtomicU32::new(0),
            started: Instant::now(),
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn bump(&self) {
        self.rev.fetch_add(1, Ordering::SeqCst);
    }

    pub fn phase(&self) -> Phase {
        self.board.lock().unwrap().phase
    }

    pub fn running(&self) -> bool {
        self.phase().live()
    }

    pub fn set_phase(&self, phase: Phase) {
        self.board.lock().unwrap().phase = phase;
        self.bump();
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let mut b = self.board.lock().unwrap();
        if b.phase.live() {
            b.phase = Phase::Stopping;
        }
        drop(b);
        self.bump();
    }

    pub fn fail(&self, plain: String, technical: Option<String>) {
        *self.error.lock().unwrap() = Some(plain);
        *self.error_detail.lock().unwrap() = technical;
        self.set_phase(Phase::Failed);
    }

    pub fn view(&self) -> ScanView {
        let board = self.board.lock().unwrap().clone();
        ScanView {
            generation: self.generation,
            running: board.phase.live(),
            phase: board.phase,
            done: self.done.load(Ordering::SeqCst),
            total: self.total.load(Ordering::SeqCst),
            found: self.found.load(Ordering::SeqCst),
            label: self.label.lock().unwrap().clone(),
            lines: self.lines.lock().unwrap().clone(),
            error: self.error.lock().unwrap().clone(),
            error_detail: self.error_detail.lock().unwrap().clone(),
            board,
            rev: self.rev.load(Ordering::SeqCst),
            now_ms: self.now_ms(),
        }
    }
}

pub struct BoardWatch<'a> {
    pub ctl: &'a ScanControl,
}

impl Watch for BoardWatch<'_> {
    fn signal(&mut self, reading: Option<Reading>) {
        let now = self.ctl.now_ms();
        if self.ctl.board.lock().unwrap().signal(reading, now) {
            self.ctl.bump();
        }
    }

    fn services(&mut self, list: Vec<FoundService>) {
        if self.ctl.board.lock().unwrap().services(list) {
            self.ctl.bump();
        }
    }
}

static CURRENT: Mutex<Option<Arc<ScanControl>>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub enum Claimed {
    New(Arc<ScanControl>),
    Running(Arc<ScanControl>),
}

pub fn claim_scan(source: &str, lock_wait: Duration) -> Claimed {
    let mut g = CURRENT.lock().unwrap();
    if let Some(c) = g.as_ref()
        && c.running()
    {
        return Claimed::Running(c.clone());
    }
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let c = Arc::new(ScanControl::new(
        generation,
        source,
        Phase::Starting,
        lock_wait,
    ));
    *g = Some(c.clone());
    Claimed::New(c)
}

pub fn already_running(other: &ScanControl) -> String {
    format!(
        "A channel scan of {} is already running. Stop it first",
        other.source
    )
}

pub fn control() -> Arc<ScanControl> {
    let mut g = CURRENT.lock().unwrap();
    g.get_or_insert_with(|| Arc::new(ScanControl::new(0, "", Phase::Idle, Duration::ZERO)))
        .clone()
}

pub fn cancel_scan() {
    control().stop();
}

pub fn scan_view() -> ScanView {
    control().view()
}

pub fn scan_rev() -> u32 {
    control().rev.load(Ordering::SeqCst)
}
