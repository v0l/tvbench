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

pub fn discard<T: Send + 'static>(value: T) {
    std::thread::spawn(move || {
        drop(value);
        crate::wake::notify();
    });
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
}

impl Reporter {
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
        Reporter { tx }
    }

    pub fn run(&self, f: impl FnOnce() + Send + 'static) {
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

    struct SlowDrop(std::sync::mpsc::Sender<()>);

    impl Drop for SlowDrop {
        fn drop(&mut self) {
            std::thread::sleep(Duration::from_millis(110));
            let _ = self.0.send(());
        }
    }

    #[test]
    fn discarding_a_slow_value_returns_at_once_and_drops_it_on_a_worker() {
        let (tx, rx) = channel();
        let t = Instant::now();
        discard(SlowDrop(tx));
        let took = t.elapsed();
        println!("discard returned in {took:?}");
        assert!(took < Duration::from_millis(16), "{took:?}");
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn a_slow_job_does_not_block_the_caller_and_arrives_later() {
        let t = Instant::now();
        let mut job = Job::spawn(Duration::from_secs(5), |_| {
            std::thread::sleep(Duration::from_millis(150));
            7
        });
        assert!(t.elapsed() < Duration::from_millis(50));
        assert_eq!(job.poll(), None);
        assert!(job.is_pending());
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
