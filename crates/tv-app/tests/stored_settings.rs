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
    select(&mut a, Pref::Overscan, 0);
    for _ in 0..3 {
        a.press(Key::Right);
    }
    select(&mut a, Pref::Screensaver, 1);
    a.press(Key::Down);
    a.press(Key::Select);
    select(&mut a, Pref::HdrOutput, 1);
    let changed = a.env.settings.clone();
    assert_ne!(changed.quality, start.quality);
    assert_ne!(changed.overscan, start.overscan, "{changed:?}");
    assert_ne!(changed.screensaver, start.screensaver, "{start:?} {changed:?}");
    assert_ne!(changed.hdr_output, start.hdr_output);
    drop(a);

    let b = app(dir.path());
    assert_eq!(b.env.settings.quality, changed.quality, "quality");
    assert_eq!(b.env.settings.overscan, changed.overscan, "safe area margin");
    assert_eq!(b.env.settings.screensaver, changed.screensaver, "screensaver");
    assert_eq!(b.env.settings.hdr_output, changed.hdr_output, "HDR output");
}

#[cfg(feature = "os")]
#[test]
fn match_refresh_rate_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    assert_eq!(a.env.settings.refresh_match, tv_core::refresh::Match::Auto);
    select(&mut a, Pref::RefreshMatch, 1);
    let changed = a.env.settings.refresh_match;
    assert_ne!(changed, tv_core::refresh::Match::Auto);
    drop(a);
    let b = app(dir.path());
    assert_eq!(b.env.settings.refresh_match, changed);
}

#[test]
fn audio_output_preference_defaults_to_auto_in_a_fresh_config_and_survives_a_restart() {
    use tv_core::media_policy::audio_policy::OutputPreference;
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        tv_store::settings::default_json("audio_output_preference"),
        Some("\"Auto\"")
    );
    let mut a = app(dir.path());
    assert_eq!(a.env.audio.preference, OutputPreference::Auto);
    select(&mut a, Pref::Audio(tv_app::audio_control::Row::Preference), 1);
    a.press(Key::Down);
    a.press(Key::Select);
    let changed = a.env.audio.preference;
    assert_ne!(changed, OutputPreference::Auto);
    drop(a);
    let b = app(dir.path());
    assert_eq!(b.env.audio.preference, changed);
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

const OLD_BUILD_BLOB: [(&str, &str); 18] = [
    ("quality", "\"medium\""),
    ("render_scale", "0.5"),
    ("reduced_motion", "true"),
    ("high_contrast", "true"),
    ("key_hints", "false"),
    ("scroll_anchor", "0.38"),
    ("safe_area", "3"),
    ("screensaver", "4"),
    ("hdr_output", "false"),
    ("live_list_view", "true"),
    ("guide_background", "false"),
    ("guide_quiet", "1"),
    ("guide_only_idle", "false"),
    ("deinterlace", "{\"mode\":\"Always\",\"quality\":\"Bob\"}"),
    (
        "subtitles",
        "{\"size_index\":4,\"plate\":false,\"opacity_index\":1,\"position_index\":2,\"delay_tenths\":-7}",
    ),
    (
        "audio",
        "{\"output\":\"auto\",\"channels\":\"5.1\",\"volume\":40,\"mute\":true,\"delay_ms\":-150,\"passthrough\":false}",
    ),
    ("log_level", "\"info\""),
    ("metadata_paused", "false"),
];

#[test]
fn a_settings_store_saved_by_the_build_before_the_regrouping_loads_into_every_new_row() {
    use tv_app::audio_control::Row as A;
    use tv_app::subtitle_prefs::Row as S;
    let dir = tempfile::tempdir().unwrap();
    let store = tv_core::store::config_store(dir.path()).unwrap();
    for (name, json) in OLD_BUILD_BLOB {
        store.set_setting_raw(name, json).unwrap();
    }
    drop(store);
    let mut a = app(dir.path());
    a.env.audio.load_from(dir.path());
    a.controls.volume = a.env.audio.settings.volume;
    a.controls.muted = a.env.audio.settings.mute;
    assert_eq!(a.env.audio.settings.volume, 40, "{:?}", a.env.audio.notice);
    let s = a.env.settings.clone();
    assert_eq!(s.quality, Some(Quality::Medium));
    assert_eq!(s.render_scale, Some(0.5));
    assert!(s.reduced && s.high_contrast && !s.key_hints);
    assert_eq!((s.overscan, s.screensaver, s.hdr_output), (3, 4, false));
    assert!(s.live.list && !s.live.guide_background && !s.live.only_idle);
    assert_eq!(s.live.quiet, 1);
    assert_eq!(s.deinterlace.mode, tv_core::deinterlace::Mode::Always);
    assert_eq!(s.deinterlace.quality, tv_core::deinterlace::Quality::Bob);
    assert_eq!(s.subtitles.size_index, 4);
    assert_eq!(s.subtitles.delay_tenths, -7);
    let shown = |a: &mut App, p: Pref| {
        a.go_to_settings_row(p);
        let v = a.settings_view().unwrap();
        assert_eq!(v.focused_pref(), Some(p), "{p:?} is not reachable");
        v.value_of(p, &a.env)
    };
    assert_eq!(shown(&mut a, Pref::Quality), "Medium");
    assert_eq!(shown(&mut a, Pref::RenderScale), "50 percent");
    assert_eq!(shown(&mut a, Pref::Deinterlace), "Always");
    assert_eq!(shown(&mut a, Pref::Overscan), "3 percent");
    assert_eq!(shown(&mut a, Pref::Screensaver), "After 30 min");
    assert_eq!(shown(&mut a, Pref::KeyHints), "Off");
    assert_eq!(shown(&mut a, Pref::Subtitle(S::Size)), "62 px");
    assert_eq!(shown(&mut a, Pref::Audio(A::Volume)), "40 percent, muted");
    assert_eq!(shown(&mut a, Pref::Audio(A::Channels)), "5.1");
    drop(a);
    let raw = |n: &str| {
        tv_core::store::config_store(dir.path())
            .unwrap()
            .setting_raw(n)
            .unwrap()
    };
    for (name, json) in OLD_BUILD_BLOB {
        let now: serde_json::Value = serde_json::from_str(&raw(name).unwrap()).unwrap();
        let then: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(now, then, "{name} was rewritten");
    }
}
