use tv_app::app::App;
use tv_app::controls::HdrEnv;
use tv_app::overlay::{Focus, Menu};
use tv_app::view_settings::Pref;
use tv_core::colour::{ColourInfo, VideoRange};
use tv_core::hdr::{DisplayHdr, DisplayKind, HdrLink};
use tv_core::media::MediaId;

const PQ: DisplayHdr = DisplayHdr {
    pq: true,
    hlg: false,
    static_metadata_type1: true,
};
const SDR: DisplayHdr = DisplayHdr {
    pq: false,
    hlg: false,
    static_metadata_type1: false,
};

fn desktop(display: Option<DisplayHdr>, surface_pq: bool) -> HdrEnv {
    HdrEnv {
        display,
        link: Some(HdrLink::Rgb10),
        kind: DisplayKind::Monitor,
        peak_nits: display.filter(|d| d.pq).map(|_| 400.0),
        surface_pq: Some(surface_pq),
    }
}

fn playing_hdr10(env: HdrEnv) -> App {
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.set_hdr_env(env);
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    app.set_video_live(true);
    app.fake_event(tv_app::player::PlayerEvent::Duration(600.0));
    app.fake_event(tv_app::player::PlayerEvent::Position(2.0));
    app.settle(0.1);
    app.playback
        .player
        .set_colour(Some(ColourInfo::new(VideoRange::Hdr10)));
    app.controls.overlay.focus = Focus::Menu(Menu::Stats, 0);
    app.controls.info_age = f32::MAX;
    app.settle(0.1);
    app
}

fn hdr_row(app: &App, label: &str) -> Option<String> {
    app.controls
        .info
        .as_ref()
        .and_then(|i| i.value_in("HDR", label).map(str::to_string))
}

fn settings_hint(env: HdrEnv) -> String {
    let mut app = App::stress();
    app.wait_loaded();
    app.set_hdr_env(env);
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.settle(0.4);
    app.go_to_settings_row(Pref::HdrOutput);
    app.settings_view()
        .unwrap()
        .hint_of(Pref::HdrOutput, &app.env)
}

#[test]
fn a_desktop_display_that_was_not_read_is_never_called_a_tv_without_hdr() {
    let app = playing_hdr10(desktop(None, true));
    assert_eq!(app.hdr_output_peak_nits(), None);
    assert_eq!(hdr_row(&app, "Output").as_deref(), Some("SDR"));
    assert_eq!(
        hdr_row(&app, "Why SDR").as_deref(),
        Some("the display was not read on this platform")
    );
    assert!(!app.controls.info.as_ref().unwrap().all_text().contains("TV"));
    assert_eq!(
        settings_hint(desktop(None, true)),
        "The display was not read on this platform, HDR video is tone mapped to SDR"
    );
}

#[test]
fn a_desktop_display_read_without_hdr10_says_so() {
    let app = playing_hdr10(desktop(Some(SDR), true));
    assert_eq!(app.hdr_output_peak_nits(), None);
    assert_eq!(
        hdr_row(&app, "Why SDR").as_deref(),
        Some("the display did not report HDR10 support")
    );
    assert_eq!(
        settings_hint(desktop(Some(SDR), true)),
        "The display did not report HDR10, HDR video is tone mapped to SDR"
    );
}

#[test]
fn an_hdr_display_behind_a_window_without_pq_stays_sdr_and_names_the_window() {
    let app = playing_hdr10(desktop(Some(PQ), false));
    assert_eq!(app.hdr_output_peak_nits(), None);
    assert_eq!(
        hdr_row(&app, "Why SDR").as_deref(),
        Some("the window cannot ask for HDR on this system")
    );
    assert_eq!(
        hdr_row(&app, "Display").as_deref(),
        Some("reports HDR10, up to 400 nits")
    );
    assert!(settings_hint(desktop(Some(PQ), false)).contains("this window cannot ask for HDR"));
}

#[test]
fn an_hdr_display_with_a_pq_window_sends_hdr10_at_the_display_peak() {
    let app = playing_hdr10(desktop(Some(PQ), true));
    assert_eq!(app.hdr_output_peak_nits(), Some(400.0));
    assert_eq!(
        hdr_row(&app, "Output").as_deref(),
        Some("HDR10 PQ to the display")
    );
    assert_eq!(hdr_row(&app, "Why SDR"), None);
    assert_eq!(
        settings_hint(desktop(Some(PQ), true)),
        "The display reports HDR10, up to 400 nits. Auto sends HDR when the video is HDR"
    );
}

#[test]
fn the_hdr_decision_is_logged_once_with_its_reason_when_the_setting_is_off() {
    let mut app = playing_hdr10(desktop(Some(PQ), true));
    app.env.settings.hdr_output = false;
    let line = app.take_hdr_decision_line().expect("a decision line for the play");
    assert!(line.contains("SettingOff") && line.contains("Hdr10") && line.contains("setting off"), "{line}");
    assert_eq!(app.take_hdr_decision_line(), None);
    app.env.settings.hdr_output = true;
    let line = app.take_hdr_decision_line().expect("a line when the decision changes");
    assert!(line.contains("Pq"), "{line}");
}

#[test]
fn the_off_setting_wins_over_an_hdr_display() {
    let mut app = playing_hdr10(desktop(Some(PQ), true));
    app.env.settings.hdr_output = false;
    app.controls.info_age = f32::MAX;
    app.settle(0.1);
    assert_eq!(app.hdr_output_peak_nits(), None);
    assert_eq!(
        hdr_row(&app, "Why SDR").as_deref(),
        Some("HDR output is off in Settings")
    );
}

#[test]
fn why_sdr_is_a_button_that_turns_hdr_output_on_and_stores_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = playing_hdr10(desktop(Some(PQ), true));
    app.env.settings.hdr_output = false;
    app.persist_to(dir.path());
    app.controls.info_age = f32::MAX;
    app.settle(0.1);
    let rows = tv_app::info_panel::flat_rows(app.controls.info.as_ref().unwrap());
    let at = rows.iter().position(|r| r.label == "Why SDR").unwrap();
    assert_eq!(rows[at].action, Some(tv_app::playback_info::RowAction::TurnOnHdr));
    app.controls.overlay.focus = Focus::Menu(Menu::Stats, at);
    app.press(tv_core::focus::Key::Select);
    app.settle(0.1);
    assert!(app.env.settings.hdr_output);
    assert_eq!(hdr_row(&app, "Why SDR"), None);
    assert_eq!(app.hdr_output_peak_nits(), Some(400.0));
    let raw = tv_core::store::config_store(dir.path()).unwrap().setting_raw("hdr_output").unwrap();
    assert_eq!(raw.as_deref(), Some("true"));
}

#[test]
fn the_video_row_in_settings_offers_turn_on_only_while_hdr_output_is_off() {
    let mut app = App::stress();
    app.wait_loaded();
    app.env.settings.hdr_output = false;
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.settle(0.4);
    let v = app.settings_view().unwrap();
    assert!(v.visible_prefs().contains(&Pref::HdrTurnOn));
    assert_eq!(v.value_of(Pref::HdrTurnOn, &app.env), "Turn on");
    app.go_to_settings_row(Pref::HdrTurnOn);
    app.press(tv_core::focus::Key::Select);
    app.settle(0.4);
    assert!(app.env.settings.hdr_output);
    assert!(!app.settings_view().unwrap().visible_prefs().contains(&Pref::HdrTurnOn));
}

#[test]
fn why_sdr_button_fits_and_is_painted_at_desktop_and_phone_width() {
    use std::sync::Arc;
    use tv_app::scenes::{rect_violations, violations};
    let mut st = tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1280.0_f32, 720.0_f32), (390.0, 844.0)] {
        let mut app = playing_hdr10(desktop(Some(PQ), true));
        app.env.settings.hdr_output = false;
        app.controls.info_age = f32::MAX;
        app.settle(0.1);
        let rows = tv_app::info_panel::flat_rows(app.controls.info.as_ref().unwrap());
        let at = rows.iter().position(|r| r.label == "Why SDR").unwrap();
        app.controls.overlay.focus = Focus::Menu(Menu::Stats, at);
        for _ in 0..8 {
            app.settle(0.1);
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(&mut st, w, h);
        }
        let p = app.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        assert!(boxes.iter().any(|b| b.0 == "Turn on"), "{w}x{h}: no button painted");
        let rects: Vec<tv_core::geom::Rect> =
            p.panel_rects().into_iter().filter(|r| r.w > 14.0).collect();
        let mut found = violations(&boxes, w, h, h);
        found.extend(rect_violations(&boxes, &rects, w, h, h));
        assert!(found.is_empty(), "{w}x{h}: {found:?}");
        if let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") {
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(&dir).join(format!("why-sdr-{}x{}.png", w as u32, h as u32));
            glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
    }
}

#[test]
fn a_tv_keeps_naming_the_tv() {
    let env = HdrEnv {
        kind: DisplayKind::Tv,
        ..desktop(Some(SDR), true)
    };
    let app = playing_hdr10(env);
    assert_eq!(
        hdr_row(&app, "Why SDR").as_deref(),
        Some("the TV did not report HDR10 support")
    );
    assert!(settings_hint(env).starts_with("The TV did not report HDR10"));
}
