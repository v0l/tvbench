use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

pub struct WakeupSampler {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<Vec<f32>>>,
}

pub struct HostLateness {
    pub p50_ms: f32,
    pub max_ms: f32,
}

const SAMPLERS: usize = 4;

impl WakeupSampler {
    pub fn start(wait: Duration) -> WakeupSampler {
        let stop = Arc::new(AtomicBool::new(false));
        let threads = (0..SAMPLERS)
            .map(|_| {
                let flag = stop.clone();
                std::thread::spawn(move || {
                    let pair = (std::sync::Mutex::new(()), std::sync::Condvar::new());
                    let mut late = Vec::new();
                    let mut guard = pair.0.lock().unwrap();
                    while !flag.load(Ordering::Relaxed) {
                        let t = std::time::Instant::now();
                        guard = pair.1.wait_timeout(guard, wait).unwrap().0;
                        late.push(
                            (t.elapsed().as_secs_f32() - wait.as_secs_f32()).max(0.0) * 1000.0,
                        );
                    }
                    late
                })
            })
            .collect();
        WakeupSampler { stop, threads }
    }

    pub fn finish(self) -> HostLateness {
        self.stop.store(true, Ordering::Relaxed);
        let mut late: Vec<f32> = self
            .threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect();
        late.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if late.is_empty() {
            return HostLateness {
                p50_ms: 0.0,
                max_ms: 0.0,
            };
        }
        HostLateness {
            p50_ms: late[((late.len() as f32 * 0.5).ceil() as usize).clamp(1, late.len()) - 1],
            max_ms: *late.last().unwrap(),
        }
    }
}
