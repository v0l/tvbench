mod fake;

use std::sync::Arc;

use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_core::input::{Button, Event, Point};
use tv_core::registry::{CredentialStore, MemoryCredentials};
use tv_core::sources::Book;
use tv_core::sources::editor::{Row, Stage as Flow};
use glass_bench_render::Gpu;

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
    let cfg = tv_core::registry::Config::parse(
        &std::fs::read_to_string(dir.join("providers.toml")).unwrap(),
    )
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
    for _ in 0..5 {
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
    for _ in 0..3 {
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
