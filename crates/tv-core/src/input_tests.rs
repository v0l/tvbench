use crate::focus::{Jump, Key};
use crate::input::*;
use crate::text_field::Edit;

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn kb() -> Input {
    Input::new(false)
}

fn plain() -> Context {
    Context::default()
}

fn typing() -> Context {
    Context { text_field: true }
}

fn key(i: &mut Input, key: KeyName, mods: Mods, ctx: Context) -> Vec<Command> {
    i.handle(
        Event::Key {
            key,
            down: true,
            mods,
            repeat: false,
        },
        ctx,
    )
}

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

fn click(i: &mut Input, at: Point) -> Vec<Command> {
    let mut out = i.handle(Event::PointerMoved(at), plain());
    for down in [true, false] {
        out.extend(i.handle(
            Event::PointerButton {
                button: Button::Left,
                down,
            },
            plain(),
        ));
    }
    out
}

#[test]
fn moving_the_pointer_hovers_and_staying_still_does_not() {
    let mut i = kb();
    assert_eq!(
        i.handle(Event::PointerMoved(p(10.0, 20.0)), plain()),
        vec![Command::Hover(p(10.0, 20.0))]
    );
    assert!(
        i.handle(Event::PointerMoved(p(10.0, 20.0)), plain())
            .is_empty()
    );
    assert_eq!(i.device(), Device::Pointer);
}

#[test]
fn a_left_click_presses_then_clicks_then_releases() {
    let mut i = kb();
    let out = click(&mut i, p(5.0, 5.0));
    assert!(out.contains(&Command::Press {
        at: p(5.0, 5.0),
        clicks: 1
    }));
    assert!(out.contains(&Command::Click {
        at: p(5.0, 5.0),
        clicks: 1
    }));
    assert!(out.contains(&Command::Release { at: p(5.0, 5.0) }));
}

#[test]
fn two_quick_clicks_in_place_are_a_double_click() {
    let mut i = kb();
    click(&mut i, p(5.0, 5.0));
    i.tick(0.1);
    let out = click(&mut i, p(6.0, 5.0));
    assert!(out.contains(&Command::Click {
        at: p(6.0, 5.0),
        clicks: 2
    }));
    i.tick(0.1);
    let out = click(&mut i, p(6.0, 5.0));
    assert!(out.contains(&Command::Click {
        at: p(6.0, 5.0),
        clicks: 3
    }));
}

#[test]
fn slow_or_distant_clicks_are_single_clicks() {
    let mut i = kb();
    click(&mut i, p(5.0, 5.0));
    i.tick(0.8);
    let out = click(&mut i, p(5.0, 5.0));
    assert!(out.contains(&Command::Click {
        at: p(5.0, 5.0),
        clicks: 1
    }));
    i.tick(0.1);
    let out = click(&mut i, p(300.0, 5.0));
    assert!(out.contains(&Command::Click {
        at: p(300.0, 5.0),
        clicks: 1
    }));
}

#[test]
fn dragging_with_the_button_held_drags_and_does_not_click() {
    let mut i = kb();
    i.handle(Event::PointerMoved(p(0.0, 0.0)), plain());
    i.handle(
        Event::PointerButton {
            button: Button::Left,
            down: true,
        },
        plain(),
    );
    let moved = i.handle(Event::PointerMoved(p(40.0, 0.0)), plain());
    assert_eq!(moved, vec![Command::Drag(p(40.0, 0.0))]);
    let up = i.handle(
        Event::PointerButton {
            button: Button::Left,
            down: false,
        },
        plain(),
    );
    assert!(!up.iter().any(|c| matches!(c, Command::Click { .. })));
}

fn bar() -> SeekBar {
    SeekBar {
        x: 100.0,
        y: 500.0,
        w: 400.0,
        h: 20.0,
    }
}

#[test]
fn pressing_the_seek_bar_seeks_and_dragging_follows_the_pointer() {
    let mut i = kb();
    i.set_seek_bar(Some(bar()));
    i.handle(Event::PointerMoved(p(300.0, 510.0)), plain());
    let down = i.handle(
        Event::PointerButton {
            button: Button::Left,
            down: true,
        },
        plain(),
    );
    assert_eq!(
        down,
        vec![Command::Seek {
            fraction: 0.5,
            released: false
        }]
    );
    let drag = i.handle(Event::PointerMoved(p(700.0, 900.0)), plain());
    assert_eq!(
        drag,
        vec![Command::Seek {
            fraction: 1.0,
            released: false
        }]
    );
    let up = i.handle(
        Event::PointerButton {
            button: Button::Left,
            down: false,
        },
        plain(),
    );
    assert_eq!(
        up,
        vec![Command::Seek {
            fraction: 1.0,
            released: true
        }]
    );
}

#[test]
fn a_press_off_the_seek_bar_is_a_normal_click_and_a_tap_on_it_seeks() {
    let mut i = kb();
    i.set_seek_bar(Some(bar()));
    let out = click(&mut i, p(300.0, 100.0));
    assert!(out.iter().any(|c| matches!(c, Command::Click { .. })));
    let out = touch(&mut i, TouchPhase::Started, p(200.0, 505.0));
    assert_eq!(
        out,
        vec![Command::Seek {
            fraction: 0.25,
            released: false
        }]
    );
    let out = touch(&mut i, TouchPhase::Moved, p(300.0, 505.0));
    assert_eq!(
        out,
        vec![Command::Seek {
            fraction: 0.5,
            released: false
        }]
    );
    let out = touch(&mut i, TouchPhase::Ended, p(300.0, 505.0));
    assert_eq!(
        out,
        vec![Command::Seek {
            fraction: 0.5,
            released: true
        }]
    );
}

#[test]
fn without_a_seek_bar_nothing_seeks() {
    let mut i = kb();
    let out = click(&mut i, p(300.0, 510.0));
    assert!(!out.iter().any(|c| matches!(c, Command::Seek { .. })));
}

#[test]
fn right_click_and_the_back_button_go_back() {
    for b in [Button::Right, Button::Back] {
        let mut i = kb();
        let out = i.handle(
            Event::PointerButton {
                button: b,
                down: true,
            },
            plain(),
        );
        assert_eq!(out, vec![Command::Back]);
    }
}

#[test]
fn wheel_lines_scroll_the_page_and_shift_wheel_scrolls_rows() {
    let mut i = kb();
    i.handle(Event::PointerMoved(p(100.0, 100.0)), plain());
    let out = i.handle(
        Event::Wheel {
            dx: 0.0,
            dy: -1.0,
            lines: true,
            mods: Mods::default(),
        },
        plain(),
    );
    assert_eq!(
        out,
        vec![Command::Scroll {
            at: p(100.0, 100.0),
            dx: 0.0,
            dy: LINE_PX,
            touch: false
        }]
    );
    let out = i.handle(
        Event::Wheel {
            dx: 0.0,
            dy: -1.0,
            lines: true,
            mods: shift(),
        },
        plain(),
    );
    assert_eq!(
        out,
        vec![Command::Scroll {
            at: p(100.0, 100.0),
            dx: LINE_PX,
            dy: 0.0,
            touch: false
        }]
    );
}

#[test]
fn horizontal_wheel_and_trackpad_pixels_pass_through() {
    let mut i = kb();
    i.handle(Event::PointerMoved(p(1.0, 1.0)), plain());
    let out = i.handle(
        Event::Wheel {
            dx: -12.0,
            dy: 5.0,
            lines: false,
            mods: Mods::default(),
        },
        plain(),
    );
    assert_eq!(
        out,
        vec![Command::Scroll {
            at: p(1.0, 1.0),
            dx: 12.0,
            dy: -5.0,
            touch: false
        }]
    );
}

#[test]
fn arrows_enter_and_escape_are_remote_keys() {
    let mut i = kb();
    for (k, want) in [
        (KeyName::Up, Key::Up),
        (KeyName::Down, Key::Down),
        (KeyName::Left, Key::Left),
        (KeyName::Right, Key::Right),
        (KeyName::Enter, Key::Select),
        (KeyName::Escape, Key::Back),
        (KeyName::Backspace, Key::Back),
    ] {
        assert_eq!(
            key(&mut i, k, Mods::default(), plain()),
            vec![Command::Key(want, true)],
            "{k:?}"
        );
    }
    let up = i.handle(
        Event::Key {
            key: KeyName::Enter,
            down: false,
            mods: Mods::default(),
            repeat: false,
        },
        plain(),
    );
    assert_eq!(up, vec![Command::Key(Key::Select, false)]);
}

#[test]
fn space_selects_outside_text_fields_and_text_types_inside() {
    let mut i = kb();
    assert_eq!(
        key(&mut i, KeyName::Space, Mods::default(), plain()),
        vec![Command::Key(Key::Select, true)]
    );
    assert!(i.handle(Event::Text(" ".into()), plain()).is_empty());
    assert!(key(&mut i, KeyName::Space, Mods::default(), typing()).is_empty());
    assert_eq!(
        i.handle(Event::Text(" ".into()), typing()),
        vec![Command::Edit(Edit::Insert(" ".into()))]
    );
}

#[test]
fn tab_and_shift_tab_move_in_reading_order() {
    let mut i = kb();
    assert_eq!(
        key(&mut i, KeyName::Tab, Mods::default(), plain()),
        vec![Command::Tab(true)]
    );
    assert_eq!(
        key(&mut i, KeyName::Tab, shift(), plain()),
        vec![Command::Tab(false)]
    );
}

#[test]
fn home_end_and_pages_jump_outside_text_fields() {
    let mut i = kb();
    let m = Mods::default();
    assert_eq!(
        key(&mut i, KeyName::Home, m, plain()),
        vec![Command::Jump(Jump::RowStart)]
    );
    assert_eq!(
        key(&mut i, KeyName::End, m, plain()),
        vec![Command::Jump(Jump::RowEnd)]
    );
    assert_eq!(
        key(&mut i, KeyName::Home, ctrl(), plain()),
        vec![Command::Jump(Jump::First)]
    );
    assert_eq!(
        key(&mut i, KeyName::End, ctrl(), plain()),
        vec![Command::Jump(Jump::Last)]
    );
    assert_eq!(
        key(&mut i, KeyName::PageUp, m, plain()),
        vec![Command::Jump(Jump::PageUp)]
    );
    assert_eq!(
        key(&mut i, KeyName::PageDown, m, plain()),
        vec![Command::Jump(Jump::PageDown)]
    );
}

#[test]
fn f11_and_alt_enter_toggle_fullscreen() {
    let mut i = kb();
    assert_eq!(
        key(&mut i, KeyName::F11, Mods::default(), plain()),
        vec![Command::Fullscreen]
    );
    assert_eq!(
        key(&mut i, KeyName::Enter, alt(), plain()),
        vec![Command::Fullscreen]
    );
}

#[test]
fn ctrl_q_quits_outside_kiosk_mode_only() {
    let mut i = kb();
    assert_eq!(
        key(&mut i, KeyName::Char('q'), ctrl(), plain()),
        vec![Command::Quit]
    );
    let mut k = Input::new(true);
    assert!(key(&mut k, KeyName::Char('q'), ctrl(), plain()).is_empty());
}

#[test]
fn slash_and_ctrl_f_open_search_but_slash_types_in_a_field() {
    let mut i = kb();
    assert_eq!(
        key(&mut i, KeyName::Char('/'), Mods::default(), plain()),
        vec![Command::OpenSearch]
    );
    assert_eq!(
        key(&mut i, KeyName::Char('f'), ctrl(), plain()),
        vec![Command::OpenSearch]
    );
    assert!(key(&mut i, KeyName::Char('/'), Mods::default(), typing()).is_empty());
}

#[test]
fn letters_outside_fields_jump_by_initial() {
    let mut i = kb();
    assert_eq!(
        i.handle(Event::Text("M".into()), plain()),
        vec![Command::TypeAhead('m')]
    );
    assert!(i.handle(Event::Text("!".into()), plain()).is_empty());
}

#[test]
fn the_text_of_a_key_that_acted_as_a_command_is_not_typed_afterwards() {
    let mut i = kb();
    key(&mut i, KeyName::Char('/'), Mods::default(), plain());
    assert!(i.handle(Event::Text("/".into()), typing()).is_empty());
    assert_eq!(
        i.handle(Event::Text("/".into()), typing()),
        vec![Command::Edit(Edit::Insert("/".into()))]
    );
    key(&mut i, KeyName::Space, Mods::default(), plain());
    assert!(i.handle(Event::Text(" ".into()), typing()).is_empty());
}

#[test]
fn text_and_cjk_and_emoji_reach_the_field_whole() {
    let mut i = kb();
    for s in ["a", "千と千尋", "\u{1F600}", "é"] {
        assert_eq!(
            i.handle(Event::Text(s.into()), typing()),
            vec![Command::Edit(Edit::Insert(s.into()))]
        );
    }
}

#[test]
fn ime_preedit_then_commit_of_cjk_and_emoji_reaches_a_field_end_to_end() {
    use crate::text_field::TextField;
    let mut i = kb();
    let mut f = TextField::new(64);
    let mut feed = |i: &mut Input, f: &mut TextField, e: Event| {
        for c in i.handle(e, typing()) {
            if let Command::Edit(edit) = c {
                f.apply(edit);
            }
        }
    };
    feed(
        &mut i,
        &mut f,
        Event::Ime(Ime::Preedit {
            text: "すし".into(),
            cursor: Some((0, 6)),
        }),
    );
    assert!(f.composing());
    assert_eq!(f.text(), "");
    feed(&mut i, &mut f, Event::Ime(Ime::Commit("寿司".into())));
    feed(
        &mut i,
        &mut f,
        Event::Ime(Ime::Preedit {
            text: String::new(),
            cursor: None,
        }),
    );
    feed(&mut i, &mut f, Event::Ime(Ime::Commit("\u{1F363}".into())));
    assert!(!f.composing());
    assert_eq!(f.text(), "寿司\u{1F363}");
}

#[test]
fn ime_preedit_and_commit_become_field_edits() {
    let mut i = kb();
    assert_eq!(
        i.handle(
            Event::Ime(Ime::Preedit {
                text: "にほん".into(),
                cursor: Some((0, 9))
            }),
            typing()
        ),
        vec![Command::Edit(Edit::Preedit {
            text: "にほん".into(),
            cursor: Some((0, 9))
        })]
    );
    assert_eq!(
        i.handle(Event::Ime(Ime::Commit("日本".into())), typing()),
        vec![Command::Edit(Edit::Insert("日本".into()))]
    );
    assert!(
        i.handle(Event::Ime(Ime::Commit("日本".into())), plain())
            .is_empty()
    );
}

#[test]
fn text_field_shortcuts_are_edits_and_clipboard_commands() {
    let mut i = kb();
    let t = typing();
    assert_eq!(
        key(&mut i, KeyName::Char('a'), ctrl(), t),
        vec![Command::Edit(Edit::SelectAll)]
    );
    assert_eq!(
        key(&mut i, KeyName::Char('c'), ctrl(), t),
        vec![Command::Copy]
    );
    assert_eq!(
        key(&mut i, KeyName::Char('x'), ctrl(), t),
        vec![Command::Cut]
    );
    assert_eq!(
        key(&mut i, KeyName::Char('v'), ctrl(), t),
        vec![Command::Paste]
    );
    assert_eq!(
        key(&mut i, KeyName::Backspace, ctrl(), t),
        vec![Command::Edit(Edit::Backspace { word: true })]
    );
    assert_eq!(
        key(&mut i, KeyName::Delete, Mods::default(), t),
        vec![Command::Edit(Edit::Delete { word: false })]
    );
}

#[test]
fn arrows_move_the_caret_once_typing_or_with_a_modifier() {
    let mut i = kb();
    let t = typing();
    assert_eq!(
        key(&mut i, KeyName::Left, Mods::default(), t),
        vec![Command::Key(Key::Left, true)]
    );
    assert_eq!(
        key(&mut i, KeyName::Right, ctrl(), t),
        vec![Command::Edit(Edit::Right {
            word: true,
            extend: false
        })]
    );
    assert_eq!(
        key(&mut i, KeyName::Left, shift(), t),
        vec![Command::Edit(Edit::Left {
            word: false,
            extend: true
        })]
    );
    i.handle(Event::Text("a".into()), t);
    assert_eq!(
        key(&mut i, KeyName::Left, Mods::default(), t),
        vec![Command::Edit(Edit::Left {
            word: false,
            extend: false
        })]
    );
    assert_eq!(
        key(&mut i, KeyName::Home, Mods::default(), t),
        vec![Command::Edit(Edit::Home { extend: false })]
    );
    assert_eq!(
        key(&mut i, KeyName::Enter, Mods::default(), t),
        vec![Command::Submit]
    );
    assert_eq!(
        key(&mut i, KeyName::Down, Mods::default(), t),
        vec![Command::Key(Key::Down, true)]
    );
    assert_eq!(
        key(&mut i, KeyName::Left, Mods::default(), t),
        vec![Command::Key(Key::Left, true)]
    );
}

#[test]
fn backspace_goes_back_outside_text_fields_and_edits_inside() {
    let mut i = kb();
    assert_eq!(
        key(&mut i, KeyName::Backspace, Mods::default(), plain()),
        vec![Command::Key(Key::Back, true)]
    );
    assert_eq!(
        key(&mut i, KeyName::Backspace, Mods::default(), typing()),
        vec![Command::Edit(Edit::Backspace { word: false })]
    );
}

#[test]
fn the_last_device_wins_and_keys_hide_the_pointer() {
    let mut i = kb();
    i.handle(Event::PointerMoved(p(5.0, 5.0)), plain());
    assert_eq!(i.device(), Device::Pointer);
    assert!(i.pointer_visible());
    key(&mut i, KeyName::Down, Mods::default(), plain());
    assert_eq!(i.device(), Device::Keyboard);
    assert!(!i.pointer_visible());
    i.handle(Event::PointerMoved(p(9.0, 5.0)), plain());
    assert_eq!(i.device(), Device::Pointer);
    assert!(i.pointer_visible());
}

#[test]
fn the_pointer_hides_when_idle_and_returns_on_movement() {
    let mut i = kb();
    i.handle(Event::PointerMoved(p(5.0, 5.0)), plain());
    i.tick(HIDE_AFTER - 0.5);
    assert!(i.pointer_visible());
    i.tick(1.0);
    assert!(!i.pointer_visible());
    i.handle(Event::PointerMoved(p(6.0, 5.0)), plain());
    assert!(i.pointer_visible());
}

#[test]
fn the_pointer_never_shows_in_kiosk_mode_but_still_hovers() {
    let mut i = Input::new(true);
    let out = i.handle(Event::PointerMoved(p(5.0, 5.0)), plain());
    assert_eq!(out, vec![Command::Hover(p(5.0, 5.0))]);
    assert!(!i.pointer_visible());
}

#[test]
fn leaving_the_window_hides_the_pointer() {
    let mut i = kb();
    i.handle(Event::PointerMoved(p(5.0, 5.0)), plain());
    i.handle(Event::PointerLeft, plain());
    assert!(!i.pointer_visible());
}

fn touch(i: &mut Input, phase: TouchPhase, at: Point) -> Vec<Command> {
    i.handle(Event::Touch { id: 1, phase, at }, plain())
}

#[test]
fn a_tap_clicks_once_and_hides_the_cursor() {
    let mut i = kb();
    touch(&mut i, TouchPhase::Started, p(50.0, 50.0));
    i.tick(0.1);
    let out = touch(&mut i, TouchPhase::Ended, p(50.0, 50.0));
    assert_eq!(
        out,
        vec![Command::Click {
            at: p(50.0, 50.0),
            clicks: 1
        }]
    );
    assert_eq!(i.device(), Device::Touch);
    assert!(!i.pointer_visible());
}

#[test]
fn a_drag_scrolls_against_the_finger_on_the_dominant_axis() {
    let mut i = kb();
    touch(&mut i, TouchPhase::Started, p(100.0, 100.0));
    let out = touch(&mut i, TouchPhase::Moved, p(60.0, 104.0));
    assert_eq!(
        out,
        vec![Command::Scroll {
            at: p(60.0, 104.0),
            dx: 40.0,
            dy: 0.0,
            touch: true
        }]
    );
    let out = touch(&mut i, TouchPhase::Moved, p(50.0, 160.0));
    assert_eq!(
        out,
        vec![Command::Scroll {
            at: p(50.0, 160.0),
            dx: 10.0,
            dy: 0.0,
            touch: true
        }]
    );
}

#[test]
fn a_fast_flick_keeps_scrolling_with_inertia_that_decays() {
    let mut i = kb();
    touch(&mut i, TouchPhase::Started, p(400.0, 300.0));
    for n in 1..=4 {
        i.tick(0.016);
        touch(&mut i, TouchPhase::Moved, p(400.0, 300.0 - 30.0 * n as f32));
    }
    let end = touch(&mut i, TouchPhase::Ended, p(400.0, 180.0));
    assert!(!end.iter().any(|c| matches!(c, Command::Click { .. })));
    let mut total = 0.0;
    let mut last = f32::MAX;
    let mut frames = 0;
    for _ in 0..300 {
        let out = i.tick(0.016);
        let Some(Command::Scroll { dy, .. }) = out.first().cloned() else {
            break;
        };
        assert!(dy > 0.0);
        assert!(dy <= last + 0.001);
        last = dy;
        total += dy;
        frames += 1;
    }
    assert!(total > 100.0, "{total}");
    assert!(frames > 5 && frames < 300);
    assert!(i.tick(0.016).is_empty());
}

#[test]
fn a_slow_drag_release_does_not_coast() {
    let mut i = kb();
    touch(&mut i, TouchPhase::Started, p(400.0, 300.0));
    touch(&mut i, TouchPhase::Moved, p(400.0, 270.0));
    i.tick(1.0);
    touch(&mut i, TouchPhase::Ended, p(400.0, 270.0));
    assert!(i.tick(0.016).is_empty());
}

#[test]
fn touching_again_stops_inertia() {
    let mut i = kb();
    touch(&mut i, TouchPhase::Started, p(400.0, 300.0));
    for n in 1..=4 {
        i.tick(0.016);
        touch(&mut i, TouchPhase::Moved, p(400.0, 300.0 - 30.0 * n as f32));
    }
    touch(&mut i, TouchPhase::Ended, p(400.0, 180.0));
    assert!(!i.tick(0.016).is_empty());
    touch(&mut i, TouchPhase::Started, p(10.0, 10.0));
    assert!(i.tick(0.016).is_empty());
}

#[test]
fn a_long_press_is_a_long_select_and_the_release_does_not_click() {
    let mut i = kb();
    touch(&mut i, TouchPhase::Started, p(70.0, 80.0));
    assert!(i.tick(0.3).is_empty());
    assert_eq!(i.tick(0.4), vec![Command::LongSelect { at: p(70.0, 80.0) }]);
    assert!(i.tick(1.0).is_empty());
    assert!(touch(&mut i, TouchPhase::Ended, p(70.0, 80.0)).is_empty());
}

#[test]
fn a_cancelled_touch_does_nothing() {
    let mut i = kb();
    touch(&mut i, TouchPhase::Started, p(70.0, 80.0));
    assert!(touch(&mut i, TouchPhase::Cancelled, p(70.0, 80.0)).is_empty());
    assert!(i.tick(2.0).is_empty());
}
