use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::screensaver::SLIDE_SECS;
use tv_app::stage::Stage;

fn app(idle_secs: f32) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    a.idle_override = Some(idle_secs);
    a.press(Key::Up);
    a.press(Key::Down);
    a
}

#[test]
fn the_screensaver_starts_after_the_idle_time_on_a_fake_clock() {
    let mut a = app(300.0);
    let step = 1.0 / 60.0;
    let frames_before = (299.0 / step) as usize;
    for _ in 0..frames_before {
        a.step(step);
    }
    assert!(!a.saver_active(), "not before the timeout");
    for _ in 0..(2.0 / step) as usize {
        a.step(step);
    }
    assert!(
        a.saver_active(),
        "starts once the box has been idle for 300 s"
    );
}

#[test]
fn any_key_wakes_it_and_is_not_passed_to_the_screen() {
    let mut a = app(60.0);
    a.settle(61.0);
    assert!(a.saver_active());
    a.press(Key::Right);
    assert!(!a.saver_active());
    assert_eq!(a.screen_name(), "home");
    assert_eq!(
        a.focus_amount(1, 0),
        1.0,
        "the waking key did not move focus"
    );
    a.settle(30.0);
    assert!(!a.saver_active(), "activity restarted the idle timer");
    a.settle(40.0);
    assert!(
        a.saver_active(),
        "and it starts again after another idle spell"
    );
}

#[test]
fn the_backdrop_changes_every_slide_interval() {
    let mut a = app(10.0);
    a.settle(11.0);
    assert!(a.saver_active());
    let first = a.saver_index().unwrap();
    a.settle(SLIDE_SECS + 0.5);
    let second = a.saver_index().unwrap();
    assert_ne!(first, second);
    a.settle(SLIDE_SECS);
    assert_ne!(second, a.saver_index().unwrap());
}

#[test]
fn playback_keeps_the_box_awake() {
    let mut a = app(60.0);
    a.use_fake_player();
    a.press(Key::Select);
    a.wait_loaded();
    a.settle(200.0);
    assert!(!a.saver_active());
}

#[test]
fn the_corner_clock_shows_the_injected_time_not_a_constant() {
    let n = Arc::new(AtomicU32::new(0));
    let n2 = n.clone();
    let mut a = app(0.0);
    a.wall_clock = Box::new(move || format!("T{}", n2.load(Ordering::SeqCst)));
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let p = a.paint(&mut st, 960.0, 540.0);
    assert!(p.text_runs().iter().any(|t| t == "T0"));
    n.store(7, Ordering::SeqCst);
    let p = a.paint(&mut st, 960.0, 540.0);
    assert!(p.text_runs().iter().any(|t| t == "T7"));
    assert!(!p.text_runs().iter().any(|t| t == "21:40"));
}

#[test]
fn the_screensaver_paints_the_item_title_and_the_clock() {
    let mut a = app(10.0);
    a.wall_clock = Box::new(|| "09:15".to_string());
    a.settle(11.0);
    assert!(a.saver_active());
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let p = a.paint(&mut st, 960.0, 540.0);
    let runs = p.text_runs();
    assert!(runs.iter().any(|t| t == "09:15"));
    assert!(runs.len() <= 4, "the saver hides the launcher UI: {runs:?}");
    assert!(!runs.iter().any(|t| t == "Continue watching" || t == "Play"));
}

#[test]
fn a_never_setting_disables_it() {
    let mut a = app(0.0);
    a.settle(5000.0);
    assert!(!a.saver_active());
}
