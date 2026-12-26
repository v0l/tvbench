use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Switches {
    pub voluntary: u64,
    pub involuntary: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub wall: Instant,
    pub cpu_ns: u64,
    pub runq_ns: u64,
    pub switches: Switches,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub wall_ms: f64,
    pub cpu_ms: f64,
    pub runq_ms: f64,
    pub voluntary: u64,
    pub involuntary: u64,
}

impl Span {
    pub fn between(from: &Mark, to: &Mark) -> Span {
        Span {
            wall_ms: to.wall.duration_since(from.wall).as_secs_f64() * 1000.0,
            cpu_ms: to.cpu_ns.saturating_sub(from.cpu_ns) as f64 / 1e6,
            runq_ms: to.runq_ns.saturating_sub(from.runq_ns) as f64 / 1e6,
            voluntary: to
                .switches
                .voluntary
                .saturating_sub(from.switches.voluntary),
            involuntary: to
                .switches
                .involuntary
                .saturating_sub(from.switches.involuntary),
        }
    }

    pub fn preempted(&self) -> bool {
        self.wall_ms > 0.0 && self.cpu_ms < self.wall_ms * 0.2 && self.involuntary > 0
    }

    pub fn verdict(&self) -> &'static str {
        if self.cpu_ms >= self.wall_ms * 0.5 {
            "work"
        } else if self.preempted() || self.runq_ms >= self.wall_ms * 0.5 {
            "preempted"
        } else if self.voluntary > 0 {
            "blocked"
        } else {
            "idle"
        }
    }

    pub fn describe(&self) -> String {
        format!(
            "wall={:.1} cpu={:.1} runq={:.1} vol={} invol={} {}",
            self.wall_ms,
            self.cpu_ms,
            self.runq_ms,
            self.voluntary,
            self.involuntary,
            self.verdict()
        )
    }
}

pub fn parse_switches(status: &str) -> Switches {
    let mut s = Switches::default();
    for line in status.lines() {
        if let Some(v) = line.strip_prefix("voluntary_ctxt_switches:") {
            s.voluntary = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("nonvoluntary_ctxt_switches:") {
            s.involuntary = v.trim().parse().unwrap_or(0);
        }
    }
    s
}

fn thread_cpu_ns() -> (u64, u64) {
    let cpu = cpu_time::ThreadTime::try_now()
        .map(|t| t.as_duration().as_nanos() as u64)
        .unwrap_or(0);
    let runq = std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|t| t.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or(0);
    (cpu, runq)
}

fn thread_switches() -> Switches {
    std::fs::read_to_string("/proc/thread-self/status")
        .map(|s| parse_switches(&s))
        .unwrap_or_default()
}

pub fn mark() -> Mark {
    let (cpu_ns, runq_ns) = thread_cpu_ns();
    Mark {
        wall: Instant::now(),
        cpu_ns,
        runq_ns,
        switches: thread_switches(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const STATUS: &str =
        "Name:\ttvbench\nvoluntary_ctxt_switches:\t12\nnonvoluntary_ctxt_switches:\t7\n";

    fn at(base: Instant, ms: u64, cpu_ms: u64, vol: u64, invol: u64) -> Mark {
        Mark {
            wall: base + Duration::from_millis(ms),
            cpu_ns: cpu_ms * 1_000_000,
            runq_ns: 0,
            switches: Switches {
                voluntary: vol,
                involuntary: invol,
            },
        }
    }

    #[test]
    fn parses_both_switch_counters() {
        assert_eq!(
            parse_switches(STATUS),
            Switches {
                voluntary: 12,
                involuntary: 7
            }
        );
    }

    #[test]
    fn a_long_wall_gap_with_tiny_cpu_and_invol_switches_is_preemption() {
        let b = Instant::now();
        let s = Span::between(&at(b, 0, 10, 5, 1), &at(b, 150, 12, 5, 9));
        assert_eq!(s.verdict(), "preempted");
        assert!((s.cpu_ms - 2.0).abs() < 1e-9);
    }

    #[test]
    fn cpu_near_wall_is_work_on_the_thread() {
        let b = Instant::now();
        let s = Span::between(&at(b, 0, 0, 0, 0), &at(b, 150, 140, 0, 1));
        assert_eq!(s.verdict(), "work");
    }

    #[test]
    fn voluntary_switches_with_little_cpu_is_blocking() {
        let b = Instant::now();
        let s = Span::between(&at(b, 0, 0, 0, 0), &at(b, 150, 1, 3, 0));
        assert_eq!(s.verdict(), "blocked");
    }

    #[test]
    fn live_marks_advance() {
        let a = mark();
        let mut x = 0u64;
        let mut spent = Span::between(&a, &mark());
        while spent.cpu_ms < 20.0 {
            for _ in 0..10_000 {
                x = x.wrapping_add(1);
            }
            spent = Span::between(&a, &mark());
        }
        assert!(x > 0);
        let tick_ms = cpu_clock_tick_ms();
        assert!(
            spent.wall_ms + tick_ms >= spent.cpu_ms * 0.9,
            "{spent:?} with a {tick_ms} ms tick"
        );
    }

    fn cpu_clock_tick_ms() -> f64 {
        let next_change = |from: Mark| loop {
            let now = mark();
            if now.cpu_ns != from.cpu_ns {
                break now;
            }
        };
        let edge = next_change(mark());
        Span::between(&edge, &next_change(edge)).cpu_ms
    }
}
