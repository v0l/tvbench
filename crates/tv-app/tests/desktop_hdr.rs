use lumina_video_core::display_probe::SurfaceHdr;
use lumina_video_core::playback_plan::{GpuCaps, SurfaceOffer};
use tv_app::app::App;
use tv_app::controls::HdrEnv;
use tv_app::overlay::{Focus, Menu};
use tv_core::colour::{ColourInfo, VideoRange};
use tv_core::hdr::{DisplayHdr, DisplayKind, HdrLink};
#[cfg(target_os = "linux")]
use tv_core::hdr::{HdrDecision, SdrReason};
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
    let offer = if surface_pq {
        SurfaceOffer {
            hdr: SurfaceHdr {
                pq: true,
                hlg: true,
                scrgb: false,
            },
            formats: vec!["Rgb10a2Unorm BT2100_PQ".into()],
            output_now: None,
            fullscreen: false,
        }
    } else {
        SurfaceOffer {
            hdr: SurfaceHdr::default(),
            formats: vec!["Bgra8Unorm SRGB".into()],
            output_now: None,
            fullscreen: false,
        }
    };
    HdrEnv {
        display,
        link: Some(HdrLink::Rgb10),
        kind: DisplayKind::Monitor,
        peak_nits: display.filter(|d| d.pq).map(|_| 400.0),
        display_name: None,
        link_text: None,
        surface: Some(offer),
        output_ramp: None,
        gpu: Some(GpuCaps {
            name: "test gpu".into(),
            texture_format_16bit_norm: true,
            rgb10a2_surface: true,
            max_texture_dimension: 8192,
            dmabuf_import: Err("no dmabuf import in the test".into()),
            ..GpuCaps::unread()
        }),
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
    app.fake_event(lumina_video_core::player_api::PlayerEvent::Duration(600.0));
    app.fake_event(lumina_video_core::player_api::PlayerEvent::Position(2.0));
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

#[test]
fn a_ramped_hdr_output_shows_the_night_light_line_in_the_info_panel() {
    let ramp = "DP-1 changes the HDR signal after the app (night light or gamma ramp): 203 nit grey is shown as R 203 G 39 B 5 nits";
    let mut env = desktop(Some(PQ), true);
    env.output_ramp = Some(ramp.to_string());
    let app = playing_hdr10(env);
    assert_eq!(
        hdr_row(&app, "Output").as_deref(),
        Some("HDR10 PQ to the display")
    );
    assert_eq!(hdr_row(&app, "Output ramp").as_deref(), Some(ramp));
}

#[test]
fn a_clean_hdr_output_has_no_ramp_row() {
    let app = playing_hdr10(desktop(Some(PQ), true));
    assert_eq!(hdr_row(&app, "Output ramp"), None);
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
    assert!(
        !app.controls
            .info
            .as_ref()
            .unwrap()
            .all_text()
            .contains("TV")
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
}

#[test]
fn an_hdr_display_behind_a_window_without_pq_stays_sdr_and_names_the_window() {
    let app = playing_hdr10(desktop(Some(PQ), false));
    assert_eq!(app.hdr_output_peak_nits(), None);
    assert_eq!(
        hdr_row(&app, "Why SDR").as_deref(),
        Some(
            "the window cannot ask for HDR: the window surface offers no such colour space, it offers: Bgra8Unorm SRGB"
        )
    );
    assert_eq!(
        hdr_row(&app, "Display").as_deref(),
        Some("reports HDR10, up to 400 nits")
    );
}

fn output_in(
    mode: lumina_video_core::display_probe::OutputMode,
    transfer: &str,
) -> lumina_video_core::display_probe::OutputNow {
    lumina_video_core::display_probe::OutputNow {
        name: Some("DP-5".into()),
        mode,
        transfer: transfer.into(),
        max_nits: Some(400),
        reference_nits: Some(203),
    }
}

fn hdr_row_after_refresh(app: &mut App, label: &str) -> Option<String> {
    app.controls.info_age = f32::MAX;
    app.settle(0.1);
    hdr_row(app, label)
}

#[test]
fn an_hdr_film_in_a_window_on_an_sdr_output_is_tone_mapped_and_going_fullscreen_sends_hdr() {
    use lumina_video_core::display_probe::OutputMode;
    let mut app = playing_hdr10(desktop(Some(PQ), true));
    assert_eq!(app.hdr_output_peak_nits(), Some(400.0));

    app.set_output_now(Some(output_in(OutputMode::Sdr, "sRGB")));
    assert_eq!(app.hdr_output_peak_nits(), None);
    assert_eq!(
        hdr_row_after_refresh(&mut app, "Why SDR").as_deref(),
        Some(
            "DP-5 is in sRGB mode and the picture is in a window, so it is tone mapped; fullscreen sends HDR and the compositor switches the output"
        )
    );

    app.set_window_fullscreen(true);
    assert_eq!(app.hdr_output_peak_nits(), Some(400.0));
    assert_eq!(hdr_row_after_refresh(&mut app, "Why SDR"), None);

    app.set_window_fullscreen(false);
    assert_eq!(app.hdr_output_peak_nits(), None);

    app.set_output_now(Some(output_in(OutputMode::Pq, "PQ")));
    assert_eq!(app.hdr_output_peak_nits(), Some(400.0));
    assert_eq!(hdr_row_after_refresh(&mut app, "Why SDR"), None);

    app.set_output_now(None);
    assert_eq!(app.hdr_output_peak_nits(), Some(400.0));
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
}

#[test]
fn the_hdr_decision_is_logged_once_with_its_reason_when_sdr_is_chosen() {
    let mut app = playing_hdr10(desktop(Some(PQ), true));
    app.env.settings.hdr_output = false;
    let line = app
        .take_hdr_decision_line()
        .expect("a decision line for the play");
    assert!(
        line.contains("SettingOff") && line.contains("Hdr10") && line.contains("setting off"),
        "{line}"
    );
    assert_eq!(app.take_hdr_decision_line(), None);
    app.env.settings.hdr_output = true;
    let line = app
        .take_hdr_decision_line()
        .expect("a line when the decision changes");
    assert!(line.contains("Pq"), "{line}");
}

#[test]
fn the_decision_line_carries_the_display_and_link_rows_of_the_panel() {
    let env = HdrEnv {
        kind: DisplayKind::Tv,
        display_name: Some("BenQ LCD".into()),
        link_text: Some("1920x1080 60 Hz, RGB, 10 bit fits (from the DRM mode)".into()),
        ..desktop(Some(SDR), true)
    };
    let mut app = playing_hdr10(env);
    let line = app.take_hdr_decision_line().expect("a decision line");
    assert!(
        line.contains("display SDR display (BenQ LCD, no HDR block)")
            && line.contains("hdmi link 1920x1080 60 Hz, RGB, 10 bit fits (from the DRM mode)"),
        "{line}"
    );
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
        Some("you chose SDR for this run, or TVBENCH_HDR=off")
    );
}

#[test]
fn show_as_sdr_on_the_output_row_is_a_button_for_this_run_only_and_why_sdr_turns_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = playing_hdr10(desktop(Some(PQ), true));
    app.persist_to(dir.path());
    app.controls.info_age = f32::MAX;
    app.settle(0.1);
    let at = action_row(&app, "Output", tv_app::playback_info::RowAction::ShowSdr);
    app.controls.overlay.focus = Focus::Menu(Menu::Stats, at);
    app.press(glasswork_core::focus::Key::Select);
    app.controls.info_age = f32::MAX;
    app.settle(0.1);
    assert_eq!(app.hdr_output_peak_nits(), None);
    assert_eq!(hdr_row(&app, "Output").as_deref(), Some("SDR"));
    let at = action_row(&app, "Why SDR", tv_app::playback_info::RowAction::ShowHdr);
    app.controls.overlay.focus = Focus::Menu(Menu::Stats, at);
    app.press(glasswork_core::focus::Key::Select);
    app.controls.info_age = f32::MAX;
    app.settle(0.1);
    assert_eq!(app.hdr_output_peak_nits(), Some(400.0));
    let store = tv_core::store::config_store(dir.path()).unwrap();
    assert_eq!(store.setting_raw("hdr_output").unwrap(), None);
}

fn action_row(app: &App, label: &str, action: tv_app::playback_info::RowAction) -> usize {
    let rows = tv_app::info_panel::flat_rows(app.controls.info.as_ref().unwrap());
    let at = rows
        .iter()
        .position(|r| r.label == label)
        .unwrap_or_else(|| panic!("no {label} row"));
    assert_eq!(rows[at].action, Some(action), "{label}");
    at
}

#[test]
fn clicking_or_tapping_the_show_as_sdr_row_runs_the_same_action_as_select() {
    use glasswork_core::input::{Button, Event, Point, TouchPhase};
    let mut st = tv_app::stage::Stage::with_gpu(std::sync::Arc::new(
        glasswork_render::Gpu::headless().unwrap(),
    ))
    .unwrap();
    for how in ["pointer", "touch"] {
        for (w, h) in [(1280.0_f32, 720.0_f32), (390.0, 844.0)] {
            let mut app = playing_hdr10(desktop(Some(PQ), true));
            app.controls.info_age = f32::MAX;
            let at = action_row(&app, "Output", tv_app::playback_info::RowAction::ShowSdr);
            app.controls.overlay.focus = Focus::Menu(Menu::Stats, at);
            for _ in 0..8 {
                app.settle(0.1);
                st.begin_frame(1.0 / 60.0);
                let _ = app.paint(&mut st, w, h);
            }
            let rect = app
                .player_hits
                .menu
                .iter()
                .find(|(i, _)| *i == at)
                .map(|(_, r)| *r)
                .expect("row painted");
            let (x, y) = rect.center();
            let scale = app.env.layout.scale;
            let p = Point {
                x: x * scale,
                y: y * scale,
            };
            if how == "pointer" {
                app.input(Event::PointerMoved(p));
                for down in [true, false] {
                    app.input(Event::PointerButton {
                        button: Button::Left,
                        down,
                    });
                }
            } else {
                for phase in [TouchPhase::Started, TouchPhase::Ended] {
                    app.input(Event::Touch {
                        id: 1,
                        phase,
                        at: p,
                    });
                }
            }
            app.controls.info_age = f32::MAX;
            app.settle(0.1);
            assert_eq!(app.hdr_output_peak_nits(), None, "{how} {w}x{h}");
        }
    }
}

#[test]
fn the_settings_picture_page_has_no_hdr_row() {
    let mut app = App::stress();
    app.wait_loaded();
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.settle(0.4);
    let labels: Vec<&str> = app
        .settings_view()
        .unwrap()
        .visible_prefs()
        .iter()
        .map(|p| p.label())
        .collect();
    assert!(!labels.iter().any(|l| l.contains("HDR")), "{labels:?}");
}

#[test]
fn why_sdr_button_fits_and_is_painted_at_desktop_and_phone_width() {
    use std::sync::Arc;
    use tv_app::scenes::{rect_violations, violations};
    let mut st =
        tv_app::stage::Stage::with_gpu(Arc::new(glasswork_render::Gpu::headless().unwrap()))
            .unwrap();
    for (w, h) in [(1280.0_f32, 720.0_f32), (390.0, 844.0)] {
        let mut app = playing_hdr10(desktop(Some(PQ), true));
        app.env.settings.hdr_output = false;
        app.controls.info_age = f32::MAX;
        app.settle(0.1);
        let at = action_row(&app, "Why SDR", tv_app::playback_info::RowAction::ShowHdr);
        app.controls.overlay.focus = Focus::Menu(Menu::Stats, at);
        for _ in 0..8 {
            app.settle(0.1);
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(&mut st, w, h);
        }
        let p = app.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        assert!(
            boxes.iter().any(|b| b.0 == "Show as HDR"),
            "{w}x{h}: no button painted"
        );
        let rects: Vec<glasswork_core::geom::Rect> =
            p.panel_rects().into_iter().filter(|r| r.w > 14.0).collect();
        let mut found = violations(&boxes, w, h, h);
        found.extend(rect_violations(&boxes, &rects, w, h, h));
        assert!(found.is_empty(), "{w}x{h}: {found:?}");
        if let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") {
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path =
                std::path::Path::new(&dir).join(format!("why-sdr-{}x{}.png", w as u32, h as u32));
            glasswork_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
    }
}

#[test]
fn a_direct_display_link_from_the_drm_mode_reaches_the_hdmi_link_row_without_a_state_file() {
    let env = HdrEnv {
        kind: DisplayKind::Tv,
        link_text: Some("1920x1080 60 Hz, RGB, 10 bit fits (from the DRM mode)".into()),
        ..desktop(Some(SDR), true)
    };
    let app = playing_hdr10(env);
    assert_eq!(
        hdr_row(&app, "HDMI link").as_deref(),
        Some("1920x1080 60 Hz, RGB, 10 bit fits (from the DRM mode)")
    );
    assert_eq!(hdr_row(&app, "Verified"), None);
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
}

fn edid_without_hdr_block(name: &str) -> Vec<u8> {
    let mut edid = vec![0u8; 128];
    edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    let d = &mut edid[54..72];
    d[3] = 0xFC;
    let mut text = name.as_bytes().to_vec();
    text.push(b'\n');
    text.resize(13, b' ');
    d[5..18].copy_from_slice(&text);
    edid
}

#[test]
fn a_direct_display_read_without_an_hdr_block_says_sdr_display_with_its_name() {
    let edid = edid_without_hdr_block("BenQ LCD");
    let parsed = lumina_video_core::display_probe::parse_edid_hdr(&edid);
    assert!(parsed.is_none());
    let env = HdrEnv {
        kind: DisplayKind::Tv,
        display_name: tv_core::hdr::edid_monitor_name(&edid),
        ..desktop(Some(DisplayHdr::from_edid(parsed.as_ref())), true)
    };
    assert_eq!(env.display_text(), "SDR display (BenQ LCD, no HDR block)");
    let app = playing_hdr10(env);
    assert_eq!(
        hdr_row(&app, "Display").as_deref(),
        Some("SDR display (BenQ LCD, no HDR block)")
    );
}

#[cfg(target_os = "linux")]
fn laptop_and_tv(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("tvbench-drm-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let tv = include_str!("data/edid_hdr_monitor.hex")
        .split_whitespace()
        .filter_map(|t| u8::from_str_radix(t, 16).ok())
        .collect();
    for (name, edid) in [
        ("card0-eDP-1", edid_without_hdr_block("Panel")),
        ("card0-HDMI-A-1", tv),
    ] {
        let connector = dir.join(name);
        std::fs::create_dir_all(&connector).unwrap();
        std::fs::write(connector.join("status"), "connected\n").unwrap();
        std::fs::write(connector.join("edid"), edid).unwrap();
    }
    dir
}

#[cfg(target_os = "linux")]
fn sdr_outputs() -> Vec<lumina_video_core::display_probe::OutputNow> {
    ["eDP-1", "HDMI-A-1"]
        .map(|name| lumina_video_core::display_probe::OutputNow {
            name: Some(name.into()),
            mode: lumina_video_core::display_probe::OutputMode::Sdr,
            transfer: "sRGB".into(),
            max_nits: Some(80),
            reference_nits: Some(80),
        })
        .to_vec()
}

#[cfg(target_os = "linux")]
#[test]
fn the_display_is_read_again_each_time_the_windows_monitor_becomes_known_or_changes() {
    let dir = laptop_and_tv("follow");
    let outputs = sdr_outputs();
    let reads = std::cell::Cell::new(0);
    let read = |monitor: Option<&str>| {
        reads.set(reads.get() + 1);
        tv_app::display_cli::resolve(&dir, monitor, &outputs)
    };
    let mut app = playing_hdr10(desktop(None, true));
    app.set_window_fullscreen(true);

    app.follow_monitor(None, read);
    app.follow_monitor(None, read);
    assert_eq!(reads.get(), 1);
    assert_eq!(
        app.hdr_decision().0,
        HdrDecision::Sdr(SdrReason::DisplayNotRead)
    );

    app.follow_monitor(Some("HDMI-A-1"), read);
    assert_eq!(
        app.hdr_decision().0,
        HdrDecision::Pq {
            link: HdrLink::Rgb10
        }
    );
    assert_eq!(app.hdr_output_peak_nits(), Some(800.0));

    app.follow_monitor(Some("eDP-1"), read);
    assert_eq!(
        app.hdr_decision().0,
        HdrDecision::Sdr(SdrReason::DisplayHasNoPq)
    );
    assert_eq!(app.hdr_output_peak_nits(), None);

    app.follow_monitor(Some("HDMI-A-1"), read);
    assert_eq!(app.hdr_output_peak_nits(), Some(800.0));
    assert_eq!(reads.get(), 4);

    app.set_hdr_env(desktop(None, true));
    app.set_window_fullscreen(true);
    app.follow_monitor(Some("HDMI-A-1"), read);
    assert_eq!(app.hdr_output_peak_nits(), Some(800.0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "linux")]
#[test]
fn play_display_says_why_when_no_screen_can_be_read() {
    let dir = std::env::temp_dir().join(format!("tvbench-drm-none-{}", std::process::id()));
    let report = tv_app::display_cli::report(&dir, Err("no Wayland compositor".into())).json;
    assert!(
        report["screens_unread"]
            .as_str()
            .is_some_and(|why| why.contains("no connected screen")),
        "{report}"
    );
    assert_eq!(report["compositor_outputs_unread"], "no Wayland compositor");
}

#[cfg(target_os = "linux")]
#[test]
fn play_display_answers_for_every_connected_screen() {
    let dir = laptop_and_tv("report");
    let report = tv_app::display_cli::report(&dir, Ok(sdr_outputs())).json;
    let screens = report["screens"].as_array().unwrap();
    assert_eq!(screens.len(), 2);
    let of = |name: &str| screens.iter().find(|s| s["screen"] == name).unwrap();
    assert_eq!(
        of("HDMI-A-1")["hdr10_film_fullscreen"],
        "Pq { link: Rgb10 }"
    );
    assert_eq!(of("HDMI-A-1")["compositor_transfer"], "sRGB");
    assert_eq!(of("eDP-1")["hdr10_film_fullscreen"], "Sdr(DisplayHasNoPq)");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(target_os = "linux")]
#[test]
fn play_display_names_the_screen_whose_output_a_night_light_tints() {
    let dir = laptop_and_tv("ramp");
    let ramp = "HDMI-A-1 changes the HDR signal after the app (night light or gamma ramp): 203 nit grey is shown as R 203 G 39 B 5 nits";
    let report = tv_app::display_cli::report_with(&dir, Ok(sdr_outputs()), |c| {
        (c == "HDMI-A-1").then(|| ramp.to_string())
    })
    .json;
    let screens = report["screens"].as_array().unwrap();
    let of = |name: &str| screens.iter().find(|s| s["screen"] == name).unwrap();
    assert_eq!(of("HDMI-A-1")["output_ramp"], ramp);
    assert_eq!(of("eDP-1")["output_ramp"], serde_json::Value::Null);
    let _ = std::fs::remove_dir_all(&dir);
}
