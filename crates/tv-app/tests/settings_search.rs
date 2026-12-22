use glass_bench_core::input::Event;
use tv_app::app::App;
use tv_app::settings_registry::CategoryId;
use tv_app::settings_rows;
use tv_app::view_settings::{Level, Pref};

fn app() -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a
}

fn focused_pref(a: &App) -> Option<Pref> {
    a.settings_view()?.focused_pref()
}

#[test]
fn a_deep_link_opens_the_row_from_any_screen() {
    let mut a = App::stress();
    a.wait_loaded();
    a.settle(0.4);
    assert_eq!(a.screen_name(), "home");
    assert!(a.open_settings("picture/deinterlace"));
    assert_eq!(a.screen_name(), "settings");
    assert_eq!(a.settings_view().unwrap().category(), CategoryId::Picture);
    assert_eq!(focused_pref(&a), Some(Pref::Deinterlace));
}

#[test]
fn a_deep_link_written_for_the_old_categories_still_opens_its_row() {
    let mut a = app();
    assert!(a.open_settings("video/reduced-motion"));
    assert_eq!(
        a.settings_view().unwrap().category(),
        CategoryId::Accessibility
    );
    assert_eq!(focused_pref(&a), Some(Pref::ReducedMotion));
    assert!(a.open_settings("remote/key-hints"));
    assert_eq!(
        a.settings_view().unwrap().category(),
        CategoryId::Accessibility
    );
    assert_eq!(focused_pref(&a), Some(Pref::KeyHints));
}

#[test]
fn a_deep_link_to_a_category_selects_it_in_the_column() {
    let mut a = app();
    assert!(a.open_settings("subtitles"));
    let s = a.settings_view().unwrap();
    assert_eq!(s.category(), CategoryId::Subtitles);
    assert_eq!(s.level(), Level::Column);
}

#[test]
fn an_unknown_deep_link_changes_nothing() {
    let mut a = app();
    let before = a.settings_view().unwrap().category();
    assert!(!a.open_settings("picture/warp-drive"));
    assert!(!a.open_settings("nowhere"));
    assert_eq!(a.settings_view().unwrap().category(), before);
}

#[test]
fn every_visible_row_has_a_deep_link_that_lands_on_it() {
    let mut a = app();
    for pref in a.settings_view().unwrap().visible_prefs() {
        if !tv_app::settings_registry::kind_of(pref).is_some_and(|k| k.focusable()) {
            continue;
        }
        let path = settings_rows::path_of(pref).unwrap();
        assert!(a.open_settings(&path), "{path}");
        assert_eq!(focused_pref(&a), Some(pref), "{path}");
    }
}

#[test]
fn typing_on_the_settings_screen_jumps_to_the_matching_row() {
    let mut a = app();
    for c in "screensaver".chars() {
        a.input(Event::Text(c.to_string()));
    }
    a.settle(0.2);
    assert_eq!(focused_pref(&a), Some(Pref::Screensaver));
    a.settle(2.0);
    for c in "delay".chars() {
        a.input(Event::Text(c.to_string()));
    }
    let p = focused_pref(&a);
    assert!(
        matches!(p, Some(Pref::Audio(_)) | Some(Pref::Subtitle(_))),
        "{p:?}"
    );
}
