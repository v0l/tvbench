use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use tv_core::provider::{CancelToken, Ctx};

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

pub struct Job<T> {
    rx: Receiver<T>,
    cancel: CancelToken,
    pub request_id: u64,
    finished: bool,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn(timeout: Duration, f: impl FnOnce(Ctx) -> T + Send + 'static) -> Job<T> {
        let request_id = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
        let mut ctx = Ctx::new(request_id);
        ctx.timeout = timeout;
        let cancel = ctx.cancel.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let out = f(ctx);
            let _ = tx.send(out);
            crate::wake::notify();
        });
        Job {
            rx,
            cancel,
            request_id,
            finished: false,
        }
    }

    pub fn ready(value: T) -> Job<T> {
        let (tx, rx) = channel();
        let _ = tx.send(value);
        Job {
            rx,
            cancel: CancelToken::new(),
            request_id: 0,
            finished: false,
        }
    }

    pub fn poll(&mut self) -> Option<T> {
        if self.finished {
            return None;
        }
        match self.rx.try_recv() {
            Ok(v) => {
                self.finished = true;
                Some(v)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.finished = true;
                None
            }
        }
    }

    pub fn is_pending(&self) -> bool {
        !self.finished
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn wait(mut self, max: Duration) -> Option<T> {
        let t = Instant::now();
        while t.elapsed() < max {
            if let Some(v) = self.poll() {
                return Some(v);
            }
            if self.finished {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }
}

#[derive(Clone, Default)]
pub struct Gate(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Gate {
    pub fn close<T: Send + 'static>(&self, value: T) {
        self.0.fetch_add(1, Ordering::SeqCst);
        let pending = self.0.clone();
        std::thread::spawn(move || {
            drop(value);
            pending.fetch_sub(1, Ordering::SeqCst);
            crate::wake::notify();
        });
    }

    pub fn is_clear(&self) -> bool {
        self.0.load(Ordering::SeqCst) == 0
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

type Task = Box<dyn FnOnce() + Send>;

enum Msg {
    Run(Task),
    Flush(Sender<()>),
}

pub struct Reporter {
    tx: Sender<Msg>,
    observing: std::sync::atomic::AtomicBool,
}

impl Reporter {
    pub fn observe_only(&self) {
        self.observing
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn new() -> Reporter {
        let (tx, rx) = channel::<Msg>();
        std::thread::spawn(move || {
            for m in rx {
                match m {
                    Msg::Run(f) => f(),
                    Msg::Flush(ack) => {
                        let _ = ack.send(());
                    }
                }
            }
        });
        Reporter {
            tx,
            observing: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub fn run(&self, f: impl FnOnce() + Send + 'static) {
        if self.observing.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let _ = self.tx.send(Msg::Run(Box::new(f)));
    }

    pub fn flush(&self) {
        let (ack, wait) = channel();
        if self.tx.send(Msg::Flush(ack)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(20));
        }
    }
}

impl Default for Reporter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_observing_reporter_sends_nothing_to_a_source() {
        let sent = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let r = Reporter::new();
        let s = sent.clone();
        r.run(move || {
            s.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        r.flush();
        assert_eq!(sent.load(std::sync::atomic::Ordering::Relaxed), 1);
        r.observe_only();
        let s = sent.clone();
        r.run(move || {
            s.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        r.flush();
        assert_eq!(
            sent.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "progress, watched and session reports are dropped"
        );
    }

    struct SlowDrop(std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>);

    impl Drop for SlowDrop {
        fn drop(&mut self) {
            let _ = self.0.recv();
            let _ = self.1.send(());
        }
    }

    #[test]
    fn discarding_a_slow_value_returns_at_once_and_drops_it_on_a_worker() {
        let (release, held) = channel();
        let (done, finished) = channel();
        Gate::default().close(SlowDrop(held, done));
        assert!(finished.try_recv().is_err(), "close waited for the drop");
        release.send(()).unwrap();
        finished.recv_timeout(Duration::from_secs(20)).unwrap();
    }

    struct Frontend {
        open: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        most: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        hold: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    struct Session {
        name: String,
        fe: std::sync::Arc<Frontend>,
    }

    impl Frontend {
        fn tune(fe: &std::sync::Arc<Frontend>, name: &str) -> Session {
            let now = fe.open.fetch_add(1, Ordering::SeqCst) + 1;
            fe.most.fetch_max(now, Ordering::SeqCst);
            fe.log.lock().unwrap().push(format!("tune {name}"));
            Session {
                name: name.into(),
                fe: fe.clone(),
            }
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            while self.fe.hold.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            self.fe
                .log
                .lock()
                .unwrap()
                .push(format!("closed {}", self.name));
            self.fe.open.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn frontend() -> std::sync::Arc<Frontend> {
        std::sync::Arc::new(Frontend {
            open: Default::default(),
            most: Default::default(),
            log: Default::default(),
            hold: Default::default(),
        })
    }

    fn zap(gate: &Gate, fe: &std::sync::Arc<Frontend>, live: &mut Option<Session>, to: &str) {
        if let Some(old) = live.take() {
            gate.close(old);
        }
        while !gate.is_clear() {
            std::thread::sleep(Duration::from_millis(1));
        }
        *live = Some(Frontend::tune(fe, to));
    }

    #[test]
    fn the_next_tune_waits_for_the_previous_session_to_close() {
        let fe = frontend();
        let gate = Gate::default();
        let mut live = Some(Frontend::tune(&fe, "A"));
        fe.hold.store(true, Ordering::SeqCst);
        gate.close(live.take().unwrap());
        assert!(!gate.is_clear());
        assert_eq!(*fe.log.lock().unwrap(), vec!["tune A"]);
        fe.hold.store(false, Ordering::SeqCst);
        zap(&gate, &fe, &mut live, "B");
        assert_eq!(
            *fe.log.lock().unwrap(),
            vec!["tune A", "closed A", "tune B"]
        );
        assert_eq!(fe.most.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_finished_close_wakes_the_loop() {
        let (tx, rx) = channel();
        let gate = Gate::default();
        let before = crate::wake::notify_count();
        let (release, held) = channel();
        release.send(()).unwrap();
        gate.close(SlowDrop(held, tx));
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let t = Instant::now();
        while !gate.is_clear() && t.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(20));
        assert!(crate::wake::notify_count() > before);
    }

    #[test]
    fn twenty_quick_zaps_never_hold_two_sessions_open() {
        let fe = frontend();
        let gate = Gate::default();
        let mut live = None;
        for i in 0..20 {
            zap(&gate, &fe, &mut live, &format!("ch{i}"));
        }
        println!("most open at once: {}", fe.most.load(Ordering::SeqCst));
        assert_eq!(fe.most.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_slow_job_does_not_block_the_caller_and_arrives_later() {
        let (release, held) = channel::<()>();
        let mut job = Job::spawn(Duration::from_secs(5), move |_| {
            let _ = held.recv();
            7
        });
        assert_eq!(job.poll(), None);
        assert!(job.is_pending());
        release.send(()).unwrap();
        assert_eq!(job.wait(Duration::from_secs(5)), Some(7));
    }

    #[test]
    fn dropping_a_job_cancels_its_context() {
        let (tx, rx) = channel();
        let job = Job::spawn(Duration::from_secs(5), move |ctx| {
            while !ctx.cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(2));
            }
            let _ = tx.send(ctx.cancel.check());
        });
        drop(job);
        let seen = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(seen, Err(tv_core::provider::ProviderError::Cancelled));
    }

    #[test]
    fn reports_run_in_order_and_flush_waits_for_them() {
        let r = Reporter::new();
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        for i in 0..20 {
            let log = log.clone();
            r.run(move || {
                if i == 0 {
                    std::thread::sleep(Duration::from_millis(30));
                }
                log.lock().unwrap().push(i);
            });
        }
        r.flush();
        assert_eq!(*log.lock().unwrap(), (0..20).collect::<Vec<_>>());
    }
}
