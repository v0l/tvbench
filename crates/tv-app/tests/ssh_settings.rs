use std::path::Path;
use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Button, Event, Point};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::scenes::{SIZES, violations};
use tv_app::stage::Stage;
use tv_app::view_about::Page;
use tv_app::view_settings::Pref;
use tv_core::ssh_switch::{SshSwitch, fingerprint};
use tv_remote::{Command, RemoteKey};

const PUB: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIO4yaWNVnzHBTJPsteGoXe3lL7/kdaTqEQc0SEWWb1/O t";

fn rig(dir: &Path) -> App {
    std::fs::create_dir_all(dir.join("ssh")).unwrap();
    std::fs::write(dir.join("ssh/dropbear_ed25519_host_key.pub"), PUB).unwrap();
    std::fs::write(dir.join("ssh/authorized_keys.count"), "2\n").unwrap();
    let mut a = App::stress();
    a.env.ssh = Some(SshSwitch::new(dir.join("ssh"), dir.join("tvbench.env")));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a.go_to_settings_row(Pref::Ssh);
    a
}

fn flag(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join("ssh/enabled")).ok()
}

#[test]
fn select_on_the_row_switches_ssh_off_and_on() {
    let d = tempfile::tempdir().unwrap();
    let mut a = rig(d.path());
    a.press(Key::Select);
    a.settle(0.5);
    assert_eq!(flag(d.path()).as_deref(), Some("off\n"));
    a.press(Key::Select);
    a.settle(0.5);
    assert_eq!(flag(d.path()).as_deref(), Some("on\n"));
}

#[test]
fn nothing_the_phone_remote_sends_changes_ssh() {
    let d = tempfile::tempdir().unwrap();
    let mut a = rig(d.path());
    let keys = [
        RemoteKey::Select,
        RemoteKey::Left,
        RemoteKey::Right,
        RemoteKey::Select,
    ];
    for key in keys {
        a.remote_command(Command::Key { key });
        a.settle(0.5);
        assert_eq!(flag(d.path()), None, "after {key:?}");
    }
    a.press(Key::Select);
    a.settle(0.5);
    assert_eq!(
        flag(d.path()).as_deref(),
        Some("off\n"),
        "the TV remote still works"
    );
}

#[test]
fn the_boot_env_keeps_it_off() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("tvbench.env"), "TVBENCH_SSH=off\n").unwrap();
    let mut a = rig(d.path());
    a.press(Key::Select);
    a.settle(0.5);
    assert_eq!(flag(d.path()), None);
}

fn paint(a: &mut App, st: &mut Stage, w: f32, h: f32) -> glass_bench_render::Painter {
    for _ in 0..24 {
        a.settle(0.3);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
    }
    st.begin_frame(1.0 / 60.0);
    a.paint(st, w, h)
}

#[test]
fn a_pointer_click_on_the_switch_row_toggles_it() {
    let d = tempfile::tempdir().unwrap();
    let mut a = rig(d.path());
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let p = paint(&mut a, &mut st, 1280.0, 720.0);
    let row =
        st.r.measured_text_boxes(&p)
            .into_iter()
            .find(|b| b.0 == "SSH")
            .unwrap();
    let at = Point {
        x: row.1 + row.3 * 0.5,
        y: row.2 + row.4 * 0.5,
    };
    a.input(Event::PointerMoved(at));
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
    paint(&mut a, &mut st, 1280.0, 720.0);
    assert_eq!(flag(d.path()).as_deref(), Some("off\n"));
}

#[test]
fn the_row_and_the_connection_page_fit_at_every_size() {
    let d = tempfile::tempdir().unwrap();
    let shots = std::env::var("TVBENCH_SSH_SHOTS").ok();
    let print = fingerprint(PUB).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut sizes = SIZES.to_vec();
    sizes.push((1278.0, 1390.0));
    let mut failures = Vec::new();
    for (w, h) in sizes {
        for page in ["row", "page"] {
            let mut a = rig(d.path());
            if page == "page" {
                a.open_about(Page::Ssh);
            }
            let p = paint(&mut a, &mut st, w, h);
            let mut boxes = st.r.measured_text_boxes(&p);
            if let Some(t) = boxes
                .iter()
                .filter(|b| b.0 == "System and updates")
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .cloned()
            {
                boxes.retain(|b| b.0 == t.0 || b.2 >= t.2 + t.4 || b.2 + b.4 <= t.2);
            }
            failures.extend(
                violations(&boxes, w, h, h)
                    .into_iter()
                    .map(|v| format!("{page} {w}x{h}: {v}")),
            );
            failures.extend(
                st.r.truncated_texts(&p)
                    .into_iter()
                    .filter(|t| t.contains("SSH") || t.contains("SHA256") || t.contains("your key"))
                    .map(|t| format!("{page} {w}x{h}: truncated {t:?}")),
            );
            let text: String = boxes.into_iter().map(|b| b.0).collect();
            let squeeze = |s: &str| s.replace(char::is_whitespace, "");
            let want = if page == "page" {
                print.as_str()
            } else {
                "SSH"
            };
            if !squeeze(&text).contains(want) {
                failures.push(format!("{page} {w}x{h}: {want} is not on screen"));
            }
            if let Some(dir) = &shots {
                st.r.render(&p).unwrap();
                let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                glass_bench_render::image_out::write_png(
                    &Path::new(dir).join(format!("{page}_{w}x{h}.png")),
                    fw,
                    fh,
                    &rgba,
                )
                .unwrap();
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
