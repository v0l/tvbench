use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use lumina_video_core::audio_passthrough::{Eld, EldFormat as Format, EldSad as Sad};
use tv_app::app::{App, RemoteLink};
use tv_app::audio_control::AudioControl;
use tv_app::audio_control::Row;
use tv_app::scenes::{SIZES, violations};
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use tv_core::audio::outputs::{FakeOutputs, Kind, Output};
use tv_core::audio::settings::AudioSettings;
use tv_remote::service::{Request, Service, os_rng};

fn eld() -> Eld {
    Eld::from_descriptors(
        "Living room receiver with a long name",
        true,
        0x0f,
        0,
        &[
            Sad {
                format: Format::Lpcm,
                max_channels: 6,
                rates_hz: vec![48000],
                detail: 0,
            },
            Sad {
                format: Format::Ac3,
                max_channels: 6,
                rates_hz: vec![48000],
                detail: 0,
            },
            Sad {
                format: Format::Eac3,
                max_channels: 8,
                rates_hz: vec![48000],
                detail: 0,
            },
            Sad {
                format: Format::TrueHd,
                max_channels: 8,
                rates_hz: vec![48000],
                detail: 0,
            },
            Sad {
                format: Format::DtsHd,
                max_channels: 8,
                rates_hz: vec![48000],
                detail: 0,
            },
        ],
    )
}

fn outputs(second_connected: bool) -> Vec<Output> {
    vec![
        Output {
            id: "Device:0".into(),
            name: "USB audio".into(),
            kind: Kind::Usb,
            alsa_device: "hw:CARD=Device,DEV=0".into(),
            connected: None,
            eld: None,
        },
        Output {
            id: "vc4hdmi0:0".into(),
            name: "HDMI 1".into(),
            kind: Kind::Hdmi,
            alsa_device: "hw:CARD=vc4hdmi0,DEV=0".into(),
            connected: Some(true),
            eld: Some(eld()),
        },
        Output {
            id: "vc4hdmi1:0".into(),
            name: "HDMI 2".into(),
            kind: Kind::Hdmi,
            alsa_device: "hw:CARD=vc4hdmi1,DEV=0".into(),
            connected: Some(second_connected),
            eld: None,
        },
    ]
}

fn app_with(dir: &std::path::Path, fake: Arc<FakeOutputs>) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.env.audio = AudioControl::new(fake);
    a.playback = tv_app::playback::Playback::with_fake();
    a.persist_to(dir);
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a
}

fn focus(a: &mut App, row: Row) {
    a.go_to_settings_row(Pref::Audio(row));
}

fn actions(a: &App) -> Vec<String> {
    a.playback
        .fake
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .actions
        .clone()
}

#[test]
fn keys_change_volume_in_five_percent_steps_and_save_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app_with(dir.path(), Arc::new(FakeOutputs::new(outputs(true))));
    focus(&mut a, Row::Volume);
    a.press(Key::Left);
    a.press(Key::Left);
    assert_eq!(a.env.audio.settings.volume, 90);
    a.press(Key::Right);
    assert_eq!(a.env.audio.settings.volume, 95);
    assert!(actions(&a).contains(&"volume 95".to_string()));
    let (saved, notice) = AudioSettings::load(dir.path());
    assert_eq!(saved.volume, 95);
    assert_eq!(notice, None);
}

#[test]
fn mute_and_delay_apply_to_the_player_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app_with(dir.path(), Arc::new(FakeOutputs::new(outputs(true))));
    focus(&mut a, Row::Mute);
    a.press(Key::Select);
    assert!(a.env.audio.settings.mute);
    assert!(actions(&a).contains(&"muted true".to_string()));
    focus(&mut a, Row::Delay);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Left);
    assert_eq!(a.env.audio.settings.delay_ms, 50);
    assert!(actions(&a).contains(&"audio_delay 50".to_string()));
    assert_eq!(AudioSettings::load(dir.path()).0.delay_ms, 50);
}

#[test]
fn choosing_an_output_and_channels_reaches_the_player_and_the_badge_note_in_the_same_frame() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app_with(dir.path(), Arc::new(FakeOutputs::new(outputs(true))));
    focus(&mut a, Row::Output);
    a.press(Key::Select);
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    assert_eq!(a.env.audio.settings.output, "vc4hdmi0:0");
    assert_eq!(a.env.audio.max_channels(), 6);
    assert!(
        actions(&a).contains(&"audio_output Some(\"hw:CARD=vc4hdmi0,DEV=0\") 6".to_string()),
        "{:?}",
        actions(&a)
    );
    focus(&mut a, Row::Channels);
    a.press(Key::Right);
    assert_eq!(a.env.audio.max_channels(), 2);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let _ = a.paint(&mut st, 1920.0, 1080.0);
    assert_eq!(st.audio_output.0, 2);
    a.press(Key::Right);
    let _ = a.paint(&mut st, 1920.0, 1080.0);
    assert_eq!(st.audio_output.0, 6);
}

#[test]
fn unplugging_the_chosen_output_falls_back_with_a_message_and_returns() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(FakeOutputs::new(outputs(true)));
    let mut a = app_with(dir.path(), fake.clone());
    a.env.audio.settings.output = "vc4hdmi1:0".into();
    a.audio_changed();
    assert_eq!(
        a.env.audio.resolved.output.as_ref().unwrap().id,
        "vc4hdmi1:0"
    );
    fake.set(outputs(false));
    a.settle(2.5);
    assert_eq!(
        a.env.audio.resolved.output.as_ref().unwrap().id,
        "vc4hdmi0:0"
    );
    assert!(
        a.toast_text().unwrap().contains("HDMI 2 not connected"),
        "{:?}",
        a.toast_text()
    );
    assert_eq!(AudioSettings::load(dir.path()).0.output, "vc4hdmi1:0");
    fake.set(outputs(true));
    a.settle(2.5);
    assert_eq!(
        a.env.audio.resolved.output.as_ref().unwrap().id,
        "vc4hdmi1:0"
    );
}

#[test]
fn phone_volume_and_mute_are_saved_like_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app_with(dir.path(), Arc::new(FakeOutputs::new(outputs(true))));
    let service = Arc::new(Service::new(os_rng(), None));
    a.attach_remote(RemoteLink {
        service: service.clone(),
        url: "http://x".into(),
    });
    let r = service.handle(&Request {
        method: "POST".into(),
        path: "/api/pair".into(),
        bearer: None,
        body: format!(r#"{{"code":"{}"}}"#, service.code()).into_bytes(),
    });
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    let token = v["token"].as_str().unwrap().to_string();
    for body in [r#"{"cmd":"volume","delta":-30}"#, r#"{"cmd":"mute"}"#] {
        service.handle(&Request {
            method: "POST".into(),
            path: "/api/command".into(),
            bearer: Some(token.clone()),
            body: body.as_bytes().to_vec(),
        });
    }
    a.pump_remote();
    assert_eq!(a.env.audio.settings.volume, 70);
    assert!(a.env.audio.settings.mute);
    assert_eq!(a.remote_status().volume, 70);
    let saved = AudioSettings::load(dir.path()).0;
    assert_eq!((saved.volume, saved.mute), (70, true));
}

#[test]
fn a_phone_volume_change_shows_in_the_settings_row_on_the_next_frame() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = app_with(dir.path(), Arc::new(FakeOutputs::new(outputs(true))));
    let service = Arc::new(Service::new(os_rng(), None));
    a.attach_remote(RemoteLink {
        service: service.clone(),
        url: "http://x".into(),
    });
    let r = service.handle(&Request {
        method: "POST".into(),
        path: "/api/pair".into(),
        bearer: None,
        body: format!(r#"{{"code":"{}"}}"#, service.code()).into_bytes(),
    });
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
    let token = v["token"].as_str().unwrap().to_string();
    focus(&mut a, Row::Volume);
    service.handle(&Request {
        method: "POST".into(),
        path: "/api/command".into(),
        bearer: Some(token),
        body: br#"{"cmd":"volume","delta":-45}"#.to_vec(),
    });
    a.pump_remote();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..20 {
        a.settle(0.3);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(&mut st, 1920.0, 1080.0);
    }
    let p = a.paint(&mut st, 1920.0, 1080.0);
    let boxes = st.r.measured_text_boxes(&p);
    assert!(boxes.iter().any(|b| b.0 == "55 %"), "{boxes:?}");
}

#[test]
#[cfg_attr(windows, ignore = "over 60 s on Windows, issue 3346")]
fn the_audio_rows_fit_at_every_size_and_stills_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let shots = std::path::Path::new("../../target/shots");
    std::fs::create_dir_all(shots).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut sizes = SIZES.to_vec();
    sizes.push((1278.0, 1390.0));
    sizes.push((390.0, 844.0));
    let mut failures = Vec::new();
    for (w, h) in sizes {
        let mut a = app_with(dir.path(), Arc::new(FakeOutputs::new(outputs(false))));
        a.env.audio.settings.output = "vc4hdmi1:0".into();
        a.env.audio.refresh();
        for row in [Row::Output, Row::Receiver, Row::Passthrough] {
            focus(&mut a, if row == Row::Output { row } else { Row::Delay });
            for _ in 0..24 {
                a.settle(0.3);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let boxes: Vec<_> = match boxes
                .iter()
                .filter(|b| b.0 == "Sound")
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .cloned()
            {
                Some(t) => boxes
                    .into_iter()
                    .filter(|b| b.0 == "Sound" || b.2 >= t.2 + t.4 || b.2 + b.4 <= t.2)
                    .collect(),
                None => boxes,
            };
            let cut = st.r.truncated_texts(&p);
            let own: Vec<_> = cut
                .iter()
                .filter(|t| {
                    t.contains("Receiver")
                        || t.contains("HDMI")
                        || t.contains("Audio")
                        || t.contains("Passthrough")
                })
                .collect();
            if !own.is_empty() {
                failures.push(format!("{w}x{h} {row:?}: truncated {own:?}"));
            }
            for v in violations(&boxes, w, h, 0.0) {
                failures.push(format!("{w}x{h} {row:?}: {v}"));
            }
            if row == Row::Output && !boxes.iter().any(|b| b.0 == "Audio output") {
                failures.push(format!("{w}x{h}: row Audio output not drawn when focused"));
            }
            if row == Row::Receiver {
                if !boxes.iter().any(|b| b.0 == "Receiver") {
                    failures.push(format!("{w}x{h}: row Receiver not drawn"));
                }
                if !boxes.iter().any(|b| b.0.starts_with("Receiver accepts")) {
                    failures.push(format!("{w}x{h}: receiver line not drawn"));
                }
                st.r.render(&p).unwrap();
                let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                let path = shots.join(format!("audio_{w}x{h}.png"));
                glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
