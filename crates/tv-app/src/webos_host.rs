use tv_core::input::{Button, Event, KeyName, Mods, Point};

use crate::webos_input::{Colour, LgKey, MediaKey, lg_key};

pub const DEFAULT_SIZE: (u32, u32) = (1920, 1080);

pub const ACCESS_POLICY_HINTS: &[&str] = &["SDL_WEBOS_ACCESS_POLICY_KEYS_BACK"];

pub const TV_PULSE_SOCKET: &str = "/var/run/pulse/native";

pub fn pulse_server(current: Option<&str>, socket_exists: bool) -> Option<String> {
    if current.is_some() || !socket_exists {
        return None;
    }
    Some(format!("unix:{TV_PULSE_SOCKET}"))
}

pub trait WindowHost {
    fn output_modes(&self) -> Vec<(u32, u32)>;
    fn create_fullscreen(&mut self, size: (u32, u32)) -> Result<(u32, u32), String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowConfig {
    pub size: (u32, u32),
    pub note: Option<String>,
}

pub fn parse_size(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.trim().split_once('x')?;
    let w: u32 = w.parse().ok()?;
    let h: u32 = h.parse().ok()?;
    (w > 0 && h > 0).then_some((w, h))
}

pub fn select_window(modes: &[(u32, u32)], requested: Option<(u32, u32)>) -> WindowConfig {
    let listed = |s: (u32, u32)| modes.is_empty() || modes.contains(&s);
    if let Some(r) = requested {
        if listed(r) {
            return WindowConfig {
                size: r,
                note: None,
            };
        }
        let size = fallback(modes);
        return WindowConfig {
            size,
            note: Some(format!(
                "requested {}x{} is not an output mode, using {}x{}",
                r.0, r.1, size.0, size.1
            )),
        };
    }
    WindowConfig {
        size: fallback(modes),
        note: None,
    }
}

fn fallback(modes: &[(u32, u32)]) -> (u32, u32) {
    if modes.is_empty() || modes.contains(&DEFAULT_SIZE) {
        return DEFAULT_SIZE;
    }
    modes
        .iter()
        .copied()
        .filter(|m| m.0 <= DEFAULT_SIZE.0 && m.1 <= DEFAULT_SIZE.1)
        .max_by_key(|m| m.0 * m.1)
        .or_else(|| modes.iter().copied().min_by_key(|m| m.0 * m.1))
        .unwrap_or(DEFAULT_SIZE)
}

pub fn open_window(
    host: &mut dyn WindowHost,
    requested: Option<(u32, u32)>,
) -> Result<WindowConfig, String> {
    let mut config = select_window(&host.output_modes(), requested);
    let actual = host.create_fullscreen(config.size)?;
    if actual != config.size {
        config.note = Some(format!(
            "asked for {}x{}, the window is {}x{}",
            config.size.0, config.size.1, actual.0, actual.1
        ));
        config.size = actual;
    }
    Ok(config)
}

pub fn pick_present_mode(supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if supported.contains(&wgpu::PresentMode::Fifo) {
        wgpu::PresentMode::Fifo
    } else {
        supported
            .first()
            .copied()
            .unwrap_or(wgpu::PresentMode::Fifo)
    }
}

pub fn describe_capabilities(
    formats: &[wgpu::TextureFormat],
    present_modes: &[wgpu::PresentMode],
    chosen: wgpu::PresentMode,
) -> String {
    format!(
        "surface formats {formats:?}, present modes {present_modes:?}, using {chosen:?}"
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HostEvent {
    Key {
        scancode: i32,
        down: bool,
        repeat: bool,
    },
    PointerMoved(f32, f32),
    PointerButton {
        button: u8,
        down: bool,
    },
    Wheel {
        dx: f32,
        dy: f32,
    },
    PointerEntered,
    PointerLeft,
    Resized(u32, u32),
    FocusGained,
    FocusLost,
    Quit,
    Background,
    Foreground,
    Terminating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Suspend,
    Resume,
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Input(Event),
    Media(MediaKey),
    Colour(Colour),
    Lifecycle(Lifecycle),
    Resize(u32, u32),
    Focus(bool),
}

fn key(key: KeyName, down: bool, repeat: bool) -> Out {
    Out::Input(Event::Key {
        key,
        down,
        mods: Mods::default(),
        repeat,
    })
}

pub fn translate(event: HostEvent) -> Vec<Out> {
    match event {
        HostEvent::Key {
            scancode,
            down,
            repeat,
        } => translate_key(scancode, down, repeat),
        HostEvent::PointerMoved(x, y) => vec![Out::Input(Event::PointerMoved(Point { x, y }))],
        HostEvent::PointerButton { button, down } => {
            let b = match button {
                1 => Button::Left,
                2 => Button::Middle,
                3 => Button::Right,
                4 => Button::Back,
                5 => Button::Forward,
                _ => return Vec::new(),
            };
            vec![Out::Input(Event::PointerButton { button: b, down })]
        }
        HostEvent::Wheel { dx, dy } => vec![Out::Input(Event::Wheel {
            dx,
            dy,
            lines: true,
            mods: Mods::default(),
        })],
        HostEvent::PointerEntered => Vec::new(),
        HostEvent::PointerLeft => vec![Out::Input(Event::PointerLeft)],
        HostEvent::Resized(w, h) => vec![Out::Resize(w.max(1), h.max(1))],
        HostEvent::FocusGained => vec![Out::Focus(true)],
        HostEvent::FocusLost => vec![Out::Focus(false)],
        HostEvent::Quit | HostEvent::Terminating => vec![Out::Lifecycle(Lifecycle::Close)],
        HostEvent::Background => vec![Out::Lifecycle(Lifecycle::Suspend)],
        HostEvent::Foreground => vec![Out::Lifecycle(Lifecycle::Resume)],
    }
}

fn translate_key(scancode: i32, down: bool, repeat: bool) -> Vec<Out> {
    let Some(mapped) = lg_key(scancode) else {
        return Vec::new();
    };
    match mapped {
        LgKey::Nav(k) => vec![key(k, down, repeat)],
        LgKey::Info => vec![key(KeyName::Info, down, repeat)],
        LgKey::Digit(c) => {
            let mut out = vec![key(KeyName::Char(c), down, repeat)];
            if down && !repeat {
                out.push(Out::Input(Event::Text(c.to_string())));
            }
            out
        }
        LgKey::Media(m) => {
            let repeats = matches!(m, MediaKey::Rewind | MediaKey::FastForward);
            if down && (!repeat || repeats) {
                vec![Out::Media(m)]
            } else {
                Vec::new()
            }
        }
        LgKey::Colour(Colour::Red) => vec![key(KeyName::DebugOverlay, down, repeat)],
        LgKey::Colour(c) => {
            if down && !repeat {
                vec![Out::Colour(c)]
            } else {
                Vec::new()
            }
        }
        LgKey::Exit => {
            if down {
                vec![Out::Lifecycle(Lifecycle::Close)]
            } else {
                Vec::new()
            }
        }
        LgKey::CursorHidden => {
            if down {
                vec![Out::Input(Event::PointerLeft)]
            } else {
                Vec::new()
            }
        }
        LgKey::CursorShown => Vec::new(),
    }
}

pub const SDL_QUIT: u32 = 0x100;
pub const SDL_APP_TERMINATING: u32 = 0x101;
pub const SDL_APP_DID_ENTER_BACKGROUND: u32 = 0x104;
pub const SDL_APP_DID_ENTER_FOREGROUND: u32 = 0x106;
pub const SDL_WINDOW_EVENT: u32 = 0x200;
pub const SDL_KEY_DOWN: u32 = 0x300;
pub const SDL_KEY_UP: u32 = 0x301;
pub const SDL_MOUSE_MOTION: u32 = 0x400;
pub const SDL_MOUSE_DOWN: u32 = 0x401;
pub const SDL_MOUSE_UP: u32 = 0x402;
pub const SDL_MOUSE_WHEEL: u32 = 0x403;

pub const SDL_EVENT_BYTES: usize = 56;

fn u32_at(raw: &[u8; SDL_EVENT_BYTES], at: usize) -> u32 {
    u32::from_ne_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]])
}

fn i32_at(raw: &[u8; SDL_EVENT_BYTES], at: usize) -> i32 {
    u32_at(raw, at) as i32
}

pub fn decode_sdl(raw: &[u8; SDL_EVENT_BYTES]) -> Option<HostEvent> {
    match u32_at(raw, 0) {
        SDL_QUIT => Some(HostEvent::Quit),
        SDL_APP_TERMINATING => Some(HostEvent::Terminating),
        SDL_APP_DID_ENTER_BACKGROUND => Some(HostEvent::Background),
        SDL_APP_DID_ENTER_FOREGROUND => Some(HostEvent::Foreground),
        t @ (SDL_KEY_DOWN | SDL_KEY_UP) => Some(HostEvent::Key {
            scancode: i32_at(raw, 20),
            down: t == SDL_KEY_DOWN,
            repeat: raw[17] != 0,
        }),
        SDL_MOUSE_MOTION => Some(HostEvent::PointerMoved(
            i32_at(raw, 20) as f32,
            i32_at(raw, 24) as f32,
        )),
        t @ (SDL_MOUSE_DOWN | SDL_MOUSE_UP) => Some(HostEvent::PointerButton {
            button: raw[16],
            down: t == SDL_MOUSE_DOWN,
        }),
        SDL_MOUSE_WHEEL => {
            let flipped = u32_at(raw, 24) == 1;
            let sign = if flipped { -1.0 } else { 1.0 };
            Some(HostEvent::Wheel {
                dx: i32_at(raw, 16) as f32 * sign,
                dy: i32_at(raw, 20) as f32 * sign,
            })
        }
        SDL_WINDOW_EVENT => match raw[12] {
            5 | 6 => Some(HostEvent::Resized(
                i32_at(raw, 16).max(1) as u32,
                i32_at(raw, 20).max(1) as u32,
            )),
            10 => Some(HostEvent::PointerEntered),
            11 => Some(HostEvent::PointerLeft),
            12 => Some(HostEvent::FocusGained),
            13 => Some(HostEvent::FocusLost),
            14 => Some(HostEvent::Quit),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tv_system_pulse_socket_is_named_for_cpal_unless_the_caller_set_one() {
        assert_eq!(
            pulse_server(None, true).as_deref(),
            Some("unix:/var/run/pulse/native")
        );
        assert_eq!(pulse_server(Some("unix:/tmp/x"), true), None);
        assert_eq!(pulse_server(None, false), None);
    }

    struct FakeHost {
        modes: Vec<(u32, u32)>,
        grant: Option<(u32, u32)>,
        asked: Vec<(u32, u32)>,
    }

    impl WindowHost for FakeHost {
        fn output_modes(&self) -> Vec<(u32, u32)> {
            self.modes.clone()
        }

        fn create_fullscreen(&mut self, size: (u32, u32)) -> Result<(u32, u32), String> {
            self.asked.push(size);
            Ok(self.grant.unwrap_or(size))
        }
    }

    fn tv() -> FakeHost {
        FakeHost {
            modes: vec![(1920, 1080), (3840, 2160), (1280, 720)],
            grant: None,
            asked: Vec::new(),
        }
    }

    fn raw(words: &[(usize, u32)]) -> [u8; SDL_EVENT_BYTES] {
        let mut b = [0u8; SDL_EVENT_BYTES];
        for (at, v) in words {
            b[*at..*at + 4].copy_from_slice(&v.to_ne_bytes());
        }
        b
    }

    fn sdl_key(down: bool, repeat: bool, scancode: i32) -> [u8; SDL_EVENT_BYTES] {
        let mut b = raw(&[
            (0, if down { SDL_KEY_DOWN } else { SDL_KEY_UP }),
            (20, scancode as u32),
        ]);
        b[17] = repeat as u8;
        b
    }

    #[test]
    fn the_window_opens_at_1080p_by_default() {
        let mut host = tv();
        let c = open_window(&mut host, None).unwrap();
        assert_eq!(c.size, (1920, 1080));
        assert_eq!(host.asked, vec![(1920, 1080)]);
        assert_eq!(c.note, None);
    }

    #[test]
    fn a_listed_4k_request_is_honoured() {
        let mut host = tv();
        let c = open_window(&mut host, Some((3840, 2160))).unwrap();
        assert_eq!(c.size, (3840, 2160));
        assert_eq!(host.asked, vec![(3840, 2160)]);
    }

    #[test]
    fn an_unlisted_request_falls_back_and_says_so() {
        let mut host = tv();
        let c = open_window(&mut host, Some((2560, 1440))).unwrap();
        assert_eq!(c.size, (1920, 1080));
        assert!(c.note.unwrap().contains("not an output mode"));
    }

    #[test]
    fn without_a_1080p_mode_the_biggest_one_under_it_wins() {
        let c = select_window(&[(3840, 2160), (1280, 720), (1024, 576)], None);
        assert_eq!(c.size, (1280, 720));
        let only_big = select_window(&[(3840, 2160)], None);
        assert_eq!(only_big.size, (3840, 2160));
    }

    #[test]
    fn a_host_that_resizes_the_window_wins_over_the_plan() {
        let mut host = tv();
        host.grant = Some((1280, 720));
        let c = open_window(&mut host, None).unwrap();
        assert_eq!(c.size, (1280, 720));
        assert!(c.note.unwrap().contains("the window is 1280x720"));
    }

    #[test]
    fn a_host_failure_is_passed_up() {
        struct Broken;
        impl WindowHost for Broken {
            fn output_modes(&self) -> Vec<(u32, u32)> {
                Vec::new()
            }
            fn create_fullscreen(&mut self, _: (u32, u32)) -> Result<(u32, u32), String> {
                Err("no shell surface".into())
            }
        }
        assert_eq!(open_window(&mut Broken, None), Err("no shell surface".into()));
    }

    #[test]
    fn sizes_parse_from_the_environment_form() {
        assert_eq!(parse_size("3840x2160"), Some((3840, 2160)));
        assert_eq!(parse_size(" 1920x1080 "), Some((1920, 1080)));
        assert_eq!(parse_size("0x10"), None);
        assert_eq!(parse_size("big"), None);
    }

    #[test]
    fn fifo_is_chosen_when_the_surface_offers_it() {
        use wgpu::PresentMode::*;
        assert_eq!(pick_present_mode(&[Immediate, Fifo, Mailbox]), Fifo);
        assert_eq!(pick_present_mode(&[Mailbox]), Mailbox);
        assert_eq!(pick_present_mode(&[]), Fifo);
    }

    #[test]
    fn the_capabilities_line_names_the_choice() {
        let line = describe_capabilities(
            &[wgpu::TextureFormat::Rgba8Unorm],
            &[wgpu::PresentMode::Fifo],
            wgpu::PresentMode::Fifo,
        );
        assert!(line.contains("Rgba8Unorm") && line.contains("using Fifo"));
    }

    #[test]
    fn layout_is_the_design_size_at_1080p_and_4k_with_no_overscan() {
        for (w, h) in [(1920.0, 1080.0), (3840.0, 2160.0)] {
            let l = crate::layout::Layout::new(w, h, 0);
            assert_eq!((l.w, l.h), (1920.0, 1080.0));
            assert_eq!(l.overscan, 0.0);
            assert_eq!(l.content_scale(), 1.0);
        }
    }

    #[test]
    fn the_recorded_c4_key_events_decode_to_their_scancodes() {
        let recorded: [(&str, i32, bool); 2] = [
            ("0003000008a2000001000000020000000100fbff4f0000004f000040", 79, true),
            ("010300006ba2000001000000020000000000fbff4f0000004f000040", 79, false),
        ];
        for (hex, scancode, down) in recorded {
            let mut raw = [0u8; SDL_EVENT_BYTES];
            for (i, pair) in hex.as_bytes().chunks(2).enumerate() {
                raw[i] = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
            }
            assert_eq!(
                decode_sdl(&raw),
                Some(HostEvent::Key {
                    scancode,
                    down,
                    repeat: false
                })
            );
        }
    }

    #[test]
    fn an_arrow_press_becomes_a_key_event() {
        let out = translate(decode_sdl(&sdl_key(true, false, 82)).unwrap());
        assert_eq!(out, vec![key(KeyName::Up, true, false)]);
    }

    #[test]
    fn a_held_arrow_keeps_the_repeat_flag_for_long_press() {
        let out = translate(decode_sdl(&sdl_key(true, true, 79)).unwrap());
        assert_eq!(out, vec![key(KeyName::Right, true, true)]);
    }

    #[test]
    fn back_becomes_escape() {
        let out = translate(decode_sdl(&sdl_key(true, false, 482)).unwrap());
        assert_eq!(out, vec![key(KeyName::Escape, true, false)]);
    }

    #[test]
    fn home_gives_nothing() {
        assert!(translate(decode_sdl(&sdl_key(true, false, 384)).unwrap()).is_empty());
    }

    #[test]
    fn media_keys_fire_on_press_only_and_rewind_repeats() {
        let play = translate(decode_sdl(&sdl_key(true, false, 261)).unwrap());
        assert_eq!(play, vec![Out::Media(MediaKey::Play)]);
        assert!(translate(decode_sdl(&sdl_key(false, false, 261)).unwrap()).is_empty());
        assert!(translate(decode_sdl(&sdl_key(true, true, 480)).unwrap()).is_empty());
        let rew = translate(decode_sdl(&sdl_key(true, true, 285)).unwrap());
        assert_eq!(rew, vec![Out::Media(MediaKey::Rewind)]);
    }

    #[test]
    fn a_number_key_types_its_digit() {
        let out = translate(decode_sdl(&sdl_key(true, false, 34)).unwrap());
        assert_eq!(
            out,
            vec![
                key(KeyName::Char('5'), true, false),
                Out::Input(Event::Text("5".into()))
            ]
        );
    }

    #[test]
    fn a_colour_key_is_reported_once() {
        let out = translate(decode_sdl(&sdl_key(true, false, 486)).unwrap());
        assert_eq!(out, vec![key(KeyName::DebugOverlay, true, false)]);
        let out = translate(decode_sdl(&sdl_key(true, false, 487)).unwrap());
        assert_eq!(out, vec![Out::Colour(Colour::Green)]);
        assert!(translate(decode_sdl(&sdl_key(true, true, 487)).unwrap()).is_empty());
    }

    #[test]
    fn the_tv_hiding_the_cursor_clears_the_pointer() {
        let out = translate(decode_sdl(&sdl_key(true, false, 485)).unwrap());
        assert_eq!(out, vec![Out::Input(Event::PointerLeft)]);
    }

    #[test]
    fn the_exit_key_closes_the_app() {
        let out = translate(decode_sdl(&sdl_key(true, false, 505)).unwrap());
        assert_eq!(out, vec![Out::Lifecycle(Lifecycle::Close)]);
    }

    #[test]
    fn magic_remote_motion_buttons_and_wheel_become_pointer_events() {
        let motion = raw(&[(0, SDL_MOUSE_MOTION), (20, 640), (24, 360)]);
        assert_eq!(
            translate(decode_sdl(&motion).unwrap()),
            vec![Out::Input(Event::PointerMoved(Point { x: 640.0, y: 360.0 }))]
        );
        let mut press = raw(&[(0, SDL_MOUSE_DOWN)]);
        press[16] = 1;
        assert_eq!(
            translate(decode_sdl(&press).unwrap()),
            vec![Out::Input(Event::PointerButton {
                button: Button::Left,
                down: true
            })]
        );
        let wheel = raw(&[(0, SDL_MOUSE_WHEEL), (20, (-1i32) as u32)]);
        assert_eq!(
            translate(decode_sdl(&wheel).unwrap()),
            vec![Out::Input(Event::Wheel {
                dx: 0.0,
                dy: -1.0,
                lines: true,
                mods: Mods::default()
            })]
        );
    }

    #[test]
    fn a_flipped_wheel_reverses_the_sign() {
        let wheel = raw(&[(0, SDL_MOUSE_WHEEL), (20, 2), (24, 1)]);
        assert_eq!(
            decode_sdl(&wheel),
            Some(HostEvent::Wheel { dx: 0.0, dy: -2.0 })
        );
    }

    #[test]
    fn lifecycle_events_map_to_suspend_resume_and_close() {
        assert_eq!(
            translate(decode_sdl(&raw(&[(0, SDL_APP_DID_ENTER_BACKGROUND)])).unwrap()),
            vec![Out::Lifecycle(Lifecycle::Suspend)]
        );
        assert_eq!(
            translate(decode_sdl(&raw(&[(0, SDL_APP_DID_ENTER_FOREGROUND)])).unwrap()),
            vec![Out::Lifecycle(Lifecycle::Resume)]
        );
        assert_eq!(
            translate(decode_sdl(&raw(&[(0, SDL_QUIT)])).unwrap()),
            vec![Out::Lifecycle(Lifecycle::Close)]
        );
        assert_eq!(
            translate(decode_sdl(&raw(&[(0, SDL_APP_TERMINATING)])).unwrap()),
            vec![Out::Lifecycle(Lifecycle::Close)]
        );
    }

    #[test]
    fn window_events_decode_to_resize_and_focus() {
        let mut resized = raw(&[(0, SDL_WINDOW_EVENT), (16, 3840), (20, 2160)]);
        resized[12] = 5;
        assert_eq!(
            translate(decode_sdl(&resized).unwrap()),
            vec![Out::Resize(3840, 2160)]
        );
        let mut focus = raw(&[(0, SDL_WINDOW_EVENT)]);
        focus[12] = 13;
        assert_eq!(translate(decode_sdl(&focus).unwrap()), vec![Out::Focus(false)]);
    }

    #[test]
    fn unknown_events_decode_to_nothing() {
        assert_eq!(decode_sdl(&raw(&[(0, 0x7777)])), None);
    }
}
