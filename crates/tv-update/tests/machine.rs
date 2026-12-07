use tv_update::autoboot::{Autoboot, ParseError};
use tv_update::machine::{BootEnv, Effect, Layout, Slot, State};

fn env(default: u32, tryboot: u32, booted: u32, flag: bool) -> BootEnv {
    BootEnv {
        autoboot: Autoboot { default, tryboot },
        booted_partition: booted,
        tryboot_flag: flag,
        layout: Layout::default(),
    }
}

#[test]
fn autoboot_text_round_trips() {
    let text = "[all]\ntryboot_a_b=1\nboot_partition=2\n[tryboot]\nboot_partition=3\n";
    let ab = Autoboot::parse(text).unwrap();
    assert_eq!(
        ab,
        Autoboot {
            default: 2,
            tryboot: 3
        }
    );
    assert_eq!(ab.render(), text);
    assert_eq!(
        ab.swapped(),
        Autoboot {
            default: 3,
            tryboot: 2
        }
    );
}

#[test]
fn autoboot_parse_rejects_files_without_both_sections() {
    assert_eq!(
        Autoboot::parse("[all]\nboot_partition=2\n"),
        Err(ParseError::Missing("[tryboot] boot_partition"))
    );
    assert_eq!(
        Autoboot::parse("[tryboot]\nboot_partition=3\n"),
        Err(ParseError::Missing("[all] boot_partition"))
    );
    assert!(matches!(
        Autoboot::parse("[all]\nboot_partition=x\n[tryboot]\nboot_partition=3\n"),
        Err(ParseError::Number(_))
    ));
}

#[test]
fn primary_is_the_default_partition_and_current_is_the_booted_one() {
    let e = env(3, 2, 2, true);
    assert_eq!(e.get_primary(), Ok(Slot::B));
    assert_eq!(e.get_current(), Ok(Slot::A));
    assert!(env(2, 3, 3, true).is_trial());
    assert!(!env(2, 3, 2, false).is_trial());
    assert!(!env(2, 3, 3, false).is_trial());
}

#[test]
fn state_is_good_for_the_booted_slot_and_for_any_slot_during_a_trial() {
    assert_eq!(env(2, 3, 2, false).get_state(Slot::A), Ok(State::Good));
    assert_eq!(env(2, 3, 2, false).get_state(Slot::B), Ok(State::Bad));
    assert_eq!(env(2, 3, 3, true).get_state(Slot::B), Ok(State::Good));
    assert_eq!(env(2, 3, 3, true).get_state(Slot::A), Ok(State::Good));
}

#[test]
fn set_primary_to_the_other_slot_sets_the_one_shot_flag_and_leaves_the_file() {
    let e = env(2, 3, 2, false);
    assert_eq!(e.set_primary(Slot::B), Ok(vec![Effect::SetTryboot]));
}

#[test]
fn set_primary_to_the_running_default_is_a_no_op_outside_a_trial() {
    let e = env(2, 3, 2, false);
    assert_eq!(e.set_primary(Slot::A), Ok(vec![]));
}

#[test]
fn set_primary_during_a_trial_commits_by_swapping_the_file() {
    let e = env(2, 3, 3, true);
    let swapped = Autoboot {
        default: 3,
        tryboot: 2,
    }
    .render();
    assert_eq!(
        e.set_primary(Slot::B),
        Ok(vec![Effect::WriteAutoboot(swapped)])
    );
}

#[test]
fn marking_the_trial_slot_good_commits() {
    let e = env(2, 3, 3, true);
    let swapped = Autoboot {
        default: 3,
        tryboot: 2,
    }
    .render();
    assert_eq!(
        e.set_state(Slot::B, State::Good),
        Ok(vec![Effect::WriteAutoboot(swapped)])
    );
}

#[test]
fn marking_the_default_slot_good_changes_nothing() {
    let e = env(2, 3, 2, false);
    assert_eq!(e.set_state(Slot::A, State::Good), Ok(vec![]));
}

#[test]
fn marking_a_slot_bad_never_moves_the_default() {
    for e in [env(2, 3, 2, false), env(2, 3, 3, true)] {
        for slot in [Slot::A, Slot::B] {
            assert_eq!(e.set_state(slot, State::Bad), Ok(vec![]));
        }
    }
}

#[test]
fn an_unknown_boot_partition_is_an_error_not_a_guess() {
    let e = env(2, 3, 7, false);
    assert!(e.get_current().is_err());
}
