use std::time::{Duration, Instant};

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_core::sources::editor::{Event, PickItem, Row, Stage};

fn idle(addr: &str) -> bool {
    let url = format!("{}/state.json", addr.trim_end_matches('/'));
    let Ok(mut r) = ureq::get(&url).call() else {
        return false;
    };
    let Ok(t) = r.body_mut().read_to_string() else {
        return false;
    };
    t.split("\"ad_stream\":[")
        .nth(1)
        .and_then(|s| s.split(']').next())
        .is_some_and(|l| l.split(',').all(|v| v.trim() == "-1"))
}

fn wait_idle(addr: &str, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if idle(addr) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

#[test]
#[ignore]
fn real_satip_add_form_opens_the_scan_screen_and_the_scan_starts() {
    let Ok(addr) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let dir = std::env::var("TVBENCH_CONFIG_DIR").expect("a copied config dir");
    assert!(
        dir.starts_with("/tmp/") && !dir.starts_with("/home/"),
        "only a copy of the config dir"
    );
    tv_providers::tuner::book::set_dir(Some(dir.clone().into()));
    assert!(wait_idle(&addr, 30), "the box is busy, not tuning");

    let mut a = App::stress();
    a.use_config_dir_for_sources();
    let mut book = a.book.clone();
    if book
        .config()
        .unwrap()
        .providers
        .iter()
        .any(|p| p.id == "sat")
    {
        book.remove("sat").unwrap();
    }
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    let add_row = a.settings_provider_rows() - 1;
    for _ in 0..100 {
        let now = a.focused().unwrap().0;
        if now == add_row {
            break;
        }
        a.press(if now < add_row { Key::Down } else { Key::Up });
    }
    a.press(Key::Select);
    let ed = a.sources_editor_mut().unwrap();
    let t = ed.types().iter().position(|t| t.kind == "tuner").unwrap();
    let card = ed
        .pick_items()
        .iter()
        .position(|i| *i == PickItem::Type(t))
        .unwrap();
    ed.handle(Event::Highlight(card));
    a.press(Key::Select);
    assert!(matches!(a.sources_stage(), Some(Stage::Form { .. })));
    {
        let ed = a.sources_editor_mut().unwrap();
        ed.values.insert("name".into(), "Satellite".into());
        ed.values.insert("url".into(), addr.clone());
        ed.values.insert("plan".into(), "astra-28.2e".into());
    }
    let labels: Vec<String> = a
        .sources_editor()
        .unwrap()
        .rows()
        .into_iter()
        .map(|r| r.label)
        .collect();
    println!("form rows: {labels:?}");
    let at = a
        .sources_editor()
        .unwrap()
        .rows()
        .iter()
        .position(|r| r.row == Row::Action("scan"))
        .unwrap();
    a.sources_editor_mut().unwrap().handle(Event::Highlight(at));
    a.press(Key::Select);
    a.settle(0.3);
    assert!(a.panel_open(), "the scan screen opened");
    let job = a.scan_opened().cloned().unwrap();
    println!("scan job: {job:?}");
    a.press(Key::Select);
    let end = Instant::now() + Duration::from_secs(40);
    let mut started = false;
    while Instant::now() < end {
        a.step(1.0 / 30.0);
        let v = tv_providers::tuner::connector::scan_view();
        if v.board.current.is_some() || v.done > 0 {
            println!(
                "scan running: {} of {} transponders, tuning {:?}",
                v.done,
                v.total,
                v.board.current.as_ref().map(|c| c.freq_khz)
            );
            started = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    a.press(Key::Back);
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end && tv_providers::tuner::connector::scan_view().running {
        a.step(1.0 / 30.0);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        !tv_providers::tuner::connector::scan_view().running,
        "the scan stopped"
    );
    assert!(started, "the scan started on the box");
    assert!(wait_idle(&addr, 30), "the box is left idle");
    println!("box idle after the stop");
}
