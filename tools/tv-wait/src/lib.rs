use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(2);
const REPORT: Duration = Duration::from_secs(10);

pub fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let started = Instant::now();
    let mut reported = started;
    while !ready() {
        if reported.elapsed() >= REPORT {
            reported = Instant::now();
            log::warn!("still waiting for {what} after {:?}", started.elapsed());
            eprintln!("still waiting for {what} after {:?}", started.elapsed());
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_returns_only_once_the_state_is_reached_however_long_that_takes() {
        let mut polls = 0;
        super::until("the hundredth poll", || {
            polls += 1;
            polls == 100
        });
        assert_eq!(polls, 100);
    }
}
