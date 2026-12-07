use std::time::Duration;

use tv_update::trial::{TrialGuard, Verdict};

const T: Duration = Duration::from_secs(90);

fn at(s: u64) -> Duration {
    Duration::from_secs(s)
}

#[test]
fn a_trial_waits_until_the_first_frame_then_marks_good_once() {
    let mut g = TrialGuard::new(true, at(0), T);
    assert_eq!(g.poll(at(5)), Verdict::Wait);
    g.first_frame_seen();
    assert_eq!(g.poll(at(6)), Verdict::MarkGood);
    assert_eq!(g.poll(at(7)), Verdict::Idle);
}

#[test]
fn a_trial_with_no_frame_asks_for_a_reboot_at_the_timeout() {
    let mut g = TrialGuard::new(true, at(10), T);
    assert_eq!(g.poll(at(99)), Verdict::Wait);
    assert_eq!(g.poll(at(100)), Verdict::Reboot);
}

#[test]
fn a_frame_after_the_timeout_does_not_rescue_the_trial() {
    let mut g = TrialGuard::new(true, at(0), T);
    assert_eq!(g.poll(at(91)), Verdict::Reboot);
    g.first_frame_seen();
    assert_eq!(g.poll(at(92)), Verdict::Reboot);
}

#[test]
fn a_normal_boot_never_reboots_and_never_commits() {
    let mut g = TrialGuard::new(false, at(0), T);
    assert_eq!(g.poll(at(500)), Verdict::Idle);
    g.first_frame_seen();
    assert_eq!(g.poll(at(501)), Verdict::Idle);
}
