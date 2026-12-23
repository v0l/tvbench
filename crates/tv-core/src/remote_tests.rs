use crate::remote::*;
use glass_bench_core::input::{Event, KeyName, Mods};

const RC_RECORDING: &str = include_str!("../tests/fixtures/rc_ok_back.hex");
const PROC_DEVICES: &str = include_str!("../tests/fixtures/proc_bus_input_devices.txt");

fn record(kind: u16, code: u16, value: i32) -> Vec<u8> {
    let mut b = vec![0u8; 16];
    b.extend(kind.to_le_bytes());
    b.extend(code.to_le_bytes());
    b.extend(value.to_le_bytes());
    b
}

fn recorded_records() -> Vec<Vec<u8>> {
    RC_RECORDING
        .lines()
        .map(|l| {
            let hex: String = l.split_whitespace().collect();
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect()
        })
        .collect()
}

fn key(key: KeyName, down: bool, repeat: bool) -> Event {
    Event::Key {
        key,
        down,
        mods: Mods::default(),
        repeat,
    }
}

#[test]
fn parses_a_kernel_input_event_record() {
    assert_eq!(parse_record(&record(1, 28, 1)), Some((1, 28, 1)));
    assert_eq!(parse_record(&[0u8; 10]), None);
}

#[test]
fn recorded_rc_keymap_events_become_ok_back_and_up() {
    let mut d = EvdevDecoder::new();
    let events: Vec<Event> = recorded_records()
        .iter()
        .flat_map(|r| d.feed_record(r))
        .collect();
    assert_eq!(
        events,
        vec![
            key(KeyName::Enter, true, false),
            key(KeyName::Enter, false, false),
            key(KeyName::Escape, true, false),
            key(KeyName::Escape, false, false),
            key(KeyName::Up, true, false),
            key(KeyName::Up, true, true),
            key(KeyName::Up, false, false),
        ]
    );
}

#[test]
fn every_remote_key_maps_to_the_one_key_set() {
    assert_eq!(evdev_key(103), Some(KeyName::Up));
    assert_eq!(evdev_key(108), Some(KeyName::Down));
    assert_eq!(evdev_key(105), Some(KeyName::Left));
    assert_eq!(evdev_key(106), Some(KeyName::Right));
    assert_eq!(evdev_key(352), Some(KeyName::Enter));
    assert_eq!(evdev_key(158), Some(KeyName::Escape));
    assert_eq!(evdev_key(174), Some(KeyName::Escape));
    assert_eq!(evdev_key(9999), None);
}

#[test]
fn cec_user_control_codes_map_to_navigation() {
    assert_eq!(cec_key(0x72), Some(KeyName::DebugOverlay));
    assert_eq!(cec_key(0x00), Some(KeyName::Enter));
    assert_eq!(cec_key(0x01), Some(KeyName::Up));
    assert_eq!(cec_key(0x02), Some(KeyName::Down));
    assert_eq!(cec_key(0x03), Some(KeyName::Left));
    assert_eq!(cec_key(0x04), Some(KeyName::Right));
    assert_eq!(cec_key(0x0d), Some(KeyName::Escape));
    assert_eq!(cec_key(0x09), Some(KeyName::Home));
    assert_eq!(cec_key(0x44), Some(KeyName::Play));
    assert_eq!(cec_key(0x45), Some(KeyName::Stop));
    assert_eq!(cec_key(0x46), Some(KeyName::Pause));
    assert_eq!(cec_key(0x48), Some(KeyName::Rewind));
    assert_eq!(cec_key(0x49), Some(KeyName::FastForward));
    assert_eq!(cec_key(0x47), None);
    assert_eq!(
        cec_event(0x00, true),
        Some(key(KeyName::Enter, true, false))
    );
}

#[test]
fn keyboard_letters_type_text_and_shift_uppercases() {
    let mut d = EvdevDecoder::new();
    assert!(d.feed(1, 42, 1).is_empty());
    let out = d.feed(1, 30, 1);
    assert_eq!(out.len(), 2);
    assert_eq!(out[1], Event::Text("A".into()));
    d.feed(1, 42, 0);
    assert_eq!(
        d.feed(1, 30, 0),
        vec![key(KeyName::Char('a'), false, false)]
    );
}

#[test]
fn ctrl_chords_do_not_type_text() {
    let mut d = EvdevDecoder::new();
    d.feed(1, 29, 1);
    let out = d.feed(1, 46 - 1, 1);
    assert_eq!(out.len(), 1);
    match &out[0] {
        Event::Key { mods, .. } => assert!(mods.ctrl),
        e => panic!("{e:?}"),
    }
}

#[test]
fn rc_cec_keymap_codes_from_the_kernel_map_to_navigation() {
    let kernel_codes = [
        (0x160u16, KeyName::Enter),
        (103, KeyName::Up),
        (108, KeyName::Down),
        (105, KeyName::Left),
        (106, KeyName::Right),
        (174, KeyName::Escape),
        (158, KeyName::Escape),
        (0x26a, KeyName::Home),
        (164, KeyName::PlayPause),
        (166, KeyName::Stop),
        (168, KeyName::Rewind),
        (207, KeyName::Play),
        (208, KeyName::FastForward),
        (119, KeyName::Pause),
        (402, KeyName::PageUp),
        (403, KeyName::PageDown),
    ];
    for (code, key) in kernel_codes {
        assert_eq!(evdev_key(code), Some(key), "code {code}");
    }
}

#[test]
fn non_key_events_are_ignored() {
    let mut d = EvdevDecoder::new();
    assert!(d.feed(0, 0, 0).is_empty());
    assert!(d.feed(4, 4, 28).is_empty());
}

#[test]
fn finds_the_cec_and_keyboard_devices_in_proc() {
    let devs = parse_proc_devices(PROC_DEVICES);
    assert_eq!(devs.len(), 3);
    let usable: Vec<&str> = devs
        .iter()
        .filter(|d| d.is_remote_or_keyboard())
        .map(|d| d.event.as_str())
        .collect();
    assert_eq!(usable, vec!["event0", "event1"]);
    let cec = devs.iter().find(|d| d.name == "rc-cec").unwrap();
    assert!(cec.has_key(28) && cec.has_key(158) && !cec.has_key(30));
    assert_eq!(cec.path(), "/dev/input/event1");
}

#[test]
fn holding_the_power_or_menu_key_fires_once_and_a_tap_never_does() {
    use crate::remote::{KEY_MENU, KEY_POWER, POWER_HOLD_SECS, PowerHold};
    for code in [KEY_POWER, KEY_MENU] {
        let mut h = PowerHold::default();
        assert!(!h.feed(code, 1, 0.0));
        assert!(!h.feed(code, 0, 0.2));
        assert!(!h.feed(code, 1, 1.0));
        assert!(!h.feed(code, 2, 1.0 + POWER_HOLD_SECS * 0.5));
        assert!(h.feed(code, 2, 1.0 + POWER_HOLD_SECS + 0.05));
        assert!(!h.feed(code, 2, 3.0));
        assert!(!h.feed(code, 0, 3.5));
        assert!(!h.feed(code, 1, 4.0));
        assert!(h.feed(code, 0, 4.0 + POWER_HOLD_SECS + 0.1));
    }
    let mut h = PowerHold::default();
    assert!(!h.feed(28, 1, 0.0));
    assert!(!h.feed(28, 2, 5.0));
}

#[test]
fn the_same_press_from_window_and_device_counts_once() {
    let mut d = Dedup::new();
    assert!(d.accept(Source::Window, KeyName::Enter, true, false, 1.0));
    assert!(!d.accept(Source::Device, KeyName::Enter, true, false, 1.01));
    assert!(d.accept(Source::Device, KeyName::Enter, false, false, 1.02));
    assert!(d.accept(Source::Device, KeyName::Enter, true, false, 1.5));
    assert!(d.accept(Source::Window, KeyName::Enter, true, true, 1.51));
}
