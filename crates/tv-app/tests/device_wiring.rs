use std::cell::RefCell;
use std::rc::Rc;

use tv_app::device_input::{EventSource, InputRouter, devices_wanted};
use tv_core::input::{Event, KeyName, Mods};
use tv_core::remote::{DEDUP_SECS, EV_KEY, EvdevDecoder, cec_event};

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Vec<Event>>>);

impl EventSource for Fake {
    fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

fn press(key: KeyName, down: bool) -> Event {
    Event::Key {
        key,
        down,
        mods: Mods::default(),
        repeat: false,
    }
}

fn router() -> (InputRouter, Fake) {
    let fake = Fake::default();
    (InputRouter::new(Some(Box::new(fake.clone()))), fake)
}

fn keys(events: &[Event]) -> Vec<(KeyName, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Key { key, down, .. } => Some((*key, *down)),
            _ => None,
        })
        .collect()
}

#[test]
fn window_and_evdev_copy_of_ok_reaches_app_once() {
    let (mut r, fake) = router();
    let mut dec = EvdevDecoder::new();
    let mut delivered = Vec::new();
    if r.window_key(KeyName::Enter, true, false, 10.000) {
        delivered.push((KeyName::Enter, true));
    }
    fake.0.borrow_mut().extend(dec.feed(EV_KEY, 28, 1));
    delivered.extend(keys(&r.poll(10.020)));
    assert_eq!(delivered, vec![(KeyName::Enter, true)]);
}

#[test]
fn evdev_copy_first_then_window_copy_is_dropped() {
    let (mut r, fake) = router();
    let mut dec = EvdevDecoder::new();
    fake.0.borrow_mut().extend(dec.feed(EV_KEY, 28, 1));
    let first = keys(&r.poll(5.000));
    assert_eq!(first, vec![(KeyName::Enter, true)]);
    assert!(!r.window_key(KeyName::Enter, true, false, 5.030));
}

#[test]
fn same_key_after_the_window_passes_twice() {
    let (mut r, fake) = router();
    assert!(r.window_key(KeyName::Enter, true, false, 1.0));
    fake.0.borrow_mut().push(press(KeyName::Enter, true));
    let later = keys(&r.poll(1.0 + DEDUP_SECS + 0.01));
    assert_eq!(later, vec![(KeyName::Enter, true)]);
}

#[test]
fn different_keys_inside_the_window_both_pass() {
    let (mut r, fake) = router();
    assert!(r.window_key(KeyName::Up, true, false, 2.0));
    fake.0.borrow_mut().push(press(KeyName::Down, true));
    assert_eq!(keys(&r.poll(2.01)), vec![(KeyName::Down, true)]);
}

#[test]
fn cec_key_codes_arrive_as_key_names_once() {
    let (mut r, fake) = router();
    let codes: [(u8, KeyName); 6] = [
        (0x00, KeyName::Enter),
        (0x01, KeyName::Up),
        (0x02, KeyName::Down),
        (0x03, KeyName::Left),
        (0x04, KeyName::Right),
        (0x0d, KeyName::Escape),
    ];
    let mut t = 3.0;
    let mut got = Vec::new();
    for (code, _) in codes {
        {
            let mut q = fake.0.borrow_mut();
            q.push(cec_event(code, true).unwrap());
            q.push(cec_event(code, false).unwrap());
        }
        t += 0.2;
        got.extend(keys(&r.poll(t)));
    }
    let expected: Vec<(KeyName, bool)> = codes
        .iter()
        .flat_map(|(_, n)| [(*n, true), (*n, false)])
        .collect();
    assert_eq!(got, expected);
    assert!(cec_event(0x44, true).is_none());
}

#[test]
fn cec_ok_mirrored_by_window_within_50ms_is_deduped() {
    let (mut r, fake) = router();
    fake.0.borrow_mut().push(cec_event(0x00, true).unwrap());
    assert_eq!(keys(&r.poll(7.000)), vec![(KeyName::Enter, true)]);
    assert!(!r.window_key(KeyName::Enter, true, false, 7.040));
    assert!(r.window_key(KeyName::Enter, true, false, 7.200));
}

#[test]
fn held_key_repeats_are_never_dropped() {
    let (mut r, fake) = router();
    let mut dec = EvdevDecoder::new();
    assert!(r.window_key(KeyName::Right, true, false, 4.00));
    fake.0.borrow_mut().extend(dec.feed(EV_KEY, 106, 2));
    assert_eq!(keys(&r.poll(4.01)), vec![(KeyName::Right, true)]);
}

#[test]
fn devices_are_read_only_in_kiosk_or_with_evdev() {
    assert!(!devices_wanted(false, false));
    assert!(devices_wanted(true, false));
    assert!(devices_wanted(false, true));
    assert!(devices_wanted(true, true));
    let off = InputRouter::from_env(false, false);
    assert!(!off.reads_devices());
    let mut off = off;
    assert!(off.poll(1.0).is_empty());
    let (on, _) = router();
    assert!(on.reads_devices());
}

fn record(code: u16, value: i32) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[16..18].copy_from_slice(&EV_KEY.to_le_bytes());
    b[18..20].copy_from_slice(&code.to_le_bytes());
    b[20..24].copy_from_slice(&value.to_le_bytes());
    b
}

#[test]
fn evdev_f3_and_remote_red_toggle_the_debug_overlay_through_the_app() {
    for code in [61u16, 398] {
        let mut app = tv_app::app::App::new();
        app.wait_loaded();
        let mut dec = EvdevDecoder::new();
        assert!(!app.debug_osd.shown);
        for round in 1..=2 {
            for value in [1, 0] {
                for ev in dec.feed_record(&record(code, value)) {
                    app.input(ev);
                }
            }
            assert_eq!(app.debug_osd.shown, round == 1, "evdev code {code} press {round}");
        }
    }
}

#[test]
fn every_app_action_key_is_reachable_from_evdev_and_webos() {
    use tv_app::webos_host::{HostEvent, Out, translate};
    let actions = [
        (KeyName::F11, 87u16, None),
        (KeyName::Info, 358, Some(495)),
        (KeyName::DebugOverlay, 61, Some(486)),
    ];
    for (action, evdev, webos) in actions {
        assert_eq!(tv_core::remote::evdev_key(evdev), Some(action), "evdev {action:?}");
        if let Some(scancode) = webos {
            let out = translate(HostEvent::Key {
                scancode,
                down: true,
                repeat: false,
            });
            assert!(
                out.iter().any(|o| matches!(o, Out::Input(Event::Key { key, .. }) if *key == action)),
                "webos {action:?}: {out:?}"
            );
        }
    }
    assert_eq!(tv_core::remote::evdev_key(398), Some(KeyName::DebugOverlay));
}
