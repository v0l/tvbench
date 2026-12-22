use std::time::Duration;

use tv_core::metadata::worker::{Gate, Tick};
use tv_core::provider::GuideProgress;
use tv_core::retry::Backoff;

use crate::app::App;
use crate::guide_worker::{AFTER_REFUSED_SECS, delay_after};
use crate::metadata_runner::{IDLE_WAIT, wait_after};
#[cfg(feature = "os")]
use crate::os_updates::OsUpdates;

const FRAME: Duration = Duration::from_micros(16_667);

fn minute_of_frames() -> usize {
    (60.0 / FRAME.as_secs_f64()) as usize
}

#[test]
fn guide_worker_waits_after_an_empty_and_after_a_failed_step() {
    let empty = delay_after(Ok(Some(GuideProgress::default())), FRAME);
    assert!(
        empty >= Duration::from_secs_f32(AFTER_REFUSED_SECS),
        "{empty:?}"
    );
    let failed = delay_after(Err("no signal".into()), FRAME);
    assert!(
        failed >= Duration::from_secs_f32(AFTER_REFUSED_SECS),
        "{failed:?}"
    );
    let none = delay_after(Ok(None), FRAME);
    assert!(none >= failed);
}

#[test]
fn metadata_runner_waits_the_idle_delay_when_idle_or_gated() {
    let mut b = Backoff::new(IDLE_WAIT).with_idle(IDLE_WAIT);
    let mut now = Duration::ZERO;
    for tick in [
        Tick::Idle { next_due: None },
        Tick::Gated(Gate::NetworkDown),
    ] {
        let wait = wait_after(&tick, &mut b, now, FRAME).unwrap();
        assert!(wait >= IDLE_WAIT, "{wait:?}");
        now += wait;
    }
    assert_eq!(wait_after(&Tick::Worked, &mut b, now, FRAME), None);
}

#[test]
fn metadata_offers_are_made_at_most_once_per_period() {
    let mut a = App::stress();
    let due = (0..minute_of_frames())
        .filter(|_| a.offer_due(FRAME.as_secs_f32()))
        .count();
    assert!((29..=31).contains(&due), "{due} offers in a minute");
}

#[cfg(feature = "os")]
#[test]
fn os_update_poll_never_reads_faster_than_its_period_even_when_the_status_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("req")).unwrap();
    std::fs::create_dir_all(dir.path().join("status")).unwrap();
    let mut u = OsUpdates::at(&dir.path().join("req"), &dir.path().join("status"));
    u.poll(FRAME, FRAME);
    assert!(
        u.next_poll_in() >= Duration::from_secs(1),
        "{:?}",
        u.next_poll_in()
    );
    let mut reads = 0;
    for _ in 0..minute_of_frames() {
        let before = u.next_poll_in();
        u.poll(FRAME, FRAME);
        if u.next_poll_in() > before {
            reads += 1;
        }
    }
    assert!((59..=61).contains(&reads), "{reads} reads in a minute");
}

#[test]
fn live_auto_refresh_starts_at_most_once_in_a_minute_of_idle() {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(crate::nav::Destination::Live.index());
    for _ in 0..minute_of_frames() {
        a.step(FRAME.as_secs_f32());
    }
    let started = a.live_view().map(|v| v.refreshes_started).unwrap_or(0);
    assert!(started <= 1, "{started} refreshes in a minute");
}
