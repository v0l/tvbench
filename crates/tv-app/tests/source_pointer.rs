mod fake;

use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_core::input::{Button, Event, Point};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::registry::{CredentialStore, MemoryCredentials};
use tv_core::sources::Book;
use tv_core::sources::editor::{Row, Stage as Flow};

fn click(a: &mut App, p: Point) {
    a.input(Event::PointerMoved(p));
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
}

fn frames(a: &mut App, st: &mut Stage, n: usize) {
    for _ in 0..n {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, 1920.0, 1080.0);
        a.step(1.0 / 60.0);
    }
}

fn click_row(a: &mut App, st: &mut Stage, row: Row) {
    frames(a, st, 3);
    let at = a
        .sources_editor()
        .unwrap()
        .rows()
        .iter()
        .position(|r| r.row == row)
        .unwrap_or_else(|| panic!("{row:?} not listed"));
    let first = a.sources_editor().unwrap().selected();
    let mut guard = 0;
    while a.slot_center(at, 0).is_none() && guard < 30 {
        a.press(if at > first { Key::Down } else { Key::Up });
        frames(a, st, 2);
        guard += 1;
    }
    let p = a.slot_center(at, 0).expect("row on screen");
    click(a, p);
    a.wait_sources_idle();
    frames(a, st, 2);
}

#[test]
fn the_account_row_and_library_toggles_can_be_clicked_with_the_pointer() {
    let server = fake::jellyfin();
    let creds = Arc::new(MemoryCredentials::default());
    creds.set("den", "u1:tok").unwrap();
    let dir = std::env::temp_dir().join(format!("tvb-ptr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("providers.toml"),
        format!(
            "[[provider]]\nid='den'\ntype='jellyfin'\nname='Den'\nurl='{}'\ncredentials='den'\n[provider.options]\nuser='ada'\n",
            server.base
        ),
    )
    .unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut r = tv_app::data::base_registry();
    let cfg = tv_core::registry::Config::parse(&tv_core::store::export_toml(&dir, false).unwrap())
        .unwrap();
    assert!(r.build(&cfg, &*creds).is_empty());
    let mut a = App::with_data(tv_app::data::Data::new(r));
    a.book = Book::on_disk(dir.clone(), creds);
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Select);
    frames(&mut a, &mut st, 3);
    assert!(a.in_sources());
    let ed = a.sources_editor().unwrap();
    assert_eq!(
        ed.rows()
            .iter()
            .find(|r| r.row == Row::Account)
            .map(|r| r.value.clone()),
        Some("ada".to_string())
    );
    for _ in 0..200 {
        a.settle(0.05);
        std::thread::sleep(std::time::Duration::from_millis(5));
        if !a.sources_editor().unwrap().libraries.is_empty() {
            break;
        }
    }
    click_row(&mut a, &mut st, Row::Library(1));
    let value = a
        .sources_editor()
        .unwrap()
        .rows()
        .into_iter()
        .find(|r| r.row == Row::Library(1))
        .unwrap()
        .value;
    assert_eq!(value, "Hidden");
    click_row(&mut a, &mut st, Row::Account);
    assert!(matches!(a.sources_stage(), Some(Flow::Form { .. })));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn the_remote_restart_row_can_be_clicked_with_the_pointer() {
    let dir = std::env::temp_dir().join(format!("tvb-ptr3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Down);
    a.press(Key::Select);
    for _ in 0..6 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    frames(&mut a, &mut st, 3);
    assert_eq!(
        a.sources_editor().unwrap().spec.as_ref().unwrap().kind,
        "remote"
    );
    click_row(&mut a, &mut st, Row::Action("restart"));
    let notice = a.sources_editor().unwrap().notice.clone().unwrap();
    assert!(notice.starts_with("Restarted"), "{notice}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_finger_drag_scrolls_a_source_flow_list() {
    let dir = std::env::temp_dir().join(format!("tvb-ptr4-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Down);
    a.press(Key::Select);
    for _ in 0..6 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    frames(&mut a, &mut st, 3);
    let before = a.flow_row_offset();
    use glass_bench_core::input::TouchPhase;
    let id = 1;
    a.input(Event::Touch {
        id,
        phase: TouchPhase::Started,
        at: Point { x: 900.0, y: 800.0 },
    });
    for step in 1..=10 {
        a.input(Event::Touch {
            id,
            phase: TouchPhase::Moved,
            at: Point {
                x: 900.0,
                y: 800.0 - 40.0 * step as f32,
            },
        });
    }
    a.input(Event::Touch {
        id,
        phase: TouchPhase::Ended,
        at: Point { x: 900.0, y: 400.0 },
    });
    let after = a.flow_row_offset();
    assert!(after > before, "list stayed at {before}");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn the_radio_and_remote_action_rows_can_be_clicked_with_the_pointer() {
    let dir = std::env::temp_dir().join(format!("tvb-ptr2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let list = dir.join("s.m3u");
    std::fs::write(&list, "#EXTM3U\n").unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Down);
    a.press(Key::Select);
    for _ in 0..4 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    frames(&mut a, &mut st, 3);
    {
        let ed = a.sources_editor_mut().unwrap();
        ed.values
            .insert("path".into(), list.to_string_lossy().into());
        ed.values.insert("station_name".into(), "Pointer FM".into());
        ed.values
            .insert("station_url".into(), "https://stream.test/p".into());
    }
    click_row(&mut a, &mut st, Row::Action("add_station"));
    assert_eq!(
        a.sources_editor().unwrap().notice.as_deref(),
        Some("Added Pointer FM")
    );
    assert!(
        std::fs::read_to_string(&list)
            .unwrap()
            .contains("Pointer FM | https://stream.test/p")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_touch_tap_while_the_flow_is_working_goes_back_to_the_form() {
    use glass_bench_core::input::TouchPhase;
    let dir = std::env::temp_dir().join(format!("tvb-ptr6-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Down);
    a.press(Key::Select);
    for _ in 0..6 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    frames(&mut a, &mut st, 3);
    a.sources_editor_mut().unwrap().stage = Flow::Working {
        what: "Looking on your network".into(),
    };
    frames(&mut a, &mut st, 3);
    let at = Point { x: 960.0, y: 540.0 };
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        a.input(Event::Touch { id: 1, phase, at });
    }
    frames(&mut a, &mut st, 3);
    assert!(
        matches!(a.sources_stage(), Some(Flow::Form { .. })),
        "{:?}",
        a.sources_stage()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn touch_taps_pick_a_found_tuner_card_and_the_address_card() {
    use glass_bench_core::input::TouchPhase;
    use tv_core::sources::{Found, Values};
    let dir = std::env::temp_dir().join(format!("tvb-ptr7-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Down);
    a.press(Key::Select);
    let tap = |a: &mut App, row: usize| {
        let at = a.slot_center(row, 0).expect("card on screen");
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            a.input(Event::Touch { id: 1, phase, at });
        }
    };
    let mut values = Values::new();
    values.insert("url".into(), "http://127.0.0.1:1".into());
    values.insert("backend".into(), "satip".into());
    a.sources_editor_mut().unwrap().offer_detected(
        "tuner",
        vec![Found {
            label: "SAT>IP server".into(),
            detail: "http://127.0.0.1:1".into(),
            values,
        }],
    );
    frames(&mut a, &mut st, 10);
    let items = a.sources_editor().unwrap().pick_items();
    let address = items
        .iter()
        .position(|i| *i == tv_core::sources::editor::PickItem::Address)
        .expect("the Pick screen has the address card");
    assert_eq!(address, 1, "the address card follows the found devices");
    tap(&mut a, address);
    frames(&mut a, &mut st, 3);
    assert!(
        matches!(
            a.sources_stage(),
            Some(Flow::Keyboard { key: "address", .. })
        ),
        "{:?}",
        a.sources_stage()
    );
    a.press(Key::Back);
    frames(&mut a, &mut st, 10);
    assert!(a.sources_editor().unwrap().is_picking());
    tap(&mut a, 0);
    a.wait_sources_idle();
    frames(&mut a, &mut st, 3);
    assert!(
        matches!(a.sources_stage(), Some(Flow::Form { .. })),
        "a found tuner lands on its form to pick the network: {:?}",
        a.sources_stage()
    );
    assert_eq!(
        a.sources_editor().unwrap().values["url"],
        "http://127.0.0.1:1"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_touch_tap_on_cancel_leaves_the_source_form() {
    use glass_bench_core::input::TouchPhase;
    let dir = std::env::temp_dir().join(format!("tvb-ptr5-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(dir.clone(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.press(Key::Down);
    a.press(Key::Select);
    for _ in 0..6 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    frames(&mut a, &mut st, 3);
    let rows = a.sources_editor().unwrap().rows();
    let cancel = rows.iter().position(|r| r.row == Row::Cancel).unwrap();
    let mut guard = 0;
    while a.slot_center(cancel, 0).is_none() && guard < 40 {
        a.press(Key::Down);
        frames(&mut a, &mut st, 2);
        guard += 1;
    }
    frames(&mut a, &mut st, 10);
    let at = a.slot_center(cancel, 0).expect("cancel on screen");
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        a.input(Event::Touch { id: 1, phase, at });
    }
    a.wait_sources_idle();
    frames(&mut a, &mut st, 3);
    assert!(!a.in_sources(), "still in the form");
    let _ = std::fs::remove_dir_all(dir);
}
