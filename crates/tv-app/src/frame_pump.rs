use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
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
    want_queued: AtomicBool,
    queued: AtomicU64,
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
                self.wanted.get_or_insert_with(Instant::now);
            }
            Msg::Present(frame) => {
                self.held = false;
                self.surface.present(frame);
            }
            Msg::Want => {
                self.shared.want_queued.store(false, AtomicOrdering::SeqCst);
                self.shared.queued.fetch_sub(1, AtomicOrdering::SeqCst);
                if !self.held {
                    self.wanted.get_or_insert_with(Instant::now);
                }
            }
        }
        true
    }

    fn run_and_release(mut self) {
        self.run();
        self.shared.slot.lock().unwrap().take();
        while self.rx.try_recv().is_ok() {}
        drop(self.surface);
    }

    fn run(&mut self) {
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
                    log::info!("surface outdated, reconfiguring");
                    if let Some(c) = self.config.clone() {
                        self.surface.configure(&c);
                    }
                }
                Acquired::Retry => {
                    log::trace!(
                        "surface acquire timed out after {} ms",
                        since.elapsed().as_millis()
                    );
                    std::thread::sleep(Duration::from_millis(8))
                }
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
            want_queued: AtomicBool::new(false),
            queued: AtomicU64::new(0),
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
            .spawn(move || worker.run_and_release())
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
        if self.shared.want_queued.swap(true, AtomicOrdering::SeqCst) {
            return;
        }
        self.shared.queued.fetch_add(1, AtomicOrdering::SeqCst);
        let _ = self.tx.send(Msg::Want);
    }

    pub fn queued_wants(&self) -> u64 {
        self.shared.queued.load(AtomicOrdering::SeqCst)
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
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub struct GpuBusy {
    healthy: VecDeque<f32>,
    over: u32,
    shown: bool,
}

const OVER_FACTOR: f32 = 1.5;
const HISTORY: usize = 120;
const MIN_BASELINE: usize = 30;
const NOTICEABLE_INTERVALS: f32 = 24.0;

use lumina_video_core::present_meter::{WaitStats, wait_stats};

pub fn busy_threshold_ms(baseline: WaitStats, interval_ms: f32) -> f32 {
    baseline.p95_ms + interval_ms
}

pub fn frames_needed(baseline: WaitStats, interval_ms: f32) -> u32 {
    let interval = interval_ms.max(1.0);
    let window_ms = NOTICEABLE_INTERVALS * interval;
    let slow_frame_ms = busy_threshold_ms(baseline, interval);
    (window_ms / slow_frame_ms.max(interval))
        .ceil()
        .clamp(3.0, 60.0) as u32
}

pub fn toast_text(frames: u32) -> String {
    format!("GPU busy: the display took more than {frames} frames in a row")
}

impl Default for GpuBusy {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuBusy {
    pub fn new() -> Self {
        Self {
            healthy: VecDeque::new(),
            over: 0,
            shown: false,
        }
    }

    pub fn baseline(&self) -> WaitStats {
        let v: Vec<f32> = self.healthy.iter().copied().collect();
        wait_stats(&v)
    }

    pub fn threshold_ms(&self, interval_ms: f32) -> f32 {
        let baseline = self.baseline();
        if baseline.samples < MIN_BASELINE {
            return interval_ms * OVER_FACTOR;
        }
        busy_threshold_ms(baseline, interval_ms)
    }

    pub fn frames_needed(&self, interval_ms: f32) -> u32 {
        let baseline = self.baseline();
        if baseline.samples < MIN_BASELINE {
            return frames_needed(wait_stats(&[]), interval_ms);
        }
        frames_needed(baseline, interval_ms)
    }

    pub fn note(&mut self, waited_ms: f32, interval_ms: f32) -> Option<String> {
        let threshold = self.threshold_ms(interval_ms);
        let need = self.frames_needed(interval_ms);
        if waited_ms > threshold {
            self.over += 1;
        } else {
            self.over = 0;
            self.shown = false;
            self.healthy.push_back(waited_ms);
            if self.healthy.len() > HISTORY {
                self.healthy.pop_front();
            }
        }
        if self.over >= need && !self.shown {
            self.shown = true;
            let b = self.baseline();
            return Some(format!(
                "GPU busy: {need} frames in a row waited over {threshold:.0} ms for the display ({waited_ms:.0} ms last, normal median {:.1} ms p95 {:.1} ms over {} frames)",
                b.median_ms, b.p95_ms, b.samples
            ));
        }
        None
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

    struct Held(std::sync::mpsc::Receiver<()>);

    impl FrameSurface for Held {
        type Frame = u32;
        type Config = u32;
        fn acquire(&mut self) -> Acquired<u32> {
            let _ = self.0.recv();
            Acquired::Frame(1)
        }
        fn configure(&mut self, _: &u32) {}
        fn present(&mut self, _frame: u32) {}
    }

    struct Strict {
        live: Arc<AtomicU32>,
        at_teardown: Arc<AtomicU32>,
    }
    impl Strict {
        fn new(live: &Arc<AtomicU32>, at_teardown: &Arc<AtomicU32>) -> Self {
            Self {
                live: live.clone(),
                at_teardown: at_teardown.clone(),
            }
        }
    }
    struct Tex(Arc<AtomicU32>);
    impl Drop for Tex {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    impl Drop for Strict {
        fn drop(&mut self) {
            self.at_teardown
                .store(self.live.load(Ordering::SeqCst), Ordering::SeqCst);
        }
    }
    impl FrameSurface for Strict {
        type Frame = Tex;
        type Config = u32;
        fn acquire(&mut self) -> Acquired<Tex> {
            self.live.fetch_add(1, Ordering::SeqCst);
            Acquired::Frame(Tex(self.live.clone()))
        }
        fn configure(&mut self, _: &u32) {
            assert_eq!(
                self.live.load(Ordering::SeqCst),
                0,
                "reconfigured with a texture acquired"
            );
        }
        fn present(&mut self, _: Tex) {}
    }

    fn wait_acquired(live: &AtomicU32) {
        let t = Instant::now();
        while live.load(Ordering::SeqCst) == 0 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(live.load(Ordering::SeqCst) > 0);
    }

    #[test]
    fn teardown_with_a_frame_acquired_does_not_panic() {
        let live = Arc::new(AtomicU32::new(0));
        let at = Arc::new(AtomicU32::new(u32::MAX));
        let pump = FramePump::spawn(Strict::new(&live, &at), || {});
        pump.want_frame();
        wait_acquired(&live);
        drop(pump);
        assert_eq!(
            at.load(Ordering::SeqCst),
            0,
            "surface torn down with a texture acquired"
        );
    }

    #[test]
    fn teardown_with_a_reconfigure_pending_does_not_panic() {
        let live = Arc::new(AtomicU32::new(0));
        let at = Arc::new(AtomicU32::new(u32::MAX));
        let pump = FramePump::spawn(Strict::new(&live, &at), || {});
        pump.want_frame();
        wait_acquired(&live);
        pump.configure(1);
        pump.want_frame();
        drop(pump);
        assert_eq!(
            at.load(Ordering::SeqCst),
            0,
            "surface torn down with a texture acquired"
        );
    }

    #[test]
    fn flooding_the_pump_with_wants_queues_one_entry() {
        let (pump, _, _) = stalled(1000);
        pump.want_frame();
        std::thread::sleep(Duration::from_millis(100));
        for _ in 0..100_000 {
            pump.want_frame();
        }
        assert!(pump.queued_wants() <= 1, "{}", pump.queued_wants());
    }

    #[test]
    fn the_event_loop_answers_while_the_surface_acquire_is_blocked() {
        let (release, held) = std::sync::mpsc::channel();
        let pump = FramePump::spawn(Held(held), || {});
        pump.want_frame();
        for _ in 0..50 {
            assert!(pump.take().is_none());
            pump.configure(1);
        }
        drop(release);
    }

    #[test]
    fn a_frame_arrives_when_the_stall_ends_and_reports_its_wait() {
        let (pump, _, _) = stalled(60);
        pump.want_frame();
        let mut ready = None;
        tv_wait::until("the stalled frame", || {
            ready = pump.take();
            ready.is_some()
        });
        let ready = ready.unwrap();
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
        tv_wait::until("the first acquire", || acquired.load(Ordering::SeqCst) > 0);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(acquired.load(Ordering::SeqCst), 1);
        let mut first = None;
        tv_wait::until("its frame", || {
            first = pump.take();
            first.is_some()
        });
        assert_eq!(first.unwrap().frame, 1);
    }

    #[test]
    fn a_resize_during_a_stall_is_applied_in_order_and_drops_the_stale_frame() {
        let (pump, configured, _) = stalled(100);
        pump.want_frame();
        pump.configure(10);
        pump.configure(20);
        tv_wait::until("both resizes", || configured.lock().unwrap().len() >= 2);
        assert_eq!(*configured.lock().unwrap(), vec![10, 20]);
        pump.configure(30);
        std::thread::sleep(Duration::from_millis(50));
        assert!(pump.take().is_none());
    }

    #[test]
    fn gpu_busy_n_comes_from_the_measured_wait_history_and_the_refresh() {
        let calm = wait_stats(&[0.0]);
        assert_eq!(frames_needed(calm, 16.7), 24);
        let slow_baseline = WaitStats {
            median_ms: 16.0,
            p95_ms: 17.0,
            p99_ms: 17.0,
            samples: 120,
        };
        assert_eq!(frames_needed(slow_baseline, 16.7), 12);
        assert_eq!(frames_needed(calm, 500.0), 24);
        let mut b = GpuBusy::new();
        for _ in 0..40 {
            assert!(b.note(8.0, 16.7).is_none());
        }
        let base = b.baseline();
        assert_eq!(base.samples, 40);
        let need = b.frames_needed(16.7);
        assert!(b.threshold_ms(16.7) > 16.7 + base.p95_ms - 0.01);
        for _ in 0..need - 1 {
            assert!(b.note(80.0, 16.7).is_none());
        }
        let h = b.note(80.0, 16.7).unwrap();
        assert!(h.contains(&format!("{need} frames")));
        assert!(h.contains("p95"));
        assert!(b.note(80.0, 16.7).is_none());
        assert_eq!(b.baseline().samples, 40);
        b.note(8.0, 16.7);
        for _ in 0..need - 1 {
            assert!(b.note(80.0, 16.7).is_none());
        }
        assert!(b.note(80.0, 16.7).is_some());
    }

    #[test]
    fn the_unstalled_acquire_wait_history_on_this_machine() {
        struct Paced;
        impl FrameSurface for Paced {
            type Frame = u32;
            type Config = u32;
            fn acquire(&mut self) -> Acquired<u32> {
                std::thread::sleep(Duration::from_micros(16_667));
                Acquired::Frame(1)
            }
            fn configure(&mut self, _: &u32) {}
            fn present(&mut self, _: u32) {}
        }
        let pump = FramePump::spawn(Paced, || {});
        let mut waits = Vec::new();
        while waits.len() < HISTORY {
            pump.want_frame();
            tv_wait::until("a paced frame", || match pump.take() {
                Some(r) => {
                    waits.push(r.waited.as_secs_f32() * 1000.0);
                    pump.present(r.frame);
                    true
                }
                None => false,
            });
        }
        let s = wait_stats(&waits);
        let need = frames_needed(s, 16.667);
        println!(
            "acquire wait over {} frames: median {:.2} ms p95 {:.2} ms, threshold {:.2} ms, N {}, old fixed window 400 ms = {} frames",
            s.samples,
            s.median_ms,
            s.p95_ms,
            busy_threshold_ms(s, 16.667),
            need,
            (400.0f32 / 16.667).ceil()
        );
        assert_eq!(s.samples, HISTORY);
        assert!(s.median_ms >= 16.0);
        assert!((3..=60).contains(&need));
    }
}
