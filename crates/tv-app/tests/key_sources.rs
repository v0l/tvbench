use std::collections::BTreeSet;

use tv_app::webos_host::{HostEvent, Out, translate};
use tv_app::webos_input::TABLE;
use tv_app::winit_keys::key_name;
use tv_core::input::{Event, KeyName};
use tv_core::remote::evdev_key;
use winit::keyboard::{Key, NamedKey};

const NOT_ON_WINIT: &[KeyName] = &[];
const NOT_ON_EVDEV: &[KeyName] = &[];
const NOT_ON_WEBOS: &[KeyName] = &[
    KeyName::Space,
    KeyName::Backspace,
    KeyName::Delete,
    KeyName::Tab,
    KeyName::Home,
    KeyName::End,
    KeyName::PageUp,
    KeyName::PageDown,
    KeyName::F11,
    KeyName::PlayPause,
];

fn winit_keys() -> BTreeSet<usize> {
    let named = [
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
        NamedKey::Enter,
        NamedKey::Space,
        NamedKey::Escape,
        NamedKey::Backspace,
        NamedKey::Delete,
        NamedKey::Tab,
        NamedKey::Home,
        NamedKey::End,
        NamedKey::PageUp,
        NamedKey::PageDown,
        NamedKey::F1,
        NamedKey::F2,
        NamedKey::F3,
        NamedKey::F4,
        NamedKey::F5,
        NamedKey::F6,
        NamedKey::F7,
        NamedKey::F8,
        NamedKey::F9,
        NamedKey::F10,
        NamedKey::F11,
        NamedKey::F12,
        NamedKey::Info,
        NamedKey::ColorF0Red,
        NamedKey::MediaPlay,
        NamedKey::MediaPause,
        NamedKey::MediaPlayPause,
        NamedKey::MediaStop,
        NamedKey::MediaRewind,
        NamedKey::MediaFastForward,
        NamedKey::ChannelUp,
        NamedKey::ChannelDown,
        NamedKey::ColorF1Green,
        NamedKey::ColorF2Yellow,
        NamedKey::ColorF3Blue,
    ];
    named
        .into_iter()
        .filter_map(|n| key_name(&Key::Named(n)).named_index())
        .collect()
}

fn evdev_keys() -> BTreeSet<usize> {
    (0..=u16::MAX)
        .filter_map(|code| evdev_key(code)?.named_index())
        .collect()
}

fn webos_keys() -> BTreeSet<usize> {
    TABLE
        .iter()
        .flat_map(|entry| {
            translate(HostEvent::Key {
                scancode: entry.scancode,
                down: true,
                repeat: false,
            })
        })
        .filter_map(|out| match out {
            Out::Input(Event::Key { key, .. }) => key.named_index(),
            _ => None,
        })
        .collect()
}

fn missing(reached: &BTreeSet<usize>) -> Vec<KeyName> {
    KeyName::NAMED
        .iter()
        .copied()
        .filter(|k| !reached.contains(&k.named_index().unwrap()))
        .collect()
}

fn assert_only_these_are_missing(source: &str, reached: BTreeSet<usize>, allowed: &[KeyName]) {
    assert_eq!(
        missing(&reached),
        allowed.to_vec(),
        "{source}: every named key must come from this source's key map, and the exception list must match exactly"
    );
}

#[test]
fn every_named_key_comes_from_the_winit_map() {
    assert_only_these_are_missing("winit", winit_keys(), NOT_ON_WINIT);
}

#[test]
fn every_named_key_comes_from_the_evdev_map() {
    assert_only_these_are_missing("evdev", evdev_keys(), NOT_ON_EVDEV);
}

#[test]
fn every_named_key_comes_from_the_webos_map_except_keyboard_only_keys() {
    assert_only_these_are_missing("webos", webos_keys(), NOT_ON_WEBOS);
}

#[test]
fn the_remote_action_keys_are_on_every_source() {
    for action in [
        KeyName::Info,
        KeyName::DebugOverlay,
        KeyName::Play,
        KeyName::Pause,
        KeyName::Stop,
        KeyName::Rewind,
        KeyName::FastForward,
        KeyName::ChannelUp,
        KeyName::ChannelDown,
        KeyName::Green,
        KeyName::Yellow,
        KeyName::Blue,
    ] {
        let i = action.named_index().unwrap();
        assert!(winit_keys().contains(&i), "winit {action:?}");
        assert!(evdev_keys().contains(&i), "evdev {action:?}");
        assert!(webos_keys().contains(&i), "webos {action:?}");
    }
}
