use std::sync::Arc;
#[cfg(feature = "os")]
use std::time::Duration;

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::setup_boot;
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};
use tv_core::setup::{Network, Screen, store};

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-appsetup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn wait(app: &mut App, what: &str, f: impl Fn(&App) -> bool) {
    tv_wait::until(what, || {
        let done = f(app);
        if !done {
            app.step(1.0 / 60.0);
        }
        done
    });
}

fn app_with(net: Arc<dyn Network>, jelly: FakeBackend, dir: &std::path::Path) -> App {
    let conns = fake_connectors(
        Arc::new(jelly),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(net, conns.clone(), dir.to_path_buf());
    let factory = setup_boot::factory(fake_specs(), conns, dir.to_path_buf());
    let mut app = App::new();
    tv_app::config::override_config_dir_on_this_thread(Some(dir.to_path_buf()));
    app.begin_setup(runner, factory);
    app
}

fn found_jelly() -> FakeBackend {
    FakeBackend::new().with_found(vec![fake_found("Living room", "http://192.168.1.20:8096")])
}

fn on_grid(a: &App) -> bool {
    matches!(a.setup_screen(), Some(Screen::Sources))
}

fn detected(a: &App) -> usize {
    a.setup_editor().map(|e| e.detected().len()).unwrap_or(0)
}

#[test]
fn a_detected_server_connects_by_quick_connect_and_a_later_boot_skips_setup() {
    let dir = temp("detected");
    let mut app = app_with(Arc::new(FakeNetwork::wired()), found_jelly(), &dir);
    wait(&mut app, "detected row", |a| on_grid(a) && detected(a) == 1);
    assert_eq!(app.setup_selected(), Some(1));
    app.press(Key::Left);
    app.press(Key::Select);
    wait(&mut app, "add another", |a| {
        matches!(a.setup_screen(), Some(Screen::AddAnother { .. }))
    });
    app.press(Key::Down);
    app.press(Key::Select);
    wait(&mut app, "home", |a| !a.in_setup());
    assert_eq!(app.screen_name(), "home");
    assert!(store::is_configured(&dir));
    let toml = tv_core::store::export_toml(&dir, false).unwrap();
    assert!(toml.contains("fakejelly") && toml.contains("192.168.1.20"));
    assert!(!toml.contains("token-1"));
    let creds = tv_core::store::export_toml(&dir, true).unwrap();
    assert!(creds.contains("token-1"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn skip_for_now_lands_on_home_with_no_sources_and_setup_does_not_return() {
    let dir = temp("skip");
    let mut app = app_with(Arc::new(FakeNetwork::wired()), FakeBackend::new(), &dir);
    wait(&mut app, "grid", on_grid);
    for _ in 0..8 {
        app.press(Key::Right);
    }
    app.press(Key::Select);
    wait(&mut app, "home", |a| !a.in_setup());
    assert_eq!(app.screen_name(), "home");
    assert!(!dir.join("providers.toml").exists());
    wait(&mut app, "marker", |_| {
        tv_core::store::config_store(&dir).unwrap().setup_done()
    });
    assert!(store::is_configured(&dir));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_grid_is_usable_while_detection_is_still_running() {
    let dir = temp("slow");
    let jelly = FakeBackend {
        delay_ms: 600,
        ..found_jelly()
    };
    let mut app = app_with(Arc::new(FakeNetwork::wired()), jelly, &dir);
    wait(&mut app, "grid", on_grid);
    assert_eq!(detected(&app), 0);
    app.press(Key::Right);
    let before = app.setup_selected();
    wait(&mut app, "late result", |a| detected(a) == 1);
    assert_eq!(
        app.setup_selected(),
        before.map(|b| b + 1),
        "the focus follows its card, not its index"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "os")]
fn answer_one_join(run: std::path::PathBuf) -> std::thread::JoinHandle<(String, String)> {
    use tv_core::netctl::{Event, REPLY_FILE, REQUEST_FILE, Reply, SECRET_FILE, parse_request};
    std::thread::spawn(move || {
        let request = run.join(REQUEST_FILE);
        tv_wait::until("the join request", || request.exists());
        let line = std::fs::read_to_string(&request).unwrap();
        let secret = std::fs::read_to_string(run.join(SECRET_FILE)).unwrap();
        std::fs::remove_file(&request).unwrap();
        let (id, _) = parse_request(line.as_bytes()).unwrap();
        let reply = Reply::new(id, Event::Done, "Connected to Hollow Oak");
        std::fs::write(run.join("reply.tmp"), reply.to_text()).unwrap();
        std::fs::rename(run.join("reply.tmp"), run.join(REPLY_FILE)).unwrap();
        let verb = line.trim_end().split_once(' ').unwrap().1.to_string();
        (verb, secret)
    })
}

#[cfg(feature = "os")]
#[test]
fn the_wizard_joins_through_the_root_helper_and_never_changes_the_network_itself() {
    use std::os::unix::fs::PermissionsExt;
    use tv_core::setup::machine::Reply;
    use tv_core::setup::{Action, Effect, Event};

    let dir = temp("join");
    let (bin, run) = (dir.join("bin"), dir.join("run"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&run).unwrap();
    let calls = dir.join("nmcli.log");
    let nmcli = bin.join("nmcli");
    std::fs::write(
        &nmcli,
        format!("#!/bin/sh\necho \"$*\" >> '{}'\n", calls.display()),
    )
    .unwrap();
    std::fs::set_permissions(&nmcli, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("PATH", path);
        std::env::set_var("TVBENCH_NET_DIR", &run);
        std::env::remove_var("TVBENCH_SETUP_NETWORK");
    }
    tv_app::config::override_config_dir_on_this_thread(Some(dir.join("cfg")));

    let helper = answer_one_join(run);
    let (runner, _) = setup_boot::production_parts();
    runner.run(vec![Effect {
        id: 7,
        action: Action::ConnectWifi {
            ssid: "Hollow Oak".into(),
            password: Some("hunter2 x".into()),
        },
    }]);
    let mut joined = None;
    tv_wait::until("the join result", || {
        for e in runner.poll() {
            if let Event::Reply {
                id: 7,
                reply: Reply::WifiConnected(r),
            } = e
            {
                joined = Some(r);
            }
        }
        joined.is_some()
    });
    let spawned = std::fs::read_to_string(&calls).unwrap_or_default();
    assert_eq!(spawned, "", "the launcher ran nmcli to join");
    assert_eq!(joined, Some(Ok(())));
    let (request, secret) = helper.join().unwrap();
    assert_eq!(request, "wifi-connect Hollow Oak");
    assert_eq!(secret, "hunter2 x\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "os")]
#[test]
fn a_cable_that_arrives_late_still_reaches_the_grid() {
    struct DirNet(std::path::PathBuf, FakeNetwork);
    impl Network for DirNet {
        fn has_ethernet(&self) -> bool {
            tv_app::setup_net::carrier_on(&self.0)
        }
        fn scan(&self) -> Result<Vec<tv_core::setup::WifiNetwork>, String> {
            self.1.scan()
        }
        fn connect(&self, ssid: &str, password: Option<&str>) -> Result<(), String> {
            self.1.connect(ssid, password)
        }
    }
    let dir = temp("carrier");
    let sys = dir.join("sys_class_net");
    std::fs::create_dir_all(sys.join("end0")).unwrap();
    std::fs::write(sys.join("end0/carrier"), "0\n").unwrap();
    let net = Arc::new(DirNet(sys.clone(), FakeNetwork::wireless("pw")));
    let mut app = app_with(net, FakeBackend::new(), &dir.join("cfg"));
    for _ in 0..4 {
        app.step(1.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!on_grid(&app));
    std::fs::write(sys.join("end0/carrier"), "1\n").unwrap();
    while !on_grid(&app) {
        app.step(1.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_server_address_is_typed_by_arrow_keys_on_the_first_boot_keyboard() {
    use tv_core::sources::editor::Row;
    let dir = temp("address");
    let mut app = app_with(Arc::new(FakeNetwork::wired()), FakeBackend::new(), &dir);
    wait(&mut app, "grid", on_grid);
    app.press(Key::Right);
    app.press(Key::Select);
    for _ in 0..10 {
        let ed = app.setup_editor().unwrap();
        if ed.rows()[ed.selected()].row == Row::Field("url") {
            break;
        }
        app.press(Key::Down);
    }
    app.press(Key::Select);
    for k in [
        Key::Down,
        Key::Right,
        Key::Right,
        Key::Select,
        Key::Up,
        Key::Select,
        Key::Up,
        Key::Select,
    ] {
        app.press(k);
    }
    let kb = app.setup_editor().unwrap().keyboard().unwrap();
    assert_eq!(kb.text(), "de3");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn touch_taps_cancel_and_leave_the_busy_screen_in_the_onboarding_flow() {
    use glass_bench_core::input::{Event, Point, TouchPhase};
    use glass_bench_render::Gpu;
    use tv_app::stage::Stage as PaintStage;
    use tv_core::sources::editor::{Row, Stage as Flow};
    let dir = temp("touch-cancel");
    let mut st = PaintStage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = app_with(Arc::new(FakeNetwork::wired()), FakeBackend::new(), &dir);
    wait(&mut app, "grid", on_grid);
    let frames = |a: &mut App, st: &mut PaintStage, n: usize| {
        for _ in 0..n {
            a.settle(0.1);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(st, 1920.0, 1080.0);
            a.step(1.0 / 60.0);
        }
    };
    let tap = |a: &mut App, at: Point| {
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            a.input(Event::Touch { id: 1, phase, at });
        }
    };
    app.press(Key::Right);
    app.press(Key::Select);
    frames(&mut app, &mut st, 5);
    app.setup_editor_mut().unwrap().stage = Flow::Working {
        what: "Looking on your network".into(),
    };
    frames(&mut app, &mut st, 5);
    tap(&mut app, Point { x: 960.0, y: 540.0 });
    frames(&mut app, &mut st, 3);
    assert!(
        matches!(app.setup_editor().unwrap().stage, Flow::Form { .. }),
        "{:?}",
        app.setup_editor().unwrap().stage
    );
    let cancel = app
        .setup_editor()
        .unwrap()
        .rows()
        .iter()
        .position(|r| r.row == Row::Cancel)
        .unwrap();
    for _ in 0..cancel {
        app.press(Key::Down);
    }
    frames(&mut app, &mut st, 10);
    let at = app.slot_center(cancel, 0).expect("cancel on screen");
    tap(&mut app, at);
    frames(&mut app, &mut st, 3);
    assert!(
        matches!(app.setup_editor().unwrap().stage, Flow::Pick { .. }),
        "{:?}",
        app.setup_editor().unwrap().stage
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(not(feature = "os"))]
fn no_link_net() -> Arc<dyn Network> {
    let mut net = FakeNetwork::wired();
    net.ethernet = false;
    Arc::new(net)
}

#[test]
fn setupshots_finishes_in_the_build_it_was_made_in() {
    let dir = temp("setupshots");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_setupshots"))
        .arg(&dir)
        .arg("640x360")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let os = cfg!(feature = "os");
    assert_eq!(dir.join("02_wifi_list_640x360.png").exists(), os);
    assert_eq!(stdout.contains("wifi stills skipped"), !os);
    assert!(dir.join("05_address_typed_640x360.png").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(not(feature = "os"))]
#[test]
fn the_wireless_network_stays_on_no_network_so_no_wifi_still_is_waiting() {
    let dir = temp("wireless-off");
    let mut app = app_with(
        Arc::new(FakeNetwork::wireless("hunter2")),
        found_jelly(),
        &dir,
    );
    assert!(matches!(app.setup_screen(), Some(Screen::NoNetwork { .. })));
    for _ in 0..300 {
        app.step(1.0 / 60.0);
    }
    assert!(matches!(app.setup_screen(), Some(Screen::NoNetwork { .. })));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(not(feature = "os"))]
#[test]
fn the_no_network_message_shows_and_add_a_source_anyway_reaches_the_grid() {
    let dir = temp("nolink");
    let mut app = app_with(no_link_net(), found_jelly(), &dir);
    assert!(matches!(app.setup_screen(), Some(Screen::NoNetwork { .. })));
    for _ in 0..300 {
        app.step(1.0 / 60.0);
    }
    assert!(matches!(app.setup_screen(), Some(Screen::NoNetwork { .. })));
    assert!(app.setup_editor().is_none());
    app.press(Key::Down);
    app.press(Key::Select);
    wait(&mut app, "grid", on_grid);
    let _ = std::fs::remove_dir_all(dir);
}

fn write_still(st: &mut tv_app::stage::Stage, app: &mut App, shots: &str, name: &str) {
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (390.0, 844.0)] {
        for _ in 0..30 {
            st.begin_frame(1.0 / 60.0);
            let _ = app.paint(st, w, h);
            app.step(1.0 / 60.0);
        }
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(shots).join(format!("{name}_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[cfg(not(feature = "os"))]
#[test]
fn the_no_network_screen_writes_stills() {
    let Ok(shots) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    let mut st =
        tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap()))
            .unwrap();
    let dir = temp("nolink-still");
    let mut app = app_with(no_link_net(), found_jelly(), &dir);
    write_still(&mut st, &mut app, &shots, "setup_no_network");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_quick_connect_code_and_the_done_screen_write_stills() {
    let Ok(shots) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    let mut st =
        tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap()))
            .unwrap();
    let dir = temp("qc-still");
    let waiting = FakeBackend {
        approve_after_polls: std::sync::Mutex::new(u32::MAX),
        ..found_jelly()
    };
    let mut app = app_with(Arc::new(FakeNetwork::wired()), waiting, &dir);
    wait(&mut app, "detected row", |a| on_grid(a) && detected(a) == 1);
    app.press(Key::Left);
    app.press(Key::Select);
    wait(&mut app, "code", |a| {
        a.setup_editor().is_some_and(|e| {
            matches!(
                e.stage,
                tv_core::sources::editor::Stage::QuickConnect { code: Some(_), .. }
            )
        })
    });
    write_still(&mut st, &mut app, &shots, "setup_quick_connect");
    let _ = std::fs::remove_dir_all(dir);

    let dir = temp("done-still");
    let mut app = app_with(Arc::new(FakeNetwork::wired()), found_jelly(), &dir);
    wait(&mut app, "detected row", |a| on_grid(a) && detected(a) == 1);
    app.press(Key::Left);
    app.press(Key::Select);
    wait(&mut app, "add another", |a| {
        matches!(a.setup_screen(), Some(Screen::AddAnother { .. }))
    });
    app.press(Key::Down);
    app.press(Key::Select);
    wait(&mut app, "done", |a| {
        matches!(a.setup_screen(), Some(Screen::Done { .. }))
    });
    write_still(&mut st, &mut app, &shots, "setup_done");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn remote_keys_alone_drive_the_user_and_password_path() {
    let dir = temp("keys");
    let jelly = FakeBackend {
        quick_connect: false,
        ..found_jelly()
    };
    let mut app = app_with(Arc::new(FakeNetwork::wired()), jelly, &dir);
    wait(&mut app, "detected row", |a| on_grid(a) && detected(a) == 1);
    app.press(Key::Left);
    app.press(Key::Select);
    wait(&mut app, "user name", |a| {
        a.setup_editor().is_some_and(|e| e.keyboard().is_some())
    });
    app.type_text("ada");
    app.setup_submit();
    app.type_text("pw");
    app.setup_submit();
    wait(&mut app, "added", |a| {
        matches!(a.setup_screen(), Some(Screen::AddAnother { .. }))
    });
    let _ = std::fs::remove_dir_all(dir);
}
