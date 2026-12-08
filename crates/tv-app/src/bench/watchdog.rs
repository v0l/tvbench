use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::model::{Meta, PlayerStall, RunFile};
use super::run::DEFAULT_PLAY_SECS;
use super::scenario::{Action, KEY_GAP_SECS, Scenario};

pub const STALL_GRACE_SECS: f64 = 30.0;
pub const STALL_EXIT_CODE: i32 = 2;
const POLL: Duration = Duration::from_millis(100);

pub fn limit_secs(scenario: &Scenario, play_secs: Option<f32>) -> f64 {
    let steps: f64 = scenario
        .steps
        .iter()
        .map(|s| match s.action {
            Action::Play => play_secs.or(s.secs).unwrap_or(DEFAULT_PLAY_SECS) as f64,
            Action::Idle | Action::Info => s.secs.unwrap_or(1.0) as f64,
            Action::Keys => s.key_presses().len() as f64 * KEY_GAP_SECS as f64,
            _ => super::run::SETTLE_SECS,
        })
        .sum();
    steps + STALL_GRACE_SECS
}

#[derive(Clone, Debug, Default)]
pub struct WatchState {
    pub step: String,
    pub decoder: String,
    pub frames_decoded: u64,
    pub queue_depth: u32,
}

#[derive(Clone)]
pub struct Watchdog {
    state: Arc<Mutex<WatchState>>,
    done: Arc<AtomicBool>,
}

impl Watchdog {
    pub fn spawn(
        limit_secs: f64,
        json: PathBuf,
        meta: Meta,
        exit: Box<dyn Fn(i32) + Send>,
    ) -> Watchdog {
        let dog = Watchdog {
            state: Arc::new(Mutex::new(WatchState::default())),
            done: Arc::new(AtomicBool::new(false)),
        };
        let state = dog.state.clone();
        let done = dog.done.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed().as_secs_f64() < limit_secs {
                if done.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(POLL);
            }
            if done.load(Ordering::SeqCst) {
                return;
            }
            let snap = state.lock().map(|s| s.clone()).unwrap_or_default();
            let stall = PlayerStall {
                step: snap.step,
                waited_secs: start.elapsed().as_secs_f64(),
                decoder: snap.decoder,
                frames_decoded: snap.frames_decoded,
                queue_depth: snap.queue_depth,
                reason: format!(
                    "the run did not end within {limit_secs:.0} s, the scenario length plus {STALL_GRACE_SECS:.0} s"
                ),
            };
            let _ = write_stall(&json, meta, stall);
            exit(STALL_EXIT_CODE);
        });
        dog
    }

    pub fn update(&self, state: WatchState) {
        if let Ok(mut s) = self.state.lock() {
            *s = state;
        }
    }

    pub fn disarm(&self) {
        self.done.store(true, Ordering::SeqCst);
    }
}

pub fn write_stall(json: &Path, meta: Meta, stall: PlayerStall) -> std::io::Result<()> {
    let mut run = std::fs::read_to_string(json)
        .ok()
        .and_then(|t| serde_json::from_str::<RunFile>(&t).ok())
        .unwrap_or(RunFile {
            meta,
            ..RunFile::default()
        });
    run.complete = false;
    run.meta.player_stalled = Some(stall);
    let text = serde_json::to_string(&run).map_err(std::io::Error::other)?;
    let tmp = json.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_that_never_ends_writes_the_stall_and_exits_nonzero() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("bench-1.json");
        let (tx, rx) = std::sync::mpsc::channel();
        let dog = Watchdog::spawn(
            0.2,
            json.clone(),
            Meta::default(),
            Box::new(move |c| {
                let _ = tx.send(c);
            }),
        );
        dog.update(WatchState {
            step: "play".into(),
            decoder: "unknown".into(),
            frames_decoded: 0,
            queue_depth: 0,
        });
        let code = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(code, STALL_EXIT_CODE);
        let run: RunFile = serde_json::from_str(&std::fs::read_to_string(json).unwrap()).unwrap();
        let stall = run.meta.player_stalled.unwrap();
        assert_eq!(stall.step, "play");
        assert_eq!(stall.frames_decoded, 0);
        assert!(!run.complete);
    }

    #[test]
    fn a_disarmed_watchdog_stays_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("bench-2.json");
        let (tx, rx) = std::sync::mpsc::channel();
        let dog = Watchdog::spawn(
            0.2,
            json.clone(),
            Meta::default(),
            Box::new(move |c| {
                let _ = tx.send(c);
            }),
        );
        dog.disarm();
        assert!(rx.recv_timeout(Duration::from_millis(600)).is_err());
        assert!(!json.exists());
    }

    #[test]
    fn the_limit_is_the_scenario_length_plus_the_grace() {
        let s = super::super::scenario::load("player", None).unwrap();
        let limit = limit_secs(&s, Some(10.0));
        assert!(limit > 10.0 + STALL_GRACE_SECS);
        assert!(limit < 200.0);
    }
}
