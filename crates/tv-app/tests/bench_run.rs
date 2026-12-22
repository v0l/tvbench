use tv_app::app::App;
use tv_app::bench::model;
use tv_app::bench::options::Options;
use tv_app::bench::run::run_recorded;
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
    let run = run_recorded(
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
fn a_player_that_never_yields_a_frame_ends_the_run_with_player_stalled() {
    use tv_app::bench::run::Runner;
    use tv_app::bench::scenario::parse;
    use tv_app::bench::sysinfo::SysReader;
    let out = tempfile::tempdir().unwrap();
    let scenario = parse(
        "name='clip'\nneeds_item=true\n[[step]]\ndo='play'\nlabel='play'\nsecs=2.0\n[[step]]\ndo='idle'\nlabel='after'\nsecs=1.0\n",
    )
    .unwrap();
    let opts = Options::default();
    let mut app = App::stress();
    app.wait_loaded();
    let recorder = tv_app::bench::record::Recorder::new(
        out.path(),
        tv_app::bench::model::Meta::default(),
        4000,
    )
    .unwrap();
    let item = tv_core::media::MediaId::new("demo", "movie-1");
    let mut runner = Runner::new(
        &scenario,
        &opts,
        Some(item),
        recorder,
        SysReader::new(roots(out.path())),
    )
    .unwrap();
    let stall_after = app.playback.stall_after_secs;
    let mut t = 0.0;
    while runner.before_frame(&mut app, t) {
        app.step(0.05);
        t += 0.05;
        assert!(t < stall_after + 10.0, "the run did not end");
    }
    assert!((stall_after..stall_after + 1.0).contains(&t), "{t}");
    let error = runner.error.clone().unwrap();
    assert!(error.contains("player_stalled"), "{error}");
    let run = runner.finish(&mut app).unwrap();
    let stall = run.meta.player_stalled.unwrap();
    assert_eq!(stall.step, "play");
    assert_eq!(stall.frames_decoded, 0);
    let json = tv_app::bench::record::last_run(out.path()).unwrap();
    let (back, _) = model::load(&json).unwrap();
    assert!(back.meta.player_stalled.is_some());
}

#[test]
fn a_player_that_fails_ends_the_run_with_player_error_and_its_text() {
    use tv_app::bench::run::Runner;
    use tv_app::bench::scenario::parse;
    use tv_app::bench::sysinfo::SysReader;
    let out = tempfile::tempdir().unwrap();
    let scenario =
        parse("name='clip'\nneeds_item=true\n[[step]]\ndo='play'\nlabel='play'\nsecs=5.0\n")
            .unwrap();
    let opts = Options::default();
    let mut app = App::stress();
    app.use_fake_player();
    app.wait_loaded();
    let recorder = tv_app::bench::record::Recorder::new(
        out.path(),
        tv_app::bench::model::Meta::default(),
        4001,
    )
    .unwrap();
    let item = tv_core::media::MediaId::new("demo", "movie-1");
    let mut runner = Runner::new(
        &scenario,
        &opts,
        Some(item),
        recorder,
        SysReader::new(roots(out.path())),
    )
    .unwrap();
    let mut t = 0.0;
    let mut failures = 0;
    while runner.before_frame(&mut app, t) {
        app.step(0.05);
        t += 0.05;
        if failures < 2 && t > 0.3 + 0.3 * failures as f64 {
            failures += 1;
            app.fake_event(lumina_video_core::player_api::PlayerEvent::Failed(
                "streaming stopped, reason not-negotiated (-4)".into(),
            ));
        }
        assert!(t < 4.0, "the run did not end");
    }
    let error = runner.error.clone().unwrap();
    assert!(error.contains("player_error"), "{error}");
    assert!(error.contains("not-negotiated"), "{error}");
    let run = runner.finish(&mut app).unwrap();
    assert!(run.meta.player_stalled.is_none());
    assert!(
        run.meta
            .player_error
            .as_deref()
            .unwrap()
            .contains("not-negotiated")
    );
    let json = tv_app::bench::record::last_run(out.path()).unwrap();
    let (back, _) = model::load(&json).unwrap();
    assert!(back.meta.player_error.is_some());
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
    let err = run_recorded(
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
    app.open_tab(tv_app::nav::Destination::Settings.index());
    app.settle(0.5);
    assert!(
        app.settings_view()
            .unwrap()
            .visible_prefs()
            .contains(&Pref::Benchmark)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn the_player_scenario_records_decoder_and_frame_counters_for_a_real_file() {
    let scen = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    std::fs::write(
        scen.path().join("clip.toml"),
        "name='clip'\nneeds_item=true\n[[step]]\ndo='play'\nlabel='play'\nsecs=2.5\n[[step]]\ndo='idle'\nlabel='after'\nsecs=0.3\n",
    )
    .unwrap();
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/bench_clip.mp4");
    let opts = Options {
        scenario: "clip".into(),
        scenario_dir: Some(scen.path().to_path_buf()),
        item: Some(fixture.display().to_string()),
        refresh_hz: Some(60.0),
        ..Options::default()
    };
    let mut stage = Stage::new().unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    let run = run_recorded(
        &opts,
        app,
        &mut stage,
        (640, 360),
        out.path(),
        roots(out.path()),
    )
    .unwrap();
    let json = tv_app::bench::record::last_run(out.path()).unwrap();
    let (back, frames) = model::load(&json).unwrap();
    assert!(back.complete && run.complete);
    let players: Vec<_> = frames.iter().filter_map(|f| f.player.as_ref()).collect();
    assert!(!players.is_empty(), "no frame carried player columns");
    let last = players.last().unwrap();
    assert!(
        !last.decoder.is_empty() && last.decoder != "unknown",
        "{}",
        last.decoder
    );
    let best = players.iter().map(|p| p.decoded).max().unwrap();
    assert!(
        best > 0,
        "no frames decoded: {last:?} frames {}",
        players.len()
    );
    assert_eq!((last.dec_w, last.dec_h), (1280, 720));
    assert_eq!((last.src_w, last.src_h), (1280, 720));
    assert!(last.src_fps.is_some_and(|f| f > 1.0));
    assert!(players.iter().any(|p| p.upload_ms > 0.0));
    let csv = std::fs::read_to_string(json.with_extension("csv")).unwrap();
    let filled = csv
        .lines()
        .skip(1)
        .filter(|l| l.split(',').nth(12).is_some_and(|d| !d.is_empty()))
        .count();
    assert!(filled > 0);
    let s = back.summary.unwrap().overall;
    assert!(s.decoder.is_some() && s.decoded_fps.is_some() && s.bound.is_some());
    assert!(!s.sentence.is_empty());
}
