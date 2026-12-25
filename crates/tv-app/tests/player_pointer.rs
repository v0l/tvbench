use std::sync::Arc;

use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Button, Event, Point, TouchPhase};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::overlay::{Chip, Focus, Menu};
use tv_app::scenes::{PlayerState, enter_player};
use tv_app::stage::Stage;

const W: f32 = 1920.0;
const H: f32 = 1080.0;

fn setup(state: PlayerState) -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    enter_player(&mut app, state).unwrap();
    frames(&mut app, &mut st, 6);
    (app, st)
}

fn frames(app: &mut App, st: &mut Stage, n: usize) {
    for _ in 0..n {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, W, H);
    }
}

fn centre(r: Rect) -> Point {
    let (x, y) = r.center();
    Point { x, y }
}

fn chip_rect(app: &App, chip: Chip) -> Rect {
    app.player_hits
        .chips
        .iter()
        .find(|(c, _)| *c == chip)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("no {chip:?} chip painted"))
}

fn click(app: &mut App, p: Point) {
    app.input(Event::PointerMoved(p));
    for down in [true, false] {
        app.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
}

fn actions(app: &App) -> Vec<String> {
    app.fake_actions()
}

#[test]
fn moving_the_pointer_shows_the_bar_and_the_cursor() {
    let (mut app, mut st) = setup(PlayerState::BarHidden);
    assert!(!app.controls.overlay.visible());
    app.input(Event::PointerMoved(Point { x: 900.0, y: 400.0 }));
    frames(&mut app, &mut st, 6);
    assert!(app.controls.overlay.visible());
    assert!(app.cursor_visible());
}

#[test]
fn the_cursor_stays_visible_over_the_video_while_the_pointer_moves() {
    let (mut app, mut st) = setup(PlayerState::BarHidden);
    app.input(Event::PointerMoved(Point { x: 900.0, y: 400.0 }));
    frames(&mut app, &mut st, 6);
    assert!(app.cursor_visible());
}

#[test]
fn the_cursor_hides_after_three_idle_seconds_once_the_bar_is_hidden_and_returns_on_movement() {
    let (mut app, mut st) = setup(PlayerState::BarHidden);
    app.input(Event::PointerMoved(Point { x: 900.0, y: 400.0 }));
    app.settle(2.0);
    assert!(app.cursor_visible());
    app.settle(5.0);
    frames(&mut app, &mut st, 2);
    assert!(!app.controls.overlay.visible());
    assert!(!app.cursor_visible());
    app.input(Event::PointerMoved(Point { x: 910.0, y: 400.0 }));
    assert!(app.cursor_visible());
}

#[test]
fn the_cursor_stays_while_the_bar_is_up_even_when_the_pointer_is_idle() {
    let (mut app, mut st) = setup(PlayerState::Bar);
    app.input(Event::PointerMoved(Point { x: 900.0, y: 400.0 }));
    app.settle(3.5);
    frames(&mut app, &mut st, 2);
    if app.controls.overlay.visible() {
        assert!(app.cursor_visible());
    }
}

#[test]
fn clicking_a_chip_acts_on_it() {
    let (mut app, mut st) = setup(PlayerState::Bar);
    let before = actions(&app).len();
    let pause = chip_rect(&app, Chip::PlayPause);
    click(&mut app, centre(pause));
    frames(&mut app, &mut st, 2);
    assert!(actions(&app).len() > before);
    assert!(actions(&app).last().unwrap().contains("pause"));
    let fwd = chip_rect(&app, Chip::Forward30);
    click(&mut app, centre(fwd));
    assert!(actions(&app).last().unwrap().contains("seek"));
}

#[test]
fn clicking_a_chip_opens_its_menu_and_a_row_picks() {
    let (mut app, mut st) = setup(PlayerState::Bar);
    let audio = chip_rect(&app, Chip::Audio);
    click(&mut app, centre(audio));
    frames(&mut app, &mut st, 4);
    assert!(matches!(
        app.controls.overlay.focus,
        Focus::Menu(Menu::Audio, _)
    ));
    let row = app.player_hits.menu.get(2).expect("menu rows").1;
    click(&mut app, centre(row));
    frames(&mut app, &mut st, 2);
    assert!(
        actions(&app)
            .iter()
            .any(|a| a.starts_with("audio") && a.ends_with('2')),
        "{:?}",
        actions(&app)
    );
}

#[test]
fn clicking_outside_an_open_menu_closes_it() {
    let (mut app, mut st) = setup(PlayerState::Audio);
    frames(&mut app, &mut st, 4);
    assert!(matches!(
        app.controls.overlay.focus,
        Focus::Menu(Menu::Audio, _)
    ));
    click(&mut app, Point { x: 60.0, y: 60.0 });
    frames(&mut app, &mut st, 2);
    assert!(!matches!(app.controls.overlay.focus, Focus::Menu(..)));
}

#[test]
fn pressing_and_dragging_the_seek_bar_scrubs_and_release_seeks() {
    let (mut app, mut st) = setup(PlayerState::Bar);
    let seek = app.player_hits.seek.expect("seek bar painted");
    let y = seek.y + seek.h * 0.5;
    app.input(Event::PointerMoved(Point {
        x: seek.x + seek.w * 0.25,
        y,
    }));
    app.input(Event::PointerButton {
        button: Button::Left,
        down: true,
    });
    frames(&mut app, &mut st, 2);
    assert!(app.controls.overlay.scrub.is_some());
    app.input(Event::PointerMoved(Point {
        x: seek.x + seek.w * 0.5,
        y,
    }));
    frames(&mut app, &mut st, 2);
    let scrub = app.controls.overlay.scrub.unwrap();
    assert!((scrub - 22.0 * 60.0).abs() < 20.0, "scrub at {scrub}");
    app.input(Event::PointerButton {
        button: Button::Left,
        down: false,
    });
    frames(&mut app, &mut st, 2);
    assert!(app.controls.overlay.scrub.is_none());
    assert!(
        actions(&app).iter().any(|a| a.starts_with("seek_to")),
        "{:?}",
        actions(&app)
    );
}

#[test]
fn a_drag_over_many_frames_commits_the_seek_where_the_button_was_released() {
    let (mut app, mut st) = setup(PlayerState::Bar);
    let seek = app.player_hits.seek.expect("seek bar painted");
    let y = seek.y + seek.h * 0.5;
    let at = |f: f32| Point {
        x: seek.x + seek.w * f,
        y,
    };
    app.input(Event::PointerMoved(at(0.2)));
    frames(&mut app, &mut st, 1);
    app.input(Event::PointerButton {
        button: Button::Left,
        down: true,
    });
    frames(&mut app, &mut st, 1);
    for step in 1..=8 {
        app.input(Event::PointerMoved(at(0.2 + 0.05 * step as f32)));
        frames(&mut app, &mut st, 2);
    }
    assert!(
        app.controls.overlay.scrub.is_some(),
        "scrub was dropped mid drag"
    );
    frames(&mut app, &mut st, 20);
    assert!(
        app.controls.overlay.scrub.is_some(),
        "scrub timed out while the button was held"
    );
    assert!(
        !actions(&app).iter().any(|a| a.starts_with("seek_to")),
        "seeked before release"
    );
    app.input(Event::PointerButton {
        button: Button::Left,
        down: false,
    });
    frames(&mut app, &mut st, 3);
    let seeks: Vec<_> = actions(&app)
        .into_iter()
        .filter(|a| a.starts_with("seek_to"))
        .collect();
    assert_eq!(seeks.len(), 1, "{seeks:?}");
    let duration = app.playback.session.as_ref().unwrap().duration;
    let target: f64 = seeks[0].trim_start_matches("seek_to ").parse().unwrap();
    assert!(
        (target - duration * 0.6).abs() < duration * 0.02,
        "seeked to {target} of {duration}, dropped at 60 percent"
    );
    assert!(app.controls.overlay.scrub.is_none());
}

#[test]
fn a_press_right_after_the_move_that_reveals_the_bar_still_starts_a_scrub() {
    let (probe, _st) = setup(PlayerState::Bar);
    let seek = probe.player_hits.seek.expect("seek bar painted");
    let y = seek.y + seek.h * 0.5;
    let (mut app, mut st) = setup(PlayerState::Bar);
    app.input(Event::PointerMoved(Point {
        x: seek.x + seek.w * 0.2,
        y,
    }));
    app.input(Event::PointerButton {
        button: Button::Left,
        down: true,
    });
    frames(&mut app, &mut st, 2);
    for step in 1..=8 {
        app.input(Event::PointerMoved(Point {
            x: seek.x + seek.w * (0.2 + 0.05 * step as f32),
            y,
        }));
        frames(&mut app, &mut st, 2);
    }
    for _ in 0..80 {
        frames(&mut app, &mut st, 10);
    }
    assert!(
        app.controls.overlay.visible(),
        "the bar hid while the button was held"
    );
    app.input(Event::PointerButton {
        button: Button::Left,
        down: false,
    });
    frames(&mut app, &mut st, 3);
    let seeks: Vec<_> = actions(&app)
        .into_iter()
        .filter(|a| a.starts_with("seek_to"))
        .collect();
    assert_eq!(seeks.len(), 1, "{seeks:?}");
    let duration = app.playback.session.as_ref().unwrap().duration;
    let target: f64 = seeks[0].trim_start_matches("seek_to ").parse().unwrap();
    assert!(
        (target - duration * 0.6).abs() < duration * 0.02,
        "{target}"
    );
}

#[test]
fn a_touch_tap_on_the_seek_bar_seeks() {
    let (mut app, mut st) = setup(PlayerState::Bar);
    let seek = app.player_hits.seek.expect("seek bar painted");
    let at = Point {
        x: seek.x + seek.w * 0.75,
        y: seek.y + seek.h * 0.5,
    };
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        app.input(Event::Touch { id: 1, phase, at });
    }
    frames(&mut app, &mut st, 3);
    assert!(actions(&app).iter().any(|a| a.starts_with("seek_to")));
}

#[test]
fn clicking_the_skip_button_skips_the_intro() {
    let (mut app, mut st) = setup(PlayerState::SkipIntro);
    let skip = app.player_hits.skip.expect("skip painted");
    click(&mut app, centre(skip));
    frames(&mut app, &mut st, 2);
    assert!(actions(&app).iter().any(|a| a.starts_with("seek_to")));
}

#[test]
fn clicking_the_next_episode_card_plays_the_next_episode() {
    let (mut app, mut st) = setup(PlayerState::NextEpisode);
    app.playback.countdown_secs = 600.0;
    frames(&mut app, &mut st, 3);
    let card = app.player_hits.card.expect("card painted");
    let started = app.fake_started().len();
    click(&mut app, centre(card));
    tv_wait::until("the clicked card to start", || {
        frames(&mut app, &mut st, 1);
        app.fake_started().len() > started
    });
}

#[test]
fn back_on_the_next_episode_countdown_keeps_this_episode_playing_and_stops_the_handover() {
    let (mut app, mut st) = setup(PlayerState::NextEpisode);
    app.playback.countdown_secs = 600.0;
    frames(&mut app, &mut st, 3);
    assert!(app.player_hits.card.is_some(), "the card is counting down");
    let started = app.fake_started().len();
    app.back_pressed();
    frames(&mut app, &mut st, 6);
    assert!(
        app.playback.is_active(),
        "Back on the countdown stays in the episode, it does not leave playback"
    );
    assert!(app.player_hits.card.is_none(), "the card is gone");
    assert!(
        app.playback
            .session
            .as_ref()
            .is_some_and(|s| s.countdown.is_none())
    );
    assert_eq!(app.fake_started().len(), started, "no next episode started");
    app.back_pressed();
    frames(&mut app, &mut st, 6);
    assert!(!app.playback.is_active(), "a second Back leaves playback");
}

#[test]
fn clicking_the_bare_video_toggles_pause_when_the_bar_is_hidden() {
    let (mut app, mut st) = setup(PlayerState::BarHidden);
    frames(&mut app, &mut st, 2);
    let before = actions(&app).len();
    click(&mut app, Point { x: 900.0, y: 300.0 });
    frames(&mut app, &mut st, 2);
    assert!(actions(&app).len() > before);
}
