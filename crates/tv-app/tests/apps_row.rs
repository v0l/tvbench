use std::sync::{Arc, Mutex};

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::launch_app::{FakeLauncher, LaunchPlan};

fn app_with_launcher(fail: bool) -> (App, Arc<Mutex<Vec<LaunchPlan>>>) {
    let mut a = App::new();
    let fake = FakeLauncher {
        fail,
        ..FakeLauncher::default()
    };
    let log = fake.log.clone();
    a.launcher = Box::new(fake);
    a.wait_loaded();
    a.settle(1.0);
    (a, log)
}

fn focus_app(a: &mut App, id: &str) {
    let col = a
        .catalogue
        .entries()
        .iter()
        .position(|e| e.id == id)
        .unwrap();
    for _ in 0..30 {
        a.press(Key::Down);
        a.settle(0.1);
    }
    for _ in 0..col {
        a.press(Key::Right);
        a.settle(0.1);
    }
}

#[test]
fn the_last_home_row_is_the_apps_row_with_every_catalogue_entry() {
    let (mut a, _) = app_with_launcher(false);
    focus_app(&mut a, "jellyfin");
    assert_eq!(a.focused().unwrap().1, 0);
    assert_eq!(a.home_apps_row(), a.focused().map(|f| f.0));
    assert_eq!(a.home_app_count(), a.catalogue.entries().len());
}

#[cfg(unix)]
#[test]
fn selecting_a_web_app_launches_the_browser_with_its_profile() {
    let (mut a, log) = app_with_launcher(false);
    focus_app(&mut a, "peertube");
    a.press(Key::Select);
    a.settle(0.2);
    let plans = log.lock().unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].args, vec!["https://joinpeertube.org/instances"]);
    assert!(plans[0].data_home.ends_with("browser/peertube"));
}

#[test]
fn selecting_a_widevine_app_explains_and_launches_nothing() {
    let (mut a, log) = app_with_launcher(false);
    focus_app(&mut a, "netflix");
    a.press(Key::Select);
    a.settle(0.2);
    assert!(log.lock().unwrap().is_empty());
    assert!(a.toast_text().unwrap().contains("Widevine"));
}

#[test]
fn a_missing_browser_shows_a_toast_instead_of_failing_silently() {
    let (mut a, log) = app_with_launcher(true);
    focus_app(&mut a, "twitch");
    a.press(Key::Select);
    a.settle(0.2);
    assert!(log.lock().unwrap().is_empty());
    assert!(a.toast_text().unwrap().starts_with("Cannot open Twitch"));
}

#[test]
fn selecting_a_built_in_source_opens_settings() {
    let (mut a, _) = app_with_launcher(false);
    focus_app(&mut a, "jellyfin");
    a.press(Key::Select);
    a.settle(0.5);
    assert_eq!(a.screen_name(), "settings");
}
