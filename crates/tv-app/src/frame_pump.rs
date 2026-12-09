use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::mpsc::{Receiver, RecvError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub enum Acquired<F> {
    Frame(F),
    Outdated,
    Retry,
}

pub trait FrameSurface: Send + 'static {
    type Frame: Send + 'static;
    type Config: Clone + Send + 'static;
    fn acquire(&mut self) -> Acquired<Self::Frame>;
    fn configure(&mut self, config: &Self::Config);
    fn present(&mut self, frame: Self::Frame);
}

pub struct Ready<F> {
    pub frame: F,
    pub waited: Duration,
    generation: u64,
}

enum Msg<C, F> {
    Configure(C, u64),
    Present(F),
    Want,
    Stop,
}

struct Shared<F> {
    slot: Mutex<Option<Ready<F>>>,
    generation: AtomicU64,
}

pub struct FramePump<S: FrameSurface> {
    tx: Sender<Msg<S::Config, S::Frame>>,
    shared: Arc<Shared<S::Frame>>,
    worker: Option<JoinHandle<()>>,
}

struct Worker<S: FrameSurface> {
    surface: S,
    rx: Receiver<Msg<S::Config, S::Frame>>,
    shared: Arc<Shared<S::Frame>>,
    notify: Box<dyn Fn() + Send>,
    config: Option<S::Config>,
    applied: u64,
    held: bool,
    wanted: Option<Instant>,
}

impl<S: FrameSurface> Worker<S> {
    fn handle(&mut self, msg: Msg<S::Config, S::Frame>) -> bool {
        match msg {
            Msg::Stop => return false,
            Msg::Configure(c, generation) => {
                self.shared.slot.lock().unwrap().take();
                self.held = false;
                self.surface.configure(&c);
                self.config = Some(c);
                self.applied = generation;
            }
            Msg::Present(frame) => {
                self.held = false;
                self.surface.present(frame);
            }
            Msg::Want => {
                if !self.held {
                    self.wanted.get_or_insert_with(Instant::now);
                }
            }
        }
        true
    }

    fn run(mut self) {
        loop {
            while let Ok(msg) = self.rx.try_recv() {
                if !self.handle(msg) {
                    return;
                }
            }
            let Some(since) = self.wanted else {
                match self.rx.recv() {
                    Ok(msg) => {
                        if !self.handle(msg) {
                            return;
                        }
                        continue;
                    }
                    Err(RecvError) => return,
                }
            };
            match self.surface.acquire() {
                Acquired::Frame(frame) => {
                    let waited = since.elapsed();
                    self.wanted = None;
                    self.held = true;
                    *self.shared.slot.lock().unwrap() = Some(Ready {
                        frame,
                        waited,
                        generation: self.applied,
                    });
                    (self.notify)();
                }
                Acquired::Outdated => {
                    if let Some(c) = self.config.clone() {
                        self.surface.configure(&c);
                    }
                }
                Acquired::Retry => std::thread::sleep(Duration::from_millis(8)),
            }
        }
    }
}

impl<S: FrameSurface> FramePump<S> {
    pub fn spawn(surface: S, notify: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared {
            slot: Mutex::new(None),
            generation: AtomicU64::new(0),
        });
        let worker = Worker {
            surface,
            rx,
            shared: shared.clone(),
            notify: Box::new(notify),
            config: None,
            applied: 0,
            held: false,
            wanted: None,
        };
        let handle = std::thread::Builder::new()
            .name("frame-pump".into())
            .spawn(move || worker.run())
            .expect("frame pump thread");
        Self {
            tx,
            shared,
            worker: Some(handle),
        }
    }

    pub fn configure(&self, config: S::Config) {
        let generation = self.shared.generation.fetch_add(1, AtomicOrdering::SeqCst) + 1;
        let _ = self.tx.send(Msg::Configure(config, generation));
    }

    pub fn present(&self, frame: S::Frame) {
        let _ = self.tx.send(Msg::Present(frame));
    }

    pub fn want_frame(&self) {
        let _ = self.tx.send(Msg::Want);
    }

    pub fn take(&self) -> Option<Ready<S::Frame>> {
        let mut slot = self.shared.slot.lock().unwrap();
        let current = self.shared.generation.load(AtomicOrdering::SeqCst);
        if slot.as_ref()?.generation != current {
            return None;
        }
        slot.take()
    }
}

impl<S: FrameSurface> Drop for FramePump<S> {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        self.worker.take();
    }
}

pub struct GpuBusy {
    waits: VecDeque<f32>,
    over: u32,
    shown: bool,
}

const WINDOW_MS: f32 = 400.0;
const OVER_FACTOR: f32 = 1.5;

impl Default for GpuBusy {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuBusy {
    pub fn new() -> Self {
        Self {
            waits: VecDeque::new(),
            over: 0,
            shown: false,
        }
    }

    pub fn frames_needed(interval_ms: f32) -> u32 {
        ((WINDOW_MS / interval_ms.max(1.0)).ceil() as u32).clamp(3, 60)
    }

    pub fn note(&mut self, waited_ms: f32, interval_ms: f32) -> Option<String> {
        self.waits.push_back(waited_ms);
        if self.waits.len() > 120 {
            self.waits.pop_front();
        }
        if waited_ms > interval_ms * OVER_FACTOR {
            self.over += 1;
        } else {
            self.over = 0;
            self.shown = false;
        }
        let need = Self::frames_needed(interval_ms);
        if self.over >= need && !self.shown {
            self.shown = true;
            return Some(format!(
                "GPU busy: {} frames in a row waited over {:.0} ms for the display ({:.0} ms last)",
                need,
                interval_ms * OVER_FACTOR,
                waited_ms
            ));
        }
        None
    }

    pub fn median_wait_ms(&self) -> f32 {
        let mut v: Vec<f32> = self.waits.iter().copied().collect();
        if v.is_empty() {
            return 0.0;
        }
        v.sort_by(|a, b| a.total_cmp(b));
        v[v.len() / 2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Stalled {
        stall: Duration,
        next: u32,
        configured: Arc<Mutex<Vec<u32>>>,
        acquired: Arc<AtomicU32>,
    }

    impl FrameSurface for Stalled {
        type Frame = u32;
        type Config = u32;
        fn acquire(&mut self) -> Acquired<u32> {
            std::thread::sleep(self.stall);
            self.next += 1;
            self.acquired.fetch_add(1, Ordering::SeqCst);
            Acquired::Frame(self.next)
        }
        fn configure(&mut self, config: &u32) {
            self.configured.lock().unwrap().push(*config);
        }
        fn present(&mut self, _frame: u32) {}
    }

    fn stalled(ms: u64) -> (FramePump<Stalled>, Arc<Mutex<Vec<u32>>>, Arc<AtomicU32>) {
        let configured = Arc::new(Mutex::new(Vec::new()));
        let acquired = Arc::new(AtomicU32::new(0));
        let pump = FramePump::spawn(
            Stalled {
                stall: Duration::from_millis(ms),
                next: 0,
                configured: configured.clone(),
                acquired: acquired.clone(),
            },
            || {},
        );
        (pump, configured, acquired)
    }

    #[test]
    fn the_event_loop_answers_while_the_surface_acquire_blocks_for_seconds() {
        let (pump, _, _) = stalled(3000);
        pump.want_frame();
        let started = Instant::now();
        let mut answered = 0;
        for _ in 0..50 {
            let t = Instant::now();
            assert!(pump.take().is_none());
            pump.configure(1);
            answered += 1;
            assert!(t.elapsed() < Duration::from_millis(16));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(answered, 50);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_frame_arrives_when_the_stall_ends_and_reports_its_wait() {
        let (pump, _, _) = stalled(60);
        pump.want_frame();
        let t = Instant::now();
        let ready = loop {
            if let Some(r) = pump.take() {
                break r;
            }
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(ready.frame, 1);
        assert!(ready.waited >= Duration::from_millis(55));
        assert!(pump.take().is_none());
    }

    #[test]
    fn frames_are_not_queued_while_the_main_side_is_slow() {
        let (pump, _, acquired) = stalled(5);
        pump.want_frame();
        pump.want_frame();
        pump.want_frame();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(acquired.load(Ordering::SeqCst), 1);
        assert_eq!(pump.take().unwrap().frame, 1);
    }

    #[test]
    fn a_resize_during_a_stall_is_applied_in_order_and_drops_the_stale_frame() {
        let (pump, configured, _) = stalled(100);
        pump.want_frame();
        pump.configure(10);
        pump.configure(20);
        let t = Instant::now();
        while configured.lock().unwrap().len() < 2 {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*configured.lock().unwrap(), vec![10, 20]);
        pump.configure(30);
        std::thread::sleep(Duration::from_millis(50));
        assert!(pump.take().is_none());
    }

    #[test]
    fn gpu_busy_needs_consecutive_slow_frames_derived_from_the_refresh() {
        assert_eq!(GpuBusy::frames_needed(16.7), 24);
        assert_eq!(GpuBusy::frames_needed(8.3), 49);
        assert_eq!(GpuBusy::frames_needed(500.0), 3);
        let mut b = GpuBusy::new();
        let mut hint = None;
        for _ in 0..23 {
            hint = hint.or(b.note(40.0, 16.7));
        }
        assert!(hint.is_none());
        let h = b.note(40.0, 16.7).unwrap();
        assert!(h.contains("24 frames"));
        assert!(b.note(40.0, 16.7).is_none());
        b.note(10.0, 16.7);
        for _ in 0..23 {
            assert!(b.note(40.0, 16.7).is_none());
        }
        assert!(b.note(40.0, 16.7).is_some());
        assert!(b.median_wait_ms() > 0.0);
    }
}
