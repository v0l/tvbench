use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::scenes::violations;
use tv_app::stage::Stage;
use tv_core::registry::{ProviderEntry, Registry};
use tv_providers::tuner::book::{self, ChannelBook, Kind, Service};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::status::FrontendStatus;
use tv_providers::tuner::{FrontendCaps, System, TsStream, Tune, TunerBackend, TunerError};

struct FakeBackend;

impl TunerBackend for FakeBackend {
    fn kind(&self) -> &'static str {
        "fake"
    }
    fn describe(&self) -> Result<FrontendCaps, TunerError> {
        Ok(FrontendCaps {
            systems: vec![(System::DvbS2, 1)],
        })
    }
    fn open(&self, _: &Tune, _: &[u16]) -> Result<Box<dyn TsStream>, TunerError> {
        Err(TunerError::Busy)
    }
    fn stream_url(&self, _: &Tune, _: &[u16]) -> String {
        "http://127.0.0.1:1/".into()
    }
    fn frontends(&self) -> Result<Vec<FrontendStatus>, TunerError> {
        Ok(Vec::new())
    }
}

fn service(key: &str, name: &str, number: u32) -> Service {
    Service {
        key: key.into(),
        name: name.into(),
        number,
        kind: Kind::Tv,
        scrambled: false,
        service_id: number as u16,
        tune: Some(Tune::satellite(
            10_847_000,
            tv_providers::tuner::Polarisation::Horizontal,
            23_000,
            true,
        )),
        pids: vec![0, 17, 18],
        url: Some(format!("http://10.0.0.2:8875/?freq=10847&pids={number}")),
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    }
}

fn app() -> App {
    let dir = std::env::temp_dir().join(format!("tvb-search-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir));
    ChannelBook {
        services: vec![
            service("a", "Rewind TV", 1),
            service("b", "Raidió Teilifís Éireann", 2),
            service("c", "RTÉ One HD", 3),
            service("d", "BBC One NI HD", 4),
            service("e", "Channel 4 HD", 5),
        ],
        ..ChannelBook::default()
    }
    .save(&book::path_for("sat"))
    .unwrap();
    let mut r = Registry::new();
    let entry = ProviderEntry {
        id: "sat".into(),
        kind: "tuner".into(),
        enabled: true,
        name: Some("Dish".into()),
        url: None,
        path: None,
        credentials: None,
        options: Default::default(),
    };
    r.add_instance(
        entry,
        Arc::new(Tuner::new("sat", "Dish", Arc::new(FakeBackend))),
    );
    let mut a = App::with_data(Data::new(r));
    a.use_fake_player();
    a.wait_loaded();
    a
}

fn settle_search(a: &mut App) {
    for _ in 0..400 {
        a.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
        if !a.search_pending() {
            break;
        }
    }
    a.settle(0.3);
}

fn open_search(a: &mut App) {
    a.search_for("");
    assert_eq!(a.screen_name(), "search");
}

#[test]
fn typing_rte_on_the_physical_keyboard_puts_the_accented_channel_first() {
    let mut a = app();
    open_search(&mut a);
    a.type_text("rte");
    settle_search(&mut a);
    assert_eq!(
        a.search_results(),
        vec![
            "RTÉ One HD".to_string(),
            "Raidió Teilifís Éireann".to_string()
        ]
    );
    for _ in 0..4 {
        a.press(Key::Down);
    }
    a.settle(0.3);
    a.press(Key::Select);
    a.settle(1.0);
    assert_eq!(a.details_open(), 1);
}

#[test]
fn typing_rte_on_the_screen_keyboard_finds_the_same_channels() {
    let mut a = app();
    open_search(&mut a);
    for k in [
        Key::Down,
        Key::Down,
        Key::Right,
        Key::Right,
        Key::Right,
        Key::Select,
    ] {
        a.press(k);
    }
    for k in [Key::Right, Key::Right, Key::Select] {
        a.press(k);
    }
    for k in [Key::Up, Key::Up, Key::Left, Key::Select] {
        a.press(k);
    }
    assert_eq!(a.search_query(), "rte");
    settle_search(&mut a);
    assert_eq!(a.search_results()[0], "RTÉ One HD");
}

#[test]
fn a_typo_finds_the_channel_and_no_match_offers_a_suggestion() {
    let mut a = app();
    open_search(&mut a);
    a.type_text("chanel 4");
    settle_search(&mut a);
    assert_eq!(a.search_results(), vec!["Channel 4 HD".to_string()]);
    let mut b = app();
    open_search(&mut b);
    b.type_text("chanel 44");
    settle_search(&mut b);
    assert!(b.search_results().is_empty());
    assert_eq!(b.search_suggestion(), Some("Channel 4 HD".to_string()));
}

#[test]
fn the_matched_span_is_kept_with_each_result() {
    let mut a = app();
    open_search(&mut a);
    a.type_text("rte");
    settle_search(&mut a);
    assert_eq!(a.search_spans()[0], vec![0..4]);
}

#[test]
fn the_emphasised_span_does_not_move_the_layout() {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").ok();
    let mut failures = Vec::new();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
    ] {
        let mut a = app();
        open_search(&mut a);
        a.type_text("rte");
        settle_search(&mut a);
        for _ in 0..4 {
            a.settle(0.3);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        let p = a.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        for v in violations(&boxes, w, h, 0.0) {
            failures.push(format!("{w}x{h}: {v}"));
        }
        let title_y: Vec<f32> = boxes
            .iter()
            .filter(|b| b.0.contains("RT") || b.0.contains("One HD"))
            .map(|b| b.2)
            .collect();
        if let (Some(lo), Some(hi)) = (
            title_y.iter().cloned().reduce(f32::min),
            title_y.iter().cloned().reduce(f32::max),
        ) && hi - lo > 1.0
        {
            failures.push(format!("{w}x{h}: title pieces differ in y {title_y:?}"));
        }
        if let Some(dir) = &shots {
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(dir).join(format!("search_rte_{w}x{h}.png"));
            glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
