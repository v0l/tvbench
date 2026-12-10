use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    background: usize,
    playing: usize,
}

#[derive(Default)]
pub struct Claim {
    state: Mutex<State>,
    changed: Condvar,
}

pub struct Background {
    claim: Arc<Claim>,
}

pub struct PlayTurn {
    claim: Arc<Claim>,
    pub waited_for_background: bool,
    pub released: bool,
}

static CLAIMS: Mutex<Option<HashMap<String, Arc<Claim>>>> = Mutex::new(None);

pub fn claim_for(source: &str) -> Arc<Claim> {
    let mut g = CLAIMS.lock().unwrap();
    g.get_or_insert_with(HashMap::new)
        .entry(source.to_string())
        .or_default()
        .clone()
}

impl Claim {
    pub fn background(self: &Arc<Self>) -> Option<Background> {
        let mut s = self.state.lock().unwrap();
        if s.playing > 0 {
            return None;
        }
        s.background += 1;
        Some(Background {
            claim: self.clone(),
        })
    }

    pub fn yield_requested(&self) -> bool {
        self.state.lock().unwrap().playing > 0
    }

    pub fn background_users(&self) -> usize {
        self.state.lock().unwrap().background
    }

    pub fn background_after_play(self: &Arc<Self>, max: Duration) -> Option<Background> {
        let deadline = Instant::now() + max;
        let mut s = self.state.lock().unwrap();
        while s.playing > 0 {
            let left = deadline.checked_duration_since(Instant::now())?;
            s = self.changed.wait_timeout(s, left).unwrap().0;
        }
        s.background += 1;
        Some(Background {
            claim: self.clone(),
        })
    }

    pub fn take_for_play(self: &Arc<Self>, max: Duration) -> PlayTurn {
        let deadline = Instant::now() + max;
        let mut s = self.state.lock().unwrap();
        s.playing += 1;
        let waited_for_background = s.background > 0;
        while s.background > 0 {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            s = self.changed.wait_timeout(s, left).unwrap().0;
        }
        let released = s.background == 0;
        PlayTurn {
            claim: self.clone(),
            waited_for_background,
            released,
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        let mut s = self.claim.state.lock().unwrap();
        s.background -= 1;
        self.claim.changed.notify_all();
    }
}

impl Drop for PlayTurn {
    fn drop(&mut self) {
        let mut s = self.claim.state.lock().unwrap();
        s.playing -= 1;
        self.claim.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_play_waits_for_the_background_guard_to_drop() {
        let claim = Arc::new(Claim::default());
        let bg = claim.background().unwrap();
        let c2 = claim.clone();
        let t = std::thread::spawn(move || {
            while !c2.yield_requested() {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(40));
            drop(bg);
        });
        let turn = claim.take_for_play(Duration::from_secs(2));
        assert!(turn.waited_for_background && turn.released);
        assert!(claim.background().is_none());
        drop(turn);
        assert!(claim.background().is_some());
        t.join().unwrap();
    }

    #[test]
    fn the_wait_is_bounded() {
        let claim = Arc::new(Claim::default());
        let _bg = claim.background().unwrap();
        let t = Instant::now();
        let turn = claim.take_for_play(Duration::from_millis(60));
        assert!(!turn.released);
        assert!(t.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn with_no_background_the_play_goes_at_once() {
        let claim = Arc::new(Claim::default());
        let t = Instant::now();
        let turn = claim.take_for_play(Duration::from_secs(5));
        assert!(!turn.waited_for_background && turn.released);
        assert!(t.elapsed() < Duration::from_millis(50));
    }
}
