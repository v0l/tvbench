use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(2);
const REPORT: Duration = Duration::from_secs(10);

const HUNG: Duration = Duration::from_secs(300);

pub fn until(what: &str, ready: impl FnMut() -> bool) {
    until_hung_after(HUNG, what, ready);
}

fn until_hung_after(hung: Duration, what: &str, mut ready: impl FnMut() -> bool) {
    let started = Instant::now();
    let mut reported = started;
    while !ready() {
        assert!(started.elapsed() < hung, "hung: never saw {what}");
        if reported.elapsed() >= REPORT {
            reported = Instant::now();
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

    #[test]
    #[should_panic(expected = "hung: never saw a state nobody sets")]
    fn a_state_that_never_comes_fails_by_name_instead_of_hanging() {
        super::until_hung_after(std::time::Duration::ZERO, "a state nobody sets", || false);
    }

    #[test]
    fn the_hang_guard_is_the_longest_time_the_test_runner_lets_a_test_live() {
        let longest = include_str!("../../../.config/nextest.toml")
            .lines()
            .filter_map(|l| l.strip_prefix("slow-timeout = { period = \""))
            .map(|l| {
                let (period, rest) = l.split_once("s\", terminate-after = ").unwrap();
                let after = rest.trim_end_matches(" }");
                period.parse::<u64>().unwrap() * after.parse::<u64>().unwrap()
            })
            .max()
            .unwrap();
        assert_eq!(super::HUNG.as_secs(), longest);
    }
}
