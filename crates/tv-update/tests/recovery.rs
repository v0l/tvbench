use std::time::Duration;

use tv_update::autoboot::Autoboot;
use tv_update::machine::Slot;
use tv_update::sim::{Bundle, Content, Cut, Device, InstallError, Outcome, TRIAL_TIMEOUT};

const DEV: &str = "dev";
const PROD: &str = "prod";

fn device() -> Device {
    Device::new("1.0.0", DEV)
}

fn version_of(device: &Device, slot: Slot) -> String {
    match device.slot(slot) {
        Content::Complete { version, .. } => version.clone(),
        Content::Partial => "partial".into(),
    }
}

fn booted(device: &mut Device) -> Slot {
    let boots = device.boot_until_stable(4);
    boots.last().unwrap().slot
}

#[test]
fn a_fresh_card_boots_slot_a_and_stays_there() {
    let mut d = device();
    let boots = d.boot_until_stable(3);
    assert_eq!(boots.len(), 1);
    assert_eq!(boots[0].slot, Slot::A);
    assert!(!boots[0].trial);
    assert_eq!(boots[0].outcome, Outcome::Stable);
    assert_eq!(d.default_slot(), Slot::A);
}

#[test]
fn a_good_update_is_tried_once_then_becomes_the_default() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    assert_eq!(d.default_slot(), Slot::A);
    let boots = d.boot_until_stable(3);
    assert_eq!(boots.len(), 1);
    assert_eq!(boots[0].slot, Slot::B);
    assert!(boots[0].trial);
    assert_eq!(boots[0].outcome, Outcome::Committed);
    assert_eq!(d.default_slot(), Slot::B);
    assert_eq!(booted(&mut d), Slot::B);
    assert!(!d.boot().trial);
}

#[test]
fn the_slot_is_marked_good_after_the_first_frame_not_after_boot() {
    let mut d = device();
    d.frame_delay = Duration::from_secs(30);
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    let start = d.clock;
    let boot = d.boot();
    assert_eq!(boot.outcome, Outcome::Committed);
    assert!(d.clock - start >= Duration::from_secs(30));
}

#[test]
fn a_slot_that_never_draws_falls_back_to_the_old_slot() {
    let mut d = device();
    d.boot();
    let bad = Bundle {
        draws_frame: false,
        ..Bundle::good("2.0.0", DEV)
    };
    d.install(&bad, None).unwrap();
    let start = d.clock;
    let boots = d.boot_until_stable(4);
    assert_eq!(boots[0].slot, Slot::B);
    assert!(boots[0].trial);
    assert_eq!(boots[0].outcome, Outcome::TimedOutAndRebooted);
    assert!(d.clock - start >= TRIAL_TIMEOUT);
    assert_eq!(boots[1].slot, Slot::A);
    assert_eq!(boots[1].outcome, Outcome::Stable);
    assert_eq!(d.default_slot(), Slot::A);
    assert_eq!(version_of(&d, Slot::A), "1.0.0");
}

#[test]
fn a_slot_that_fails_to_start_at_all_falls_back_after_a_power_cycle() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    let boot = d.boot();
    assert_eq!(boot.slot, Slot::B);
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), Some(Cut::DuringWrite))
        .unwrap_err();
    d.power_cycle();
    assert_eq!(booted(&mut d), Slot::A);
}

#[test]
fn power_loss_while_writing_leaves_the_running_slot_default_and_bootable() {
    let mut d = device();
    d.boot();
    let err = d
        .install(&Bundle::good("2.0.0", DEV), Some(Cut::DuringWrite))
        .unwrap_err();
    assert_eq!(err, InstallError::PowerLost);
    d.power_cycle();
    let boots = d.boot_until_stable(3);
    assert_eq!(boots.len(), 1);
    assert_eq!(boots[0].slot, Slot::A);
    assert!(!boots[0].trial);
    assert_eq!(d.slot(Slot::B), &Content::Partial);
}

#[test]
fn power_loss_while_writing_then_a_retry_installs_cleanly() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), Some(Cut::DuringWrite))
        .unwrap_err();
    d.power_cycle();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    let boots = d.boot_until_stable(3);
    assert_eq!(boots[0].slot, Slot::B);
    assert_eq!(boots[0].outcome, Outcome::Committed);
    assert_eq!(d.default_slot(), Slot::B);
}

#[test]
fn power_loss_after_the_write_but_before_the_reboot_still_boots_the_old_slot() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    d.power_cycle();
    let boots = d.boot_until_stable(3);
    assert_eq!(boots[0].slot, Slot::A);
    assert!(!boots[0].trial);
    assert_eq!(d.default_slot(), Slot::A);
}

#[test]
fn power_loss_while_committing_boots_a_slot_that_has_booted_before() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    d.lose_next_autoboot_write = true;
    let first = d.boot();
    assert_eq!(first.slot, Slot::B);
    assert_eq!(d.default_slot(), Slot::A);
    let second = d.boot_until_stable(3);
    assert_eq!(second[0].slot, Slot::A);
    assert_eq!(version_of(&d, Slot::A), "1.0.0");
}

#[test]
fn an_autoboot_file_is_always_one_whole_version() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    d.boot();
    let ab = Autoboot::parse(&d.autoboot_file).unwrap();
    assert_eq!(ab.default, 3);
    assert_eq!(ab.tryboot, 2);
    assert_eq!(ab.render(), d.autoboot_file);
}

#[test]
fn a_corrupt_bundle_never_sets_the_trial_flag() {
    let mut d = device();
    d.boot();
    let bundle = Bundle {
        corrupt: true,
        ..Bundle::good("2.0.0", DEV)
    };
    assert_eq!(d.install(&bundle, None), Err(InstallError::Corrupt));
    assert!(!d.tryboot_pending);
    let boots = d.boot_until_stable(3);
    assert_eq!(boots[0].slot, Slot::A);
    assert!(!boots[0].trial);
    assert_eq!(version_of(&d, Slot::A), "1.0.0");
}

#[test]
fn a_bundle_signed_by_the_wrong_key_changes_nothing() {
    let mut d = Device::new("1.0.0", PROD);
    d.boot();
    let before = d.autoboot_file.clone();
    let err = d
        .install(&Bundle::good("2.0.0", DEV), None)
        .unwrap_err();
    assert_eq!(err, InstallError::WrongKey);
    assert!(!d.tryboot_pending);
    assert_eq!(d.autoboot_file, before);
    assert_eq!(version_of(&d, Slot::B), "1.0.0");
}

#[test]
fn a_bundle_signed_by_the_right_key_is_accepted() {
    let mut d = Device::new("1.0.0", PROD);
    d.boot();
    d.install(&Bundle::good("2.0.0", PROD), None).unwrap();
    assert!(d.tryboot_pending);
}

#[test]
fn an_install_during_an_unproven_trial_is_refused() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    d.frame_delay = Duration::from_secs(1000);
    d.start_boot_for_install();
    assert_eq!(
        d.install(&Bundle::good("3.0.0", DEV), None),
        Err(InstallError::TrialPending)
    );
    assert_eq!(version_of(&d, Slot::A), "1.0.0");
}

#[test]
fn a_second_update_goes_to_the_slot_that_is_not_running() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    d.boot();
    d.boot();
    d.install(&Bundle::good("3.0.0", DEV), None).unwrap();
    assert_eq!(version_of(&d, Slot::A), "3.0.0");
    assert_eq!(version_of(&d, Slot::B), "2.0.0");
    let boots = d.boot_until_stable(3);
    assert_eq!(boots[0].slot, Slot::A);
    assert!(boots[0].trial);
    assert_eq!(d.default_slot(), Slot::A);
}

#[test]
fn a_failed_second_update_falls_back_to_the_first() {
    let mut d = device();
    d.boot();
    d.install(&Bundle::good("2.0.0", DEV), None).unwrap();
    d.boot();
    d.boot();
    let bad = Bundle {
        draws_frame: false,
        ..Bundle::good("3.0.0", DEV)
    };
    d.install(&bad, None).unwrap();
    let boots = d.boot_until_stable(4);
    assert_eq!(boots[0].slot, Slot::A);
    assert_eq!(boots[0].outcome, Outcome::TimedOutAndRebooted);
    assert_eq!(boots[1].slot, Slot::B);
    assert_eq!(boots[1].outcome, Outcome::Stable);
    assert_eq!(d.default_slot(), Slot::B);
}
