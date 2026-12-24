use glass_bench_core::focus::Key;
use glass_bench_render::Quality;
use tv_app::app::App;
use tv_app::view_settings::Pref;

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
fn quality_safe_area_and_screensaver_survive_a_restart() {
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
    let changed = a.env.settings.clone();
    assert_ne!(changed.quality, start.quality);
    assert_ne!(changed.overscan, start.overscan, "{changed:?}");
    assert_ne!(
        changed.screensaver, start.screensaver,
        "{start:?} {changed:?}"
    );
    drop(a);

    let b = app(dir.path());
    assert_eq!(b.env.settings.quality, changed.quality, "quality");
    assert_eq!(
        b.env.settings.overscan, changed.overscan,
        "safe area margin"
    );
    assert_eq!(
        b.env.settings.screensaver, changed.screensaver,
        "screensaver"
    );
}

#[test]
fn the_theme_style_survives_a_restart_and_drives_the_global_look() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    assert_eq!(a.env.settings.style, "cinema");
    let cinema_paper = tv_app::ui::paper(1.0);
    select(&mut a, Pref::Style, 1);
    let changed = a.env.settings.style.clone();
    assert_eq!(changed, "flat");
    a.settle(0.1);
    assert_eq!(tv_app::theme::installed_style(), "flat");
    assert_ne!(tv_app::ui::paper(1.0), cinema_paper);
    drop(a);
    let b = app(dir.path());
    assert_eq!(b.env.settings.style, changed);
    tv_app::theme::install("cinema");
}

fn keys_off_their_default(dir: &std::path::Path) -> Vec<String> {
    let store = tv_core::store::config_store(dir).unwrap();
    let mut wrong = Vec::new();
    for (name, default) in tv_store::settings::DEFAULTS {
        let Some(raw) = store.setting_raw(name).unwrap() else {
            continue;
        };
        let now: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let want: serde_json::Value = serde_json::from_str(default).unwrap();
        if now != want {
            wrong.push(format!("{name}: stored {raw}, default {default}"));
        }
    }
    wrong
}

#[test]
fn a_first_start_that_persists_writes_every_key_at_its_default() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    select(&mut a, Pref::KeyHints, 1);
    select(&mut a, Pref::KeyHints, 1);
    drop(a);
    let store = tv_core::store::config_store(dir.path()).unwrap();
    assert!(
        store.setting_raw("key_hints").unwrap().is_some(),
        "nothing was persisted"
    );
    let wrong = keys_off_their_default(dir.path());
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn choosing_each_simple_row_default_through_the_keys_stores_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    for pref in [
        Pref::Quality,
        Pref::RenderScale,
        Pref::ReducedMotion,
        Pref::HighContrast,
        Pref::KeyHints,
        Pref::DebugOverlay,
        Pref::Screensaver,
        Pref::Style,
    ] {
        let mut presses = 0;
        loop {
            select(&mut a, pref, 1);
            presses += 1;
            let wrong = keys_off_their_default(dir.path());
            if !wrong.iter().any(|w| w.starts_with(pref_key(pref))) || presses > 8 {
                break;
            }
        }
        let wrong = keys_off_their_default(dir.path());
        assert!(
            !wrong.iter().any(|w| w.starts_with(pref_key(pref))),
            "{pref:?}: {wrong:?}"
        );
    }
}

#[test]
fn changing_one_row_writes_only_that_key_not_the_in_memory_value_of_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::stress();
    a.wait_loaded();
    a.env.settings.reduced = true;
    a.persist_to(dir.path());
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    select(&mut a, Pref::KeyHints, 1);
    drop(a);
    let store = tv_core::store::config_store(dir.path()).unwrap();
    assert_eq!(
        store.setting_raw("key_hints").unwrap().as_deref(),
        Some("false")
    );
    assert_eq!(store.setting_raw("reduced_motion").unwrap(), None);
    assert_eq!(store.setting_raw("render_scale").unwrap(), None);
}

#[test]
fn every_stored_key_names_its_input_path_or_the_reason_it_has_none() {
    let covered: &[(&str, &str)] = &[
        (
            "quality",
            "Pref::Quality in choosing_each_simple_row_default",
        ),
        (
            "render_scale",
            "Pref::RenderScale in choosing_each_simple_row_default",
        ),
        (
            "reduced_motion",
            "Pref::ReducedMotion in choosing_each_simple_row_default",
        ),
        (
            "high_contrast",
            "Pref::HighContrast in choosing_each_simple_row_default",
        ),
        (
            "key_hints",
            "Pref::KeyHints in choosing_each_simple_row_default",
        ),
        (
            "debug_overlay",
            "Pref::DebugOverlay in choosing_each_simple_row_default",
        ),
        (
            "screensaver",
            "Pref::Screensaver in choosing_each_simple_row_default",
        ),
        (
            "style",
            "Pref::Style in the_theme_style_survives_a_restart_and_drives_the_global_look",
        ),
        (
            "safe_area",
            "Pref::Overscan, a number row, in quality_safe_area_and_screensaver_survive_a_restart",
        ),
        (
            "scroll_anchor",
            "no row, set by the layout, written only when it changes",
        ),
        (
            "refresh_match",
            "Pref::RefreshMatch with the os feature, match_refresh_rate_survives_a_restart",
        ),
        (
            "audio_output_preference",
            "Pref::Audio(Preference), audio_output_preference_defaults_to_auto_in_a_fresh_config_and_survives_a_restart",
        ),
        (
            "audio_language",
            "Pref::Audio(Language), the_audio_language_defaults_to_auto_reaches_the_player_and_survives_a_restart",
        ),
        (
            "deinterlace",
            "stored as an object, deinterlace_prefs round trip tests",
        ),
        ("subtitles", "stored as an object, subtitle_settings.rs"),
        ("audio", "stored as an object, audio_settings.rs"),
        ("live_list_view", "LivePrefs, live_screen tests"),
        ("guide_background", "LivePrefs, background_guide.rs"),
        ("guide_quiet", "LivePrefs, background_guide.rs"),
        ("guide_only_idle", "LivePrefs, background_guide.rs"),
        ("metadata_sources", "Metadata screen, metadata_journey.rs"),
        ("metadata_threshold", "Metadata screen, metadata_journey.rs"),
        ("metadata_paused", "Metadata screen, metadata_journey.rs"),
        (
            "metadata_while_playing",
            "Metadata screen, metadata_journey.rs",
        ),
        ("metadata_budget", "Metadata screen, metadata_journey.rs"),
        ("log_level", "no row, tvbench log level in cli.rs"),
        (
            "log_cover_minutes",
            "no row, tvbench config set log_cover_minutes N",
        ),
        (
            "log_share_percent",
            "no row, tvbench config set log_share_percent N",
        ),
    ];
    let capability_decisions: &[(&str, &str)] = &[
        (
            "hdr_output",
            "removed: HDR is automatic, RETIRED deletes it at start, TVBENCH_HDR=off and Show as SDR are per run",
        ),
        (
            "refresh_match",
            "kept: visible row, default Auto, Off is a real choice for displays that blank on a switch",
        ),
        ("deinterlace", "kept: visible row, default Auto"),
        (
            "audio",
            "kept: output, speakers, level and delay are user choices, what the output takes is read from the device",
        ),
        (
            "audio_output_preference",
            "kept: a real choice between two orders of the same tiers, default Auto",
        ),
        (
            "audio_language",
            "kept: which language the user listens in cannot be read from a device, default follows the system",
        ),
        (
            "metadata_sources",
            "kept: per source on the Metadata screen",
        ),
        (
            "quality",
            "kept: Auto default, the row shows a lower choice",
        ),
        (
            "render_scale",
            "kept: Auto default, the row shows a lower choice",
        ),
        ("guide_background", "kept: visible Live TV row, default on"),
        (
            "log_level",
            "kept: set with tvbench log level, default info",
        ),
        (
            "log_cover_minutes",
            "kept: sizes one log file, default 150 minutes, the length of a long film",
        ),
        (
            "log_share_percent",
            "kept: share of the log volume's free space the log may take, default 2",
        ),
    ];
    for (k, _) in capability_decisions {
        assert!(
            tv_store::settings::default_json(k).is_some()
                || tv_store::settings::RETIRED.contains(k),
            "{k} is neither stored nor retired"
        );
    }
    for (name, _) in tv_store::settings::DEFAULTS {
        assert!(
            covered.iter().any(|(k, _)| k == name),
            "{name} has no input path or reason listed"
        );
    }
    for (k, _) in covered {
        assert!(
            tv_store::settings::default_json(k).is_some(),
            "{k} is not a stored key"
        );
    }
}

fn pref_key(p: Pref) -> &'static str {
    match p {
        Pref::Quality => "quality",
        Pref::RenderScale => "render_scale",
        Pref::ReducedMotion => "reduced_motion",
        Pref::HighContrast => "high_contrast",
        Pref::KeyHints => "key_hints",
        Pref::DebugOverlay => "debug_overlay",
        Pref::Screensaver => "screensaver",
        Pref::Style => "style",
        _ => unreachable!(),
    }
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
    use lumina_video_core::audio_policy::OutputPreference;
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        tv_store::settings::default_json("audio_output_preference"),
        Some("\"Auto\"")
    );
    let mut a = app(dir.path());
    assert_eq!(a.env.audio.preference, OutputPreference::Auto);
    select(
        &mut a,
        Pref::Audio(tv_app::audio_control::Row::Preference),
        1,
    );
    a.press(Key::Down);
    a.press(Key::Select);
    let changed = a.env.audio.preference;
    assert_ne!(changed, OutputPreference::Auto);
    drop(a);
    let b = app(dir.path());
    assert_eq!(b.env.audio.preference, changed);
}

#[test]
fn the_audio_language_defaults_to_auto_reaches_the_player_and_survives_a_restart() {
    use tv_app::audio_control::{LANGUAGE_AUTO, Row, language_choices};
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        tv_store::settings::default_json("audio_language"),
        Some("\"auto\"")
    );
    let mut a = app(dir.path());
    assert_eq!(a.env.audio.language, LANGUAGE_AUTO);
    assert_eq!(a.env.audio.value(Row::Language), "Auto");
    let irish = language_choices()
        .iter()
        .position(|(code, _)| *code == "ga")
        .unwrap();
    a.env.audio.set_language_index(irish);
    a.audio_changed();
    assert_eq!(a.env.audio.value(Row::Language), "Irish");
    assert_eq!(
        lumina_video_core::audio_policy::wanted_language().as_deref(),
        Some("ga")
    );
    drop(a);
    lumina_video_core::audio_policy::prefer_language(None);
    let b = app(dir.path());
    assert_eq!(b.env.audio.language, "ga");
    assert_eq!(
        lumina_video_core::audio_policy::wanted_language().as_deref(),
        Some("ga"),
        "loading the setting tells the player"
    );
    lumina_video_core::audio_policy::prefer_language(None);
}

#[test]
fn every_quality_choice_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app(dir.path());
    let mut b = App::stress();
    b.wait_loaded();
    for q in [
        None,
        Some(Quality::Low),
        Some(Quality::Medium),
        Some(Quality::High),
    ] {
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

const OLD_BUILD_BLOB: [(&str, &str); 17] = [
    ("quality", "\"medium\""),
    ("render_scale", "0.5"),
    ("reduced_motion", "true"),
    ("high_contrast", "true"),
    ("key_hints", "false"),
    ("scroll_anchor", "0.38"),
    ("safe_area", "3"),
    ("screensaver", "4"),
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
    assert_eq!((s.overscan, s.screensaver), (3, 4));
    assert!(s.live.list && !s.live.guide_background && !s.live.only_idle);
    assert_eq!(s.live.quiet, 1);
    assert_eq!(
        s.deinterlace.mode,
        lumina_video_core::deinterlace::policy::Mode::Always
    );
    assert_eq!(
        s.deinterlace.quality,
        lumina_video_core::deinterlace::policy::Quality::Bob
    );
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
