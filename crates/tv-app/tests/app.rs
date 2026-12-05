use tv_app::app::App;
use tv_app::view_details::POSTER;
use tv_core::focus::Key;

fn app() -> App {
    let mut a = App::new();
    a.settle(1.0);
    a
}

fn to_tabs(a: &mut App) {
    a.press(Key::Up);
    a.settle(0.3);
}

#[test]
fn select_on_a_card_opens_details_and_back_closes_it() {
    let mut a = app();
    a.press(Key::Down);
    a.press(Key::Down);
    assert_eq!(a.details_open(), 0);
    a.press(Key::Select);
    assert_eq!(a.details_open(), 1);
    a.settle(1.0);
    a.press(Key::Back);
    a.settle(1.0);
    assert_eq!(a.details_open(), 0);
}

#[test]
fn poster_travels_from_the_card_to_the_details_slot_and_back() {
    let mut a = app();
    a.press(Key::Down);
    a.press(Key::Down);
    a.settle(0.6);
    a.press(Key::Select);
    let start = a.details_poster_rect().unwrap();
    let mut prev_x = start.x;
    let mut monotonic = true;
    for _ in 0..40 {
        a.step(1.0 / 60.0);
        let r = a.details_poster_rect().unwrap();
        if (r.x - prev_x) * (POSTER.x - start.x).signum() < -0.01 {
            monotonic = false;
        }
        prev_x = r.x;
    }
    assert!(monotonic);
    a.settle(1.0);
    let end = a.details_poster_rect().unwrap();
    assert_eq!(end, POSTER);
    assert_ne!(start, end);
    a.press(Key::Back);
    a.settle(1.0);
    assert!(a.details_poster_rect().is_none());
}

#[test]
fn reduced_motion_opens_details_instantly() {
    let mut a = app();
    a.env.settings.reduced = true;
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    a.step(1.0 / 60.0);
    assert_eq!(a.details_poster_rect().unwrap(), POSTER);
}

#[test]
fn tabs_reach_search_and_back_returns_home() {
    let mut a = app();
    to_tabs(&mut a);
    assert_eq!(a.screen_name(), "home");
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "home");
    a.press(Key::Left);
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "search");
    a.press(Key::Back);
    assert_eq!(a.screen_name(), "home");
}

#[test]
fn search_finds_a_title_and_reports_no_match() {
    let mut a = app();
    to_tabs(&mut a);
    a.press(Key::Left);
    a.press(Key::Select);
    a.type_text("quiet");
    assert_eq!(a.search_results(), vec!["Quiet Machines".to_string()]);
    a.type_text("zzz");
    assert!(a.search_results().is_empty());
}

#[test]
fn settings_toggle_reduced_motion_and_quality() {
    let mut a = app();
    to_tabs(&mut a);
    for _ in 0..4 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "settings");
    a.press(Key::Down);
    a.press(Key::Select);
    assert_eq!(a.env.settings.quality, Some(tv_render::Quality::Low));
    a.press(Key::Down);
    a.press(Key::Select);
    assert!(a.env.settings.reduced);
}

#[test]
fn quality_ladder_steps_down_when_frames_are_late_and_stays_when_pinned() {
    let mut a = app();
    let start = a.quality();
    for _ in 0..60 {
        a.note_frame(40.0);
    }
    assert!(a.quality() != start);
    let mut b = app();
    b.env.settings.quality = Some(tv_render::Quality::High);
    for _ in 0..200 {
        b.note_frame(80.0);
    }
    assert_eq!(b.quality(), tv_render::Quality::High);
}

#[test]
fn moving_focus_springs_the_new_card_up_and_the_old_one_down() {
    let mut a = app();
    assert!(a.focus_amount(1, 0) > 0.99);
    assert!(a.focus_amount(2, 0) < 0.01);
    a.press(Key::Down);
    a.settle(0.05);
    let mid = a.focus_amount(2, 0);
    assert!(mid > 0.01 && mid < 0.99, "{mid}");
    a.settle(1.0);
    assert_eq!(a.focus_amount(2, 0), 1.0);
    assert_eq!(a.focus_amount(1, 0), 0.0);
    a.press(Key::Right);
    a.settle(1.0);
    assert_eq!(a.focus_amount(2, 0), 0.0);
    assert_eq!(a.focus_amount(2, 1), 1.0);
}

fn open_tab(a: &mut App, steps_right_of_home: usize) {
    to_tabs(a);
    for _ in 0..steps_right_of_home {
        a.press(Key::Right);
    }
    a.press(Key::Select);
}

#[test]
fn movies_shows_and_library_tabs_are_real_screens() {
    let mut a = app();
    for (steps, name) in [(1, "movies"), (2, "shows"), (3, "library")] {
        open_tab(&mut a, steps);
        assert_eq!(a.screen_name(), name);
        a.settle(0.5);
        a.press(Key::Back);
        assert_eq!(a.screen_name(), "home");
        a.settle(0.3);
    }
}

#[test]
fn shows_has_an_anime_filter_that_narrows_the_grid() {
    let mut a = app();
    open_tab(&mut a, 2);
    assert_eq!(a.screen_name(), "shows");
    let all = a.library_titles();
    assert!(all.contains(&"Lighthouse Row".to_string()));
    assert!(all.contains(&"Cloud Cartographers".to_string()));
    assert!(!all.contains(&"Evening Orchestra".to_string()));
    a.press(Key::Up);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Select);
    assert_eq!(a.library_titles(), vec!["Cloud Cartographers".to_string()]);
    a.press(Key::Left);
    a.press(Key::Select);
    assert_eq!(a.library_titles(), vec!["Lighthouse Row".to_string()]);
}

#[test]
fn library_card_opens_details_with_the_shared_transition() {
    let mut a = app();
    open_tab(&mut a, 1);
    assert_eq!(a.screen_name(), "movies");
    a.press(Key::Down);
    a.press(Key::Select);
    assert_eq!(a.details_open(), 1);
    a.settle(1.0);
    a.press(Key::Back);
    a.settle(1.0);
    assert_eq!(a.details_open(), 0);
    assert_eq!(a.screen_name(), "movies");
}

#[test]
fn play_starts_the_player_at_the_resume_point_and_back_stops_it() {
    use tv_app::playback::Phase;
    use tv_app::player::PlayerEvent;
    let mut a = app();
    a.use_fake_player();
    a.press(Key::Select);
    assert!(a.playing.is_some());
    assert_eq!(a.playback_phase(), Some(Phase::Starting));
    a.fake_event(PlayerEvent::Duration(7080.0));
    a.fake_event(PlayerEvent::Position(2460.0));
    a.step(1.0 / 60.0);
    assert_eq!(a.playback_phase(), Some(Phase::Playing));
    assert_eq!(a.playback_position(), Some(2460.0));
    a.fake_event(PlayerEvent::Paused(true));
    a.step(1.0 / 60.0);
    assert_eq!(a.playback_phase(), Some(Phase::Paused));
    a.press(Key::Back);
    assert!(a.playback_phase().is_none());
    assert!(a.playing.is_none());
}

#[test]
fn a_player_that_cannot_start_is_reported_without_a_stuck_screen() {
    let mut a = app();
    a.playback = tv_app::playback::Playback::new(Box::new({
        struct Broken;
        impl tv_app::player::Player for Broken {
            fn start(&mut self, _: &str, _: u32) -> Result<(), String> {
                Err("mpv is not installed".into())
            }
            fn toggle_pause(&mut self) {}
            fn seek(&mut self, _: f64) {}
            fn set_audio(&mut self, _: i64) {}
            fn set_subtitle(&mut self, _: Option<i64>) {}
            fn stop(&mut self) {}
            fn poll(&mut self) -> Vec<tv_app::player::PlayerEvent> {
                Vec::new()
            }
            fn is_running(&self) -> bool {
                false
            }
        }
        Broken
    }));
    a.press(Key::Select);
    assert!(a.playback_phase().is_none());
    a.press(Key::Right);
    assert_eq!(a.screen_name(), "home");
}
