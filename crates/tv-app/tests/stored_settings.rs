use glass_bench_render::Quality;
use tv_app::app::App;
use tv_app::view_settings::Pref;
use tv_core::focus::Key;

fn app(dir: &std::path::Path) -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.load_saved_settings_from(dir);
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a
}

fn select(a: &mut App, pref: Pref, times: usize) {
    a.go_to_settings_row(pref);
    for _ in 0..times {
        a.press(Key::Select);
        a.settle(0.05);
    }
}

#[test]
fn quality_safe_area_screensaver_and_hdr_output_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    let start = a.env.settings.clone();
    select(&mut a, Pref::Quality, 2);
    select(&mut a, Pref::Overscan, 3);
    select(&mut a, Pref::Screensaver, 2);
    select(&mut a, Pref::HdrOutput, 1);
    let changed = a.env.settings.clone();
    assert_ne!(changed.quality, start.quality);
    assert_ne!(changed.overscan, start.overscan);
    assert_ne!(changed.screensaver, start.screensaver);
    assert_ne!(changed.hdr_output, start.hdr_output);
    drop(a);

    let b = app(dir.path());
    assert_eq!(b.env.settings.quality, changed.quality, "quality");
    assert_eq!(b.env.settings.overscan, changed.overscan, "safe area margin");
    assert_eq!(b.env.settings.screensaver, changed.screensaver, "screensaver");
    assert_eq!(b.env.settings.hdr_output, changed.hdr_output, "HDR output");
}

#[test]
fn every_quality_choice_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    let mut b = App::stress();
    b.wait_loaded();
    for q in [None, Some(Quality::Low), Some(Quality::Medium), Some(Quality::High)] {
        while a.env.settings.quality != q {
            select(&mut a, Pref::Quality, 1);
        }
        b.load_saved_settings_from(dir.path());
        assert_eq!(b.env.settings.quality, q);
    }
}

#[test]
fn a_box_with_no_stored_value_keeps_the_old_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let a = app(dir.path());
    assert_eq!(a.env.settings.quality, None);
    assert_eq!(a.env.settings.overscan, 0);
    assert!(a.env.settings.hdr_output);
}

#[test]
fn every_key_stored_before_is_still_read_and_written_the_same_way() {
    let dir = tempfile::tempdir().unwrap();
    for (name, json) in [
        ("render_scale", "0.75"),
        ("scroll_anchor", "0.5"),
        ("reduced_motion", "true"),
        ("high_contrast", "true"),
        ("key_hints", "false"),
        ("live_list_view", "true"),
        ("guide_background", "false"),
        ("guide_quiet", "2"),
        ("guide_only_idle", "false"),
    ] {
        tv_core::store::config_store(dir.path())
            .unwrap()
            .set_setting_raw(name, json)
            .unwrap();
    }
    let mut a = app(dir.path());
    let s = a.env.settings.clone();
    assert_eq!(s.render_scale, Some(0.75));
    assert_eq!(s.scroll_anchor, 0.5);
    assert!(s.reduced);
    assert!(s.high_contrast);
    assert!(!s.key_hints);
    assert!(s.live.list);
    assert!(!s.live.guide_background);
    assert_eq!(s.live.quiet, 2);
    assert!(!s.live.only_idle);
    select(&mut a, Pref::KeyHints, 1);
    drop(a);
    let raw = |n: &str| {
        tv_core::store::config_store(dir.path())
            .unwrap()
            .setting_raw(n)
            .unwrap()
    };
    assert_eq!(raw("key_hints").as_deref(), Some("true"));
    assert_eq!(raw("render_scale").as_deref(), Some("0.75"));
    assert_eq!(raw("reduced_motion").as_deref(), Some("true"));
    for name in tv_store::settings::DECLARED {
        assert!(
            tv_store::settings::default_json(name).is_some(),
            "{name} lost its default"
        );
    }
}
