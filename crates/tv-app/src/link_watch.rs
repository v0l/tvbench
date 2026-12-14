use std::time::{Duration, Instant};

pub const SEED_SETTLE: Duration = Duration::from_secs(1);
pub const MAX_SETTLE: Duration = Duration::from_secs(30);
const MIN_POLL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Unplugged,
    Settling,
    Stable,
}

pub struct LinkWatch {
    settle: Duration,
    ceiling: Duration,
    connected_since: Option<Instant>,
    state: Option<LinkState>,
    flaps: u32,
}

impl Default for LinkWatch {
    fn default() -> Self {
        LinkWatch::new(SEED_SETTLE, MAX_SETTLE)
    }
}

impl LinkWatch {
    pub fn new(seed: Duration, ceiling: Duration) -> LinkWatch {
        LinkWatch {
            settle: seed.min(ceiling),
            ceiling,
            connected_since: None,
            state: None,
            flaps: 0,
        }
    }

    pub fn settle(&self) -> Duration {
        self.settle
    }

    pub fn flaps(&self) -> u32 {
        self.flaps
    }

    pub fn poll_interval(&self) -> Duration {
        (self.settle / 4).max(MIN_POLL)
    }

    pub fn state(&self) -> Option<LinkState> {
        self.state
    }

    pub fn stable(&self) -> bool {
        self.state == Some(LinkState::Stable)
    }

    pub fn lost(&mut self, now: Instant) -> Option<String> {
        self.observe(now, false)
    }

    pub fn observe(&mut self, now: Instant, connected: bool) -> Option<String> {
        let mut note = None;
        match (connected, self.connected_since) {
            (true, None) => self.connected_since = Some(now),
            (false, Some(since)) => {
                let held = now.duration_since(since);
                self.connected_since = None;
                if self.state != Some(LinkState::Stable) {
                    self.flaps += 1;
                    self.settle = (held * 2).max(self.settle).min(self.ceiling);
                    note = Some(format!(
                        "after {} ms connected, settle now {} ms",
                        held.as_millis(),
                        self.settle.as_millis()
                    ));
                }
            }
            _ => {}
        }
        let next = match self.connected_since {
            None => LinkState::Unplugged,
            Some(since) if now.duration_since(since) >= self.settle => LinkState::Stable,
            Some(_) => LinkState::Settling,
        };
        if self.state == Some(next) {
            return None;
        }
        self.state = Some(next);
        Some(match next {
            LinkState::Unplugged => match note {
                Some(n) => format!("display link: flapped {n}, waiting for the display"),
                None => "display link: no connected display, waiting for one".into(),
            },
            LinkState::Settling => format!(
                "display link: connected, waiting {} ms for it to settle",
                self.settle.as_millis()
            ),
            LinkState::Stable => format!(
                "display link: stable for {} ms ({} flaps seen)",
                self.settle.as_millis(),
                self.flaps
            ),
        })
    }

    pub fn wait_stable(
        &mut self,
        now: &mut dyn FnMut() -> Instant,
        sleep: &mut dyn FnMut(Duration),
        connected: &mut dyn FnMut() -> bool,
    ) {
        loop {
            let c = connected();
            if let Some(line) = self.observe(now(), c) {
                log::info!("{line}");
            }
            if self.stable() {
                return;
            }
            sleep(self.poll_interval());
        }
    }

    pub fn reopen<T>(
        &mut self,
        now: &mut dyn FnMut() -> Instant,
        sleep: &mut dyn FnMut(Duration),
        connected: &mut dyn FnMut() -> bool,
        open: &mut dyn FnMut() -> Result<T, String>,
    ) -> T {
        let mut failures = 0u32;
        let mut last_reason = String::new();
        loop {
            self.wait_stable(now, sleep, connected);
            match open() {
                Ok(t) => {
                    if failures > 0 {
                        log::info!("display link: open after {failures} failed tries");
                    }
                    return t;
                }
                Err(reason) => {
                    failures += 1;
                    if reason != last_reason {
                        log::warn!("display link: open failed, retrying: {reason}");
                        last_reason = reason;
                    }
                    let backoff =
                        (self.settle * 2u32.saturating_pow(failures.min(16))).min(self.ceiling);
                    sleep(backoff);
                    if let Some(line) = self.lost(now()) {
                        log::info!("{line}");
                    }
                }
            }
        }
    }
}

pub fn card_connected(sysfs: &std::path::Path, card: &str) -> bool {
    let name = std::path::Path::new(card)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    crate::display_card::scan(sysfs)
        .iter()
        .any(|c| c.name == name && !c.connected.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    fn run(watch: &mut LinkWatch, plan: &[(u64, bool)]) -> (u64, Vec<u64>) {
        let start = Instant::now();
        let t = Cell::new(0u64);
        let polls = RefCell::new(Vec::new());
        watch.wait_stable(
            &mut || start + Duration::from_millis(t.get()),
            &mut |d| t.set(t.get() + d.as_millis() as u64),
            &mut || {
                polls.borrow_mut().push(t.get());
                plan.iter()
                    .rev()
                    .find(|(at, _)| *at <= t.get())
                    .map(|(_, c)| *c)
                    .unwrap_or(false)
            },
        );
        (t.get(), polls.into_inner())
    }

    #[test]
    fn a_steady_display_is_stable_after_the_seed_settle_time() {
        let mut w = LinkWatch::default();
        let (done, _) = run(&mut w, &[(0, true)]);
        assert_eq!(done, SEED_SETTLE.as_millis() as u64);
        assert_eq!(w.flaps(), 0);
    }

    #[test]
    fn a_flap_shorter_than_the_settle_time_is_ignored_and_lengthens_the_settle() {
        let mut w = LinkWatch::default();
        let plan = [(0, true), (750, false), (2000, true)];
        let (done, _) = run(&mut w, &plan);
        assert_eq!(w.flaps(), 1);
        assert_eq!(w.settle(), Duration::from_millis(1500));
        assert!(
            (3500..=3500 + w.poll_interval().as_millis() as u64).contains(&done),
            "{done}"
        );
    }

    #[test]
    fn the_poll_interval_follows_the_measured_settle_time() {
        let mut w = LinkWatch::default();
        let before = w.poll_interval();
        run(&mut w, &[(0, true), (1000, false), (1250, true)]);
        assert!(w.poll_interval() > before);
        assert_eq!(w.poll_interval(), w.settle() / 4);
    }

    #[test]
    fn the_settle_time_never_passes_the_ceiling() {
        let mut w = LinkWatch::new(SEED_SETTLE, Duration::from_secs(2));
        let plan = [
            (0, true),
            (750, false),
            (1000, true),
            (2500, false),
            (2750, true),
        ];
        run(&mut w, &plan);
        assert_eq!(w.flaps(), 2);
        assert_eq!(w.settle(), Duration::from_secs(2));
    }

    #[test]
    fn a_display_that_never_comes_keeps_waiting_without_giving_up() {
        let mut w = LinkWatch::default();
        let (done, polls) = run(&mut w, &[(0, false), (600_000, true)]);
        assert_eq!(done, 600_000 + 1000);
        assert!(polls.len() > 2000);
    }

    #[test]
    fn each_state_change_is_one_line_and_repeats_are_silent() {
        let mut w = LinkWatch::default();
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let lines: Vec<String> = [
            (0, false),
            (100, false),
            (200, true),
            (300, true),
            (1200, true),
            (1300, true),
            (5000, false),
            (5100, false),
        ]
        .iter()
        .filter_map(|(ms, c)| w.observe(at(*ms), *c))
        .collect();
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[0].contains("no connected display"));
        assert!(lines[1].contains("settle"));
        assert!(lines[2].contains("stable"));
        assert!(lines[3].contains("waiting"));
        assert_eq!(
            w.flaps(),
            0,
            "losing a stable link is an unplug, not a flap"
        );
    }

    #[test]
    fn a_failed_open_waits_for_the_link_again_and_retries_until_it_opens() {
        let mut w = LinkWatch::default();
        let start = Instant::now();
        let t = Cell::new(0u64);
        let tries = Cell::new(0u32);
        let link_back_at = 5_000;
        let got = w.reopen(
            &mut || start + Duration::from_millis(t.get()),
            &mut |d| t.set(t.get() + d.as_millis() as u64),
            &mut || t.get() >= link_back_at,
            &mut || {
                tries.set(tries.get() + 1);
                if tries.get() < 3 {
                    Err("no connected connector".to_string())
                } else {
                    Ok(t.get())
                }
            },
        );
        assert_eq!(tries.get(), 3);
        assert!(got >= link_back_at + 1000, "opened at {got} ms");
        assert!(w.stable());
    }

    #[test]
    fn a_link_that_never_opens_backs_off_to_the_ceiling_instead_of_spinning() {
        let mut w = LinkWatch::new(SEED_SETTLE, Duration::from_secs(8));
        let start = Instant::now();
        let t = Cell::new(0u64);
        let sleeps = RefCell::new(Vec::new());
        let tries = Cell::new(0u32);
        w.reopen(
            &mut || start + Duration::from_millis(t.get()),
            &mut |d| {
                sleeps.borrow_mut().push(d);
                t.set(t.get() + d.as_millis() as u64)
            },
            &mut || true,
            &mut || {
                tries.set(tries.get() + 1);
                if tries.get() < 10 {
                    Err("commit refused".to_string())
                } else {
                    Ok(())
                }
            },
        );
        assert!(sleeps.borrow().iter().all(|d| *d <= Duration::from_secs(8)));
        assert!(sleeps.borrow().contains(&Duration::from_secs(8)));
        assert!(t.get() > 40_000, "nine refusals took {} ms", t.get());
    }

    #[test]
    fn the_card_counts_as_connected_only_when_one_of_its_connectors_is() {
        let t = tempfile::tempdir().unwrap();
        let conn = |name: &str, status: &str| {
            std::fs::create_dir_all(t.path().join(name)).unwrap();
            std::fs::write(t.path().join(name).join("status"), format!("{status}\n")).unwrap();
        };
        std::fs::create_dir_all(t.path().join("card1")).unwrap();
        conn("card1-HDMI-A-1", "disconnected");
        conn("card1-HDMI-A-2", "disconnected");
        assert!(!card_connected(t.path(), "/dev/dri/card1"));
        conn("card1-HDMI-A-2", "connected");
        assert!(card_connected(t.path(), "/dev/dri/card1"));
        assert!(!card_connected(t.path(), "/dev/dri/card0"));
    }
}
