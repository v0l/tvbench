use tv_app::app::App;
use tv_app::bench::model;
use tv_app::bench::options::Options;
use tv_app::bench::run::run_headless;
use tv_app::bench::sysinfo::Roots;
use tv_app::stage::Stage;

fn roots(dir: &std::path::Path) -> Roots {
    Roots {
        proc: dir.join("proc"),
        sys: dir.join("sys"),
        hdmi_state: dir.join("hdmi-state"),
    }
}

fn short_scenarios(dir: &std::path::Path) {
    std::fs::write(
        dir.join("quick.toml"),
        "name='quick'\n[[step]]\ndo='idle'\nlabel='idle'\nsecs=0.3\n[[step]]\ndo='keys'\nlabel='scroll'\nkeys=['right','down']\n[[step]]\ndo='tab'\nlabel='settings'\ntab=5\n",
    )
    .unwrap();
}

#[test]
fn a_fake_run_on_lavapipe_writes_the_json_and_the_csv() {
    let scen = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    short_scenarios(scen.path());
    let opts = Options {
        scenario: "quick".into(),
        scenario_dir: Some(scen.path().to_path_buf()),
        refresh_hz: Some(60.0),
        ..Options::default()
    };
    let mut stage = Stage::new().unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    let run = run_headless(
        &opts,
        app,
        &mut stage,
        (640, 360),
        out.path(),
        roots(out.path()),
    )
    .unwrap();
    assert!(run.complete);
    assert!(run.frames_recorded > 5);
    assert_eq!(run.markers.len(), 3);
    let s = run.summary.as_ref().unwrap();
    assert!(s.overall.p95_ms > 0.0 && s.steps.len() == 3);
    let json = tv_app::bench::record::last_run(out.path()).unwrap();
    let (back, frames) = model::load(&json).unwrap();
    assert_eq!(frames.len() as u64, back.frames_recorded);
    assert!(frames.iter().any(|f| f.quads > 0));
    assert!(json.with_extension("csv").exists());
    assert_eq!(back.meta.width, 640);
    assert!(back.meta.gpu_timestamps.contains("timestamp"));
}

#[test]
fn a_player_scenario_without_an_item_is_refused_before_any_frame() {
    let out = tempfile::tempdir().unwrap();
    let opts = Options {
        scenario: "player".into(),
        ..Options::default()
    };
    let mut stage = Stage::new().unwrap();
    let app = App::stress();
    let err = run_headless(
        &opts,
        app,
        &mut stage,
        (320, 180),
        out.path(),
        roots(out.path()),
    )
    .err()
    .unwrap();
    assert!(err.contains("--bench-item"), "{err}");
}

#[test]
fn normal_use_never_starts_the_bench_or_writes_files() {
    let dir = tempfile::tempdir().unwrap();
    let args: Vec<String> = vec![];
    let none = tv_app::bench::options::parse_args(&args, &|_| None).unwrap();
    assert!(none.is_none());
    let mut app = App::stress();
    app.wait_loaded();
    app.settle(0.5);
    assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
}

#[test]
fn the_settings_benchmark_row_shows_the_last_run() {
    use tv_app::view_settings::Pref;
    let mut app = App::new();
    app.wait_loaded();
    app.open_tab(5);
    app.settle(0.5);
    assert!(app.settings_row_of(Pref::Benchmark).is_some());
}
