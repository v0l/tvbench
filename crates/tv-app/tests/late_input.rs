use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use glass_bench_core::input::{Event, KeyName};
use tv_app::device_input::watch_paths;

const REMOTE: &str = "I: Bus=0019 Vendor=0001 Product=0001 Version=0100\nN: Name=\"rc-cec\"\nP: Phys=cec0/input0\nH: Handlers=kbd event1\nB: PROP=0\nB: EV=100013\nB: KEY=100000000 0 0 40000000 168000000000 10000000\n";
const KEYBOARD: &str = "I: Bus=0003 Vendor=046d Product=c52b Version=0111\nN: Name=\"Logitech USB Receiver Keyboard\"\nP: Phys=usb-0000:01:00.0-1/input0\nH: Handlers=sysrq kbd leds event0\nB: PROP=0\nB: EV=120013\nB: KEY=168000000000 50000000\n\n";

fn record(code: u16, value: i32) -> Vec<u8> {
    let mut r = vec![0u8; 16];
    r.extend(1u16.to_le_bytes());
    r.extend(code.to_le_bytes());
    r.extend(value.to_le_bytes());
    r
}

#[test]
fn a_remote_that_appears_after_the_launcher_started_is_picked_up() {
    let dir = tempfile::tempdir().unwrap();
    let proc_path = dir.path().join("devices");
    let input = dir.path().join("input");
    std::fs::create_dir(&input).unwrap();
    std::fs::write(&proc_path, KEYBOARD).unwrap();
    let (tx, rx) = channel();
    let (p, i) = (
        proc_path.to_string_lossy().into_owned(),
        input.to_string_lossy().into_owned(),
    );
    thread::spawn(move || watch_paths(p, i, Duration::from_millis(20), tx));
    thread::sleep(Duration::from_millis(100));
    assert!(rx.try_recv().is_err());

    let mut bytes = record(103, 1);
    bytes.extend(record(103, 0));
    std::fs::write(input.join("event1"), bytes).unwrap();
    std::fs::write(&proc_path, format!("{KEYBOARD}{REMOTE}")).unwrap();

    let first = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("late rc-cec device was not opened");
    assert!(matches!(
        first,
        Event::Key {
            key: KeyName::Up,
            down: true,
            ..
        }
    ));
}

#[test]
fn a_device_node_that_cannot_be_opened_yet_is_retried() {
    let dir = tempfile::tempdir().unwrap();
    let proc_path = dir.path().join("devices");
    let input = dir.path().join("input");
    std::fs::create_dir(&input).unwrap();
    std::fs::write(&proc_path, REMOTE).unwrap();
    let (tx, rx) = channel();
    let (p, i) = (
        proc_path.to_string_lossy().into_owned(),
        input.to_string_lossy().into_owned(),
    );
    thread::spawn(move || watch_paths(p, i, Duration::from_millis(20), tx));
    thread::sleep(Duration::from_millis(100));
    std::fs::write(input.join("event1"), record(0x26a, 1)).unwrap();
    let ev = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("node created later was not opened");
    assert!(matches!(
        ev,
        Event::Key {
            key: KeyName::Home,
            down: true,
            ..
        }
    ));
}

#[test]
fn a_device_that_went_away_and_came_back_on_the_same_node_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let proc_path = dir.path().join("devices");
    let input = dir.path().join("input");
    std::fs::create_dir(&input).unwrap();
    std::fs::write(&proc_path, REMOTE).unwrap();
    std::fs::write(input.join("event1"), record(103, 1)).unwrap();
    let (tx, rx) = channel();
    let (p, i) = (
        proc_path.to_string_lossy().into_owned(),
        input.to_string_lossy().into_owned(),
    );
    thread::spawn(move || watch_paths(p, i, Duration::from_millis(20), tx));
    let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(
        first,
        Event::Key {
            key: KeyName::Up,
            ..
        }
    ));
    thread::sleep(Duration::from_millis(200));
    std::fs::write(input.join("event1"), record(108, 1)).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut saw_down = false;
    while std::time::Instant::now() < deadline && !saw_down {
        if let Ok(Event::Key {
            key: KeyName::Down, ..
        }) = rx.recv_timeout(Duration::from_millis(200))
        {
            saw_down = true;
        }
    }
    assert!(
        saw_down,
        "the node was never opened again after the device went away"
    );
}
