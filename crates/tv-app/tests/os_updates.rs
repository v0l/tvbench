use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::os_updates::OsUpdates;
use tv_app::scenes::{SIZES, violations};
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use tvbench_apt_helper::request::Request;
use tvbench_apt_helper::status::{Installed, Package, State, Status};

struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("req")).unwrap();
        std::fs::create_dir_all(dir.path().join("status")).unwrap();
        Rig { dir }
    }

    fn updates(&self) -> OsUpdates {
        let mut u = OsUpdates::at(
            &self.dir.path().join("req"),
            &self.dir.path().join("status"),
        );
        u.set_clock(Box::new(|| 1_700_003_600));
        u
    }

    fn write(&self, s: &Status) {
        s.write(&self.dir.path().join("status")).unwrap();
    }

    fn request(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.path().join("req/request")).ok()
    }

    fn app(&self, s: &Status) -> App {
        self.write(s);
        let mut a = App::stress();
        a.wait_loaded();
        a.env.os_updates = self.updates();
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.settle(0.4);
        a
    }
}

fn pkg(name: &str, from: &str, to: &str) -> Package {
    Package {
        name: name.into(),
        from: from.into(),
        to: to.into(),
    }
}

fn checked() -> Status {
    Status {
        seq: 1,
        state: State::Done,
        action: "check".into(),
        updated: 1_700_000_000,
        last_check: Some(1_700_000_000),
        upgradable: vec![
            pkg("libc6", "2.41-12", "2.41-12+deb13u1"),
            pkg("openssh-server", "1:10.0p1-7", "1:10.0p1-7+deb13u4"),
        ],
        exit_code: Some(0),
        ..Status::default()
    }
}

fn press_row(a: &mut App, pref: Pref) {
    a.go_to_settings_row(pref);
    a.press(Key::Select);
    a.settle(0.1);
}

#[test]
fn the_rows_are_absent_when_there_is_no_helper_directory() {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    for p in [
        Pref::OsCheck,
        Pref::OsInstall,
        Pref::OsSecurity,
        Pref::OsResult,
    ] {
        assert_eq!(a.settings_row_of(p), None);
    }
}

#[test]
fn restart_row_only_shows_when_a_restart_is_needed() {
    let rig = Rig::new();
    let mut a = rig.app(&checked());
    assert!(a.settings_row_of(Pref::OsCheck).is_some());
    assert_eq!(a.settings_row_of(Pref::OsRestart), None);
    let mut s = checked();
    s.seq = 2;
    s.reboot_required = true;
    rig.write(&s);
    a.env.os_updates.refresh();
    a.settle(0.2);
    assert!(a.settings_row_of(Pref::OsRestart).is_some());
}

#[test]
fn check_writes_exactly_the_check_line() {
    let rig = Rig::new();
    let mut a = rig.app(&Status::default());
    press_row(&mut a, Pref::OsCheck);
    assert_eq!(rig.request().as_deref(), Some("check\n"));
}

#[test]
fn install_needs_a_confirmation_and_lists_the_versions() {
    let rig = Rig::new();
    let mut a = rig.app(&checked());
    press_row(&mut a, Pref::OsInstall);
    assert_eq!(rig.request(), None);
    assert!(a.env.os_updates.confirming());
    assert!(
        a.env
            .os_updates
            .install_hint()
            .contains("openssh-server 1:10.0p1-7 to 1:10.0p1-7+deb13u4")
    );
    a.press(Key::Select);
    assert_eq!(rig.request().as_deref(), Some("upgrade\n"));
    assert!(a.env.os_updates.busy());
}

#[test]
fn install_with_nothing_upgradable_sends_nothing() {
    let rig = Rig::new();
    let mut a = rig.app(&Status::default());
    press_row(&mut a, Pref::OsInstall);
    assert_eq!(rig.request(), None);
    assert!(!a.env.os_updates.confirming());
}

#[test]
fn moving_to_check_cancels_a_pending_confirmation() {
    let rig = Rig::new();
    let mut a = rig.app(&checked());
    press_row(&mut a, Pref::OsInstall);
    assert!(a.env.os_updates.confirming());
    press_row(&mut a, Pref::OsCheck);
    assert!(!a.env.os_updates.confirming());
    assert_eq!(rig.request().as_deref(), Some("check\n"));
}

#[test]
fn restart_sends_reboot_only_when_required() {
    let rig = Rig::new();
    let mut u = rig.updates();
    assert!(u.restart().is_err());
    assert_eq!(rig.request(), None);
    let mut s = checked();
    s.reboot_required = true;
    rig.write(&s);
    u.refresh();
    u.restart().unwrap();
    assert_eq!(rig.request().as_deref(), Some("reboot\n"));
}

#[test]
fn security_switch_is_off_by_default_and_sends_on_then_off() {
    let rig = Rig::new();
    let mut a = rig.app(&checked());
    assert_eq!(a.env.os_updates.security_value(), "Off");
    press_row(&mut a, Pref::OsSecurity);
    assert_eq!(rig.request().as_deref(), Some("security-on\n"));
    std::fs::remove_file(rig.dir.path().join("req/request")).unwrap();
    let mut s = checked();
    s.seq = 2;
    s.security_auto = true;
    rig.write(&s);
    a.env.os_updates.refresh();
    assert_eq!(a.env.os_updates.security_value(), "On");
    press_row(&mut a, Pref::OsSecurity);
    assert_eq!(rig.request().as_deref(), Some("security-off\n"));
}

#[test]
fn a_second_request_waits_until_the_helper_answers() {
    let rig = Rig::new();
    let mut u = rig.updates();
    u.send(Request::Check).unwrap();
    assert!(u.send(Request::Check).is_err());
    let mut s = checked();
    s.seq = 1;
    rig.write(&s);
    u.refresh();
    assert!(!u.busy());
    u.send(Request::Check).unwrap();
}

#[test]
fn a_running_status_blocks_requests_until_it_is_stale() {
    let rig = Rig::new();
    let mut s = checked();
    s.state = State::Running;
    s.updated = 1_700_003_500;
    rig.write(&s);
    let mut u = rig.updates();
    assert!(u.busy());
    assert!(u.check().is_err());
    s.updated = 1_600_000_000;
    rig.write(&s);
    u.refresh();
    assert!(!u.busy());
}

#[test]
fn texts_follow_the_status_file() {
    let rig = Rig::new();
    let mut u = rig.updates();
    assert_eq!(u.check_value(), "Check now");
    assert_eq!(u.result_value(), "No result yet");
    rig.write(&checked());
    u.refresh();
    assert_eq!(u.check_value(), "2 to install");
    assert!(u.check_hint().contains("1 hour ago"), "{}", u.check_hint());
    assert_eq!(u.install_value(), "Install 2");
    let mut f = checked();
    f.seq = 2;
    f.state = State::Failed;
    f.action = "upgrade".into();
    f.exit_code = Some(100);
    f.error = "The box could not reach the update servers".into();
    rig.write(&f);
    u.refresh();
    assert_eq!(u.result_value(), "Failed, code 100");
    assert!(u.result_hint().contains("could not reach"));
    let mut d = checked();
    d.seq = 3;
    d.action = "upgrade".into();
    d.before = vec![Installed {
        name: "libc6".into(),
        version: "1".into(),
    }];
    rig.write(&d);
    u.refresh();
    assert_eq!(u.result_value(), "Done");
    assert!(u.result_hint().contains("Installed 1 package."));
}

#[test]
fn the_check_row_fits_at_every_size() {
    update_row_fits_at_every_size(Pref::OsCheck);
}

#[test]
fn the_install_row_fits_at_every_size_and_stills_are_written() {
    update_row_fits_at_every_size(Pref::OsInstall);
}

#[test]
fn the_security_row_fits_at_every_size() {
    update_row_fits_at_every_size(Pref::OsSecurity);
}

#[test]
fn the_last_result_row_fits_at_every_size() {
    update_row_fits_at_every_size(Pref::OsResult);
}

fn update_row_fits_at_every_size(row: Pref) {
    let rig = Rig::new();
    let shots = std::path::Path::new("../../target/shots");
    std::fs::create_dir_all(shots).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut sizes = SIZES.to_vec();
    sizes.push((1278.0, 1390.0));
    sizes.push((390.0, 844.0));
    let mut long = checked();
    long.reboot_required = true;
    long.state = State::Failed;
    long.exit_code = Some(100);
    long.error =
        "The box could not reach the update servers. Check the network and try again".into();
    long.upgradable = (0..12)
        .map(|i| {
            pkg(
                &format!("library-with-a-long-name-{i}"),
                "1:2024.1.2-1~bpo13+1",
                "1:2024.1.3-1~bpo13+1",
            )
        })
        .collect();
    let mut failures = Vec::new();
    for (w, h) in sizes {
        for (tag, status) in [("plain", checked()), ("long", long.clone())] {
            let mut a = rig.app(&status);
            a.go_to_settings_row(row);
            if row == Pref::OsInstall {
                a.press(Key::Select);
            }
            for _ in 0..24 {
                a.settle(0.3);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            let p = a.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            let boxes: Vec<_> = boxes
                .into_iter()
                .filter(|b| b.0 != "System and updates")
                .collect();
            for v in violations(&boxes, w, h, 0.0) {
                failures.push(format!("{w}x{h} {tag} {row:?}: {v}"));
            }
            let cut = st.r.truncated_texts(&p);
            for t in cut.iter().filter(|t| {
                (t.contains("update") || t.contains("Update")) && t.chars().count() < 30
            }) {
                if row != Pref::OsInstall && row != Pref::OsResult {
                    failures.push(format!("{w}x{h} {tag} {row:?}: truncated {t:?}"));
                }
            }
            let label = match row {
                Pref::OsCheck => "Check for updates",
                Pref::OsInstall => "Install updates",
                Pref::OsSecurity => "Install security updates automatically",
                _ => "Last update result",
            };
            if !boxes.iter().any(|b| b.0 == label) {
                failures.push(format!("{w}x{h} {tag} {row:?}: label {label} not drawn"));
            }
            if tag == "long" && row == Pref::OsInstall {
                st.r.render(&p).unwrap();
                let (fw, fh, rgba) = st.r.read_rgba().unwrap();
                let path = shots.join(format!("os_updates_{w}x{h}.png"));
                glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
