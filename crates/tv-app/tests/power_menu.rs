use std::path::PathBuf;
use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::scenes::{SIZES, rect_violations, violations};
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use tv_core::power_request::REQUEST_FILE;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvbench-power-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rig(name: &str) -> (App, PathBuf) {
    let d = dir(name);
    let mut a = App::stress();
    a.wait_loaded();
    a.open_power_menu_at(d.clone());
    a.settle(0.3);
    (a, d)
}

fn request(d: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(d.join(REQUEST_FILE)).ok()
}

fn paint_frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        a.settle(0.05);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
}

#[test]
fn power_stills_for_review() {
    let Ok(dir) = std::env::var("TVBENCH_POWER_SHOTS") else {
        return;
    };
    let shots: [(&str, Vec<Key>); 3] = [
        ("menu", vec![]),
        ("confirm", vec![Key::Select]),
        ("shutting", vec![Key::Select, Key::Right, Key::Select]),
    ];
    for (name, keys) in shots {
        for (w, h) in [(1280.0, 720.0), (390.0, 844.0), (1278.0, 1390.0)] {
            let (mut a, _) = rig(name);
            for k in &keys {
                a.press(*k);
            }
            let mut st = stage();
            for _ in 0..(if name == "shutting" { 4 } else { 20 }) {
                a.settle(0.05);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            st.begin_frame(1.0 / 60.0);
            let p = a.paint(&mut st, w, h);
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            glass_bench_render::image_out::write_png(
                &std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png")),
                fw,
                fh,
                &rgba,
            )
            .unwrap();
        }
    }
}

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn rows(a: &App) -> Vec<String> {
    a.panel_rows().into_iter().map(|r| r.title).collect()
}

#[test]
fn the_menu_lists_the_five_actions() {
    let (a, d) = rig("list");
    assert_eq!(
        rows(&a),
        ["Turn off", "Restart", "TV standby", "TV on", "Restart app"]
    );
    assert_eq!(request(&d), None);
}

#[test]
fn turn_off_asks_first_and_the_default_is_cancel() {
    let (mut a, d) = rig("confirm");
    a.press(Key::Select);
    assert_eq!(rows(&a), ["Cancel", "Turn off"]);
    assert_eq!(a.panel_selected(), 0);
    a.press(Key::Select);
    assert_eq!(rows(&a)[0], "Turn off");
    assert_eq!(request(&d), None);
    assert!(a.panel_open());
}

#[test]
fn back_cancels_the_confirmation_then_closes_the_menu() {
    let (mut a, d) = rig("back");
    a.press(Key::Select);
    a.press(Key::Right);
    a.press(Key::Back);
    assert_eq!(rows(&a).len(), 5);
    assert_eq!(request(&d), None);
    a.press(Key::Back);
    assert!(!a.panel_open());
    assert_eq!(request(&d), None);
}

#[test]
fn a_confirmed_turn_off_shows_the_message_then_writes_one_request() {
    let (mut a, d) = rig("off");
    let mut st = stage();
    a.press(Key::Select);
    a.press(Key::Right);
    a.press(Key::Select);
    assert_eq!(rows(&a), ["Shutting down"]);
    assert_eq!(
        request(&d),
        None,
        "nothing is written before the message is on screen"
    );
    for _ in 0..5 {
        a.press(Key::Select);
    }
    assert_eq!(request(&d), None);
    paint_frames(&mut a, &mut st, 1280.0, 720.0, 4);
    assert_eq!(request(&d), None, "the message stays up for a moment first");
    paint_frames(&mut a, &mut st, 1280.0, 720.0, 24);
    assert_eq!(request(&d).as_deref(), Some("poweroff\n"));
    std::fs::remove_file(d.join(REQUEST_FILE)).unwrap();
    for _ in 0..5 {
        a.press(Key::Select);
    }
    paint_frames(&mut a, &mut st, 1280.0, 720.0, 30);
    assert_eq!(request(&d), None, "key repeat must not write it again");
}

#[test]
fn a_confirmed_restart_writes_reboot() {
    let (mut a, d) = rig("reboot");
    let mut st = stage();
    a.press(Key::Down);
    a.press(Key::Select);
    a.press(Key::Right);
    a.press(Key::Select);
    assert_eq!(rows(&a), ["Restarting"]);
    paint_frames(&mut a, &mut st, 1280.0, 720.0, 40);
    assert_eq!(request(&d).as_deref(), Some("reboot\n"));
}

#[test]
fn tv_standby_and_tv_on_need_no_confirmation() {
    for (downs, word) in [(2, "tv-standby\n"), (3, "tv-on\n")] {
        let (mut a, d) = rig(word.trim());
        for _ in 0..downs {
            a.press(Key::Down);
        }
        a.press(Key::Select);
        assert_eq!(request(&d).as_deref(), Some(word));
        assert!(!a.panel_open());
    }
}

#[test]
fn restart_app_shows_a_message_then_writes_restart_launcher() {
    let (mut a, d) = rig("launcher");
    let mut st = stage();
    for _ in 0..4 {
        a.press(Key::Down);
    }
    a.press(Key::Select);
    assert_eq!(rows(&a), ["Restarting the app"]);
    paint_frames(&mut a, &mut st, 1280.0, 720.0, 40);
    assert_eq!(request(&d).as_deref(), Some("restart-launcher\n"));
}

#[test]
fn a_box_without_the_helper_says_so_instead_of_staying_on_the_message() {
    let (mut a, d) = rig("stuck");
    let mut st = stage();
    a.press(Key::Select);
    a.press(Key::Right);
    a.press(Key::Select);
    paint_frames(&mut a, &mut st, 1280.0, 720.0, 30);
    assert!(request(&d).is_some());
    a.settle(25.0);
    assert!(rows(&a).len() == 5, "{:?}", rows(&a));
}

#[test]
fn an_unwritable_directory_is_reported_on_the_menu() {
    let (mut a, d) = rig("unwritable");
    std::fs::remove_dir_all(&d).unwrap();
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    assert!(a.panel_open());
    assert_eq!(rows(&a).len(), 5);
}

#[test]
fn the_settings_row_opens_the_same_menu() {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a.go_to_settings_row(Pref::PowerMenu);
    a.press(Key::Select);
    a.settle(0.2);
    assert!(a.panel_open());
    assert_eq!(rows(&a)[0], "Turn off");
}

#[test]
fn the_phone_power_command_only_opens_the_menu() {
    let mut a = App::stress();
    a.wait_loaded();
    a.remote_command(tv_remote::Command::Power);
    a.settle(0.2);
    assert!(a.panel_open());
    assert_eq!(rows(&a)[0], "Turn off");
}

#[test]
fn a_long_press_of_the_power_key_opens_the_menu_from_anywhere() {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    tv_app::view_power::ask_for_menu();
    a.settle(0.2);
    assert!(a.panel_open());
    assert_eq!(rows(&a)[0], "Turn off");
}

#[test]
fn the_power_menu_and_its_messages_fit_at_every_size() {
    let mut st = stage();
    let mut sizes = SIZES.to_vec();
    sizes.push((390.0, 844.0));
    sizes.push((1278.0, 1390.0));
    let mut bad = Vec::new();
    for (w, h) in sizes {
        for step in 0..4 {
            let (mut a, _) = rig(&format!("fit{step}"));
            match step {
                1 => a.press(Key::Select),
                2 => {
                    a.press(Key::Select);
                    a.press(Key::Right);
                    a.press(Key::Select);
                }
                3 => {
                    for _ in 0..4 {
                        a.press(Key::Down);
                    }
                }
                _ => {}
            }
            for _ in 0..6 {
                a.settle(0.1);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            assert!(!boxes.is_empty(), "{w}x{h} step {step} drew no text");
            for v in violations(&boxes, w, h, h) {
                bad.push(format!("{w}x{h} step {step}: {v}"));
            }
            let rects: Vec<_> = p.panel_rects().into_iter().filter(|r| r.w > 14.0).collect();
            for v in rect_violations(&boxes, &rects, w, h, h) {
                bad.push(format!("{w}x{h} step {step}: {v}"));
            }
            let cut = st.r.truncated_texts(&p);
            for t in cut {
                bad.push(format!("{w}x{h} step {step}: truncated {t:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
