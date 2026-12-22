use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::view_settings::Pref;
use tv_core::registry::MemoryCredentials;
use tv_core::sources::Book;
use tv_core::sources::editor::{Row, Stage};

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-srcscan-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn quiet_network() {
    tv_providers::lan::isolate(true);
    tv_providers::specs::set_ssdp_target(Some(("127.0.0.1:9".into(), Duration::from_millis(50))));
}

fn app_in(dir: &std::path::Path) -> App {
    tv_providers::tuner::book::set_dir(Some(dir.join("books")));
    let mut a = App::stress();
    a.book = Book::on_disk(dir.to_path_buf(), Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a
}

fn open_tuner_form(a: &mut App) {
    let add_row = a.settings_provider_rows() - 1;
    for _ in 0..100 {
        let now = a.focused().unwrap().0;
        if now == add_row {
            break;
        }
        a.press(if now < add_row { Key::Down } else { Key::Up });
    }
    a.press(Key::Select);
    assert!(a.in_sources());
    let ed = a.sources_editor_mut().unwrap();
    let at = ed.types().iter().position(|t| t.kind == "tuner").unwrap();
    let card = ed
        .pick_items()
        .iter()
        .position(|i| *i == tv_core::sources::editor::PickItem::Type(at))
        .unwrap();
    ed.handle(tv_core::sources::editor::Event::Highlight(card));
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
}

fn press_row(a: &mut App, row: Row) {
    let at = a
        .sources_editor()
        .unwrap()
        .rows()
        .iter()
        .position(|r| r.row == row)
        .unwrap_or_else(|| panic!("{row:?} not in the form"));
    a.sources_editor_mut()
        .unwrap()
        .handle(tv_core::sources::editor::Event::Highlight(at));
    a.press(Key::Select);
    a.settle(0.2);
}

#[test]
fn the_add_form_scan_and_the_settings_scan_open_the_same_screen_with_the_same_job() {
    quiet_network();
    let dir = temp("same");
    let mut a = app_in(&dir);
    open_tuner_form(&mut a);
    {
        let ed = a.sources_editor_mut().unwrap();
        ed.values.insert("name".into(), "Dish".into());
        ed.values.insert("url".into(), "http://127.0.0.1:1".into());
        ed.values.insert("plan".into(), "astra-28.2e".into());
        ed.values.insert("lnb".into(), "single".into());
    }
    let rows: Vec<String> = a
        .sources_editor()
        .unwrap()
        .rows()
        .into_iter()
        .map(|r| r.label)
        .collect();
    let scan_rows = ["Scan for channels", "Full scan", "Rescan on the device"];
    assert_eq!(
        rows.iter()
            .filter(|l| scan_rows.contains(&l.as_str()))
            .count(),
        1,
        "one scan row: {rows:?}"
    );
    press_row(&mut a, Row::Action("scan"));
    assert!(!a.in_sources(), "the source is saved before the scan");
    assert!(a.panel_open(), "the scan screen opens from the Add form");
    let from_add = a.scan_opened().cloned().expect("a scan job");
    assert_eq!(from_add.id, "dish");
    assert_eq!(from_add.plan, "astra-28.2e");
    assert_eq!(from_add.backend, "satip");
    let toml = tv_core::store::export_toml(&dir, false).unwrap();
    assert!(toml.contains("type = \"tuner\""), "{toml}");

    a.press(Key::Back);
    a.settle(0.2);
    assert!(!a.panel_open());
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    a.go_to_settings_row(Pref::TunerScan);
    a.press(Key::Select);
    assert!(a.panel_open(), "the scan screen opens from Settings");
    let from_settings = a.scan_opened().cloned().unwrap();
    assert_eq!(from_add, from_settings);
    assert!(
        a.panel_rows().is_empty(),
        "nothing is tuned until Select on the scan screen"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hdhomerun_form_has_no_scan_row_and_settings_says_where_its_rescan_is() {
    quiet_network();
    let dir = temp("hdhr");
    let mut a = app_in(&dir);
    open_tuner_form(&mut a);
    {
        let ed = a.sources_editor_mut().unwrap();
        ed.values.insert("backend".into(), "hdhomerun".into());
    }
    let rows = a.sources_editor().unwrap().rows();
    assert!(rows.iter().all(|r| r.row != Row::Action("scan")));
    assert!(rows.iter().any(|r| r.row == Row::Action("device_rescan")));
    assert!(rows.iter().all(|r| r.label != "Network to scan"));
    a.sources_editor_mut()
        .unwrap()
        .values
        .insert("url".into(), "http://127.0.0.1:1".into());
    press_row(&mut a, Row::Save);
    assert!(!a.in_sources());
    a.go_to_settings_row(Pref::TunerScan);
    a.press(Key::Select);
    assert!(!a.panel_open());
    assert!(
        a.failure_text().contains("Rescan on the device"),
        "{}",
        a.failure_text()
    );
    let _ = std::fs::remove_dir_all(dir);
}
