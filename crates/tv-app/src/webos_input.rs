use tv_core::input::KeyName;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    Play,
    Pause,
    PlayPause,
    Stop,
    Rewind,
    FastForward,
    ChannelUp,
    ChannelDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    Red,
    Green,
    Yellow,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LgKey {
    Nav(KeyName),
    Digit(char),
    Media(MediaKey),
    Colour(Colour),
    Info,
    Exit,
    CursorShown,
    CursorHidden,
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub scancode: i32,
    pub name: &'static str,
    pub key: LgKey,
    pub recorded: bool,
}

const fn e(scancode: i32, name: &'static str, key: LgKey) -> Entry {
    Entry {
        scancode,
        name,
        key,
        recorded: false,
    }
}

const fn r(scancode: i32, name: &'static str, key: LgKey) -> Entry {
    Entry {
        scancode,
        name,
        key,
        recorded: true,
    }
}

pub const TABLE: &[Entry] = &[
    r(82, "Up", LgKey::Nav(KeyName::Up)),
    r(81, "Down", LgKey::Nav(KeyName::Down)),
    r(80, "Left", LgKey::Nav(KeyName::Left)),
    r(79, "Right", LgKey::Nav(KeyName::Right)),
    r(40, "OK", LgKey::Nav(KeyName::Enter)),
    e(88, "OK (keypad)", LgKey::Nav(KeyName::Enter)),
    e(158, "OK (return2)", LgKey::Nav(KeyName::Enter)),
    r(482, "Back", LgKey::Nav(KeyName::Escape)),
    e(270, "Back (ac back)", LgKey::Nav(KeyName::Escape)),
    e(41, "Back (escape)", LgKey::Nav(KeyName::Escape)),
    e(505, "Exit", LgKey::Exit),
    e(495, "Guide", LgKey::Info),
    e(486, "Red", LgKey::Colour(Colour::Red)),
    e(487, "Green", LgKey::Colour(Colour::Green)),
    e(488, "Yellow", LgKey::Colour(Colour::Yellow)),
    e(489, "Blue", LgKey::Colour(Colour::Blue)),
    e(261, "Play", LgKey::Media(MediaKey::Play)),
    e(72, "Pause", LgKey::Media(MediaKey::Pause)),
    e(260, "Stop", LgKey::Media(MediaKey::Stop)),
    e(285, "Rewind", LgKey::Media(MediaKey::Rewind)),
    e(286, "Fast forward", LgKey::Media(MediaKey::FastForward)),
    e(480, "Channel up", LgKey::Media(MediaKey::ChannelUp)),
    e(481, "Channel down", LgKey::Media(MediaKey::ChannelDown)),
    r(484, "Cursor shown", LgKey::CursorShown),
    r(485, "Cursor hidden", LgKey::CursorHidden),
    e(30, "1", LgKey::Digit('1')),
    e(31, "2", LgKey::Digit('2')),
    e(32, "3", LgKey::Digit('3')),
    e(33, "4", LgKey::Digit('4')),
    e(34, "5", LgKey::Digit('5')),
    e(35, "6", LgKey::Digit('6')),
    e(36, "7", LgKey::Digit('7')),
    e(37, "8", LgKey::Digit('8')),
    e(38, "9", LgKey::Digit('9')),
    e(39, "0", LgKey::Digit('0')),
    e(340, "1 (remote)", LgKey::Digit('1')),
    e(341, "2 (remote)", LgKey::Digit('2')),
    e(342, "3 (remote)", LgKey::Digit('3')),
    e(343, "4 (remote)", LgKey::Digit('4')),
    e(344, "5 (remote)", LgKey::Digit('5')),
    e(345, "6 (remote)", LgKey::Digit('6')),
    e(346, "7 (remote)", LgKey::Digit('7')),
    e(347, "8 (remote)", LgKey::Digit('8')),
    e(348, "9 (remote)", LgKey::Digit('9')),
    e(349, "0 (remote)", LgKey::Digit('0')),
];

pub const HOME_SCANCODE: i32 = 384;

pub fn lg_key(scancode: i32) -> Option<LgKey> {
    TABLE
        .iter()
        .find(|entry| entry.scancode == scancode)
        .map(|entry| entry.key)
}

pub fn unrecorded() -> Vec<&'static str> {
    TABLE
        .iter()
        .filter(|entry| !entry.recorded)
        .map(|entry| entry.name)
        .collect()
}

pub fn hint_names() -> Hints {
    Hints {
        arrows: "Arrows",
        select: "OK",
        back: "Back",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hints {
    pub arrows: &'static str,
    pub select: &'static str,
    pub back: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scancode_in_the_table_is_unique() {
        let mut seen = std::collections::HashSet::new();
        for entry in TABLE {
            assert!(seen.insert(entry.scancode), "{} repeated", entry.name);
        }
    }

    #[test]
    fn every_row_looks_up_to_its_own_key() {
        for entry in TABLE {
            assert_eq!(lg_key(entry.scancode), Some(entry.key), "{}", entry.name);
        }
    }

    #[test]
    fn arrows_map_to_the_four_directions() {
        assert_eq!(lg_key(82), Some(LgKey::Nav(KeyName::Up)));
        assert_eq!(lg_key(81), Some(LgKey::Nav(KeyName::Down)));
        assert_eq!(lg_key(80), Some(LgKey::Nav(KeyName::Left)));
        assert_eq!(lg_key(79), Some(LgKey::Nav(KeyName::Right)));
    }

    #[test]
    fn ok_maps_to_enter_on_all_three_codes() {
        for code in [40, 88, 158] {
            assert_eq!(lg_key(code), Some(LgKey::Nav(KeyName::Enter)));
        }
    }

    #[test]
    fn the_webos_back_key_maps_to_back() {
        assert_eq!(lg_key(482), Some(LgKey::Nav(KeyName::Escape)));
        assert_eq!(lg_key(270), Some(LgKey::Nav(KeyName::Escape)));
    }

    #[test]
    fn home_is_reserved_by_the_tv_and_never_mapped() {
        assert_eq!(lg_key(HOME_SCANCODE), None);
    }

    #[test]
    fn colour_keys_map_to_their_colours() {
        assert_eq!(lg_key(486), Some(LgKey::Colour(Colour::Red)));
        assert_eq!(lg_key(487), Some(LgKey::Colour(Colour::Green)));
        assert_eq!(lg_key(488), Some(LgKey::Colour(Colour::Yellow)));
        assert_eq!(lg_key(489), Some(LgKey::Colour(Colour::Blue)));
    }

    #[test]
    fn media_keys_map_to_their_actions() {
        assert_eq!(lg_key(261), Some(LgKey::Media(MediaKey::Play)));
        assert_eq!(lg_key(72), Some(LgKey::Media(MediaKey::Pause)));
        assert_eq!(lg_key(260), Some(LgKey::Media(MediaKey::Stop)));
        assert_eq!(lg_key(285), Some(LgKey::Media(MediaKey::Rewind)));
        assert_eq!(lg_key(286), Some(LgKey::Media(MediaKey::FastForward)));
    }

    #[test]
    fn channel_keys_zap() {
        assert_eq!(lg_key(480), Some(LgKey::Media(MediaKey::ChannelUp)));
        assert_eq!(lg_key(481), Some(LgKey::Media(MediaKey::ChannelDown)));
    }

    #[test]
    fn number_keys_map_to_their_digits_on_both_code_ranges() {
        let digits = "1234567890";
        for (i, c) in digits.chars().enumerate() {
            assert_eq!(lg_key(30 + i as i32), Some(LgKey::Digit(c)));
            assert_eq!(lg_key(340 + i as i32), Some(LgKey::Digit(c)));
        }
    }

    #[test]
    fn cursor_show_and_hide_arrive_as_keys() {
        assert_eq!(lg_key(484), Some(LgKey::CursorShown));
        assert_eq!(lg_key(485), Some(LgKey::CursorHidden));
    }

    #[test]
    fn exit_and_guide_are_mapped() {
        assert_eq!(lg_key(505), Some(LgKey::Exit));
        assert_eq!(lg_key(495), Some(LgKey::Info));
    }

    #[test]
    fn an_unknown_scancode_maps_to_nothing() {
        assert_eq!(lg_key(9999), None);
    }

    #[test]
    fn only_the_keys_seen_on_the_c4_are_recorded() {
        let recorded: Vec<&str> = TABLE.iter().filter(|e| e.recorded).map(|e| e.name).collect();
        assert_eq!(
            recorded,
            ["Up", "Down", "Left", "Right", "OK", "Back", "Cursor shown", "Cursor hidden"]
        );
        assert_eq!(unrecorded().len(), TABLE.len() - 8);
    }

    #[test]
    fn the_hint_bar_uses_the_remote_names() {
        let h = hint_names();
        assert_eq!((h.select, h.back), ("OK", "Back"));
    }
}
