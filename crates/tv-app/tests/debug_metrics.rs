use glass_bench_core::focus::Key;
use lumina_video_core::metrics::feed::FeedReading;
use lumina_video_core::player_api::PipelineReading;
use std::time::Instant;
use tv_app::app::App;
use tv_app::debug_osd::{DebugOsd, STRIPS, Strip, panel_rect_with};
use tv_app::layout::Layout;
#[cfg(target_os = "linux")]
use tv_app::play_metrics::ProcessMeter;
use tv_app::play_metrics::{UiMeter, log_line, stats_lines};
use tv_app::playback_info::{HdrView, Inputs, PlaybackInfo};
use tv_app::view_settings::Pref;

fn reading() -> PipelineReading {
    PipelineReading {
        decoded_size: Some((3840, 2160)),
        facts: Some(lumina_video_core::stream_scan::StreamFacts {
            bitrate: Some(8_192_000),
            ..Default::default()
        }),
        feed: Some(FeedReading {
            sent: 10,
            position_secs: 12.0,
            displayed_pts_us: Some(12_040_000),
            read_ahead_kb: Some(3000),
            net_last_second_kb_s: Some(20_000),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn a_megabyte_in_a_second_reads_eight_mbit_on_every_surface() {
    let mut m = lumina_video_core::metrics::feed::FeedMeter::default();
    m.read_total(2.0, 0);
    m.read_total(2.9, 1_000_000);
    let mut r = PipelineReading::default();
    m.fill_pump(&mut r, 3.0);
    r.feed.as_mut().unwrap().read_ahead_kb = Some(3000);
    let f = r.feed.as_ref().unwrap();
    assert_eq!(f.net_last_second_kb_s, Some(8000));
    assert_eq!(r.average_bitrate, Some(8_000_000));
    let u = UiMeter::default();
    let lines = stats_lines(&u, Some(&r)).join("\n");
    assert!(lines.contains("net 8.0 / 8.0 Mbit/s"), "{lines}");
    let log = log_line(&u, &r);
    assert!(log.contains("net_1s 8.0 net_10s 8.0"), "{log}");
    let mut osd = DebugOsd::default();
    osd.sample_strips(0.0, &r);
    assert_eq!(osd.strip_values(Strip::Network), vec![8.0]);
    let info = PlaybackInfo::build(&Inputs {
        stream: None,
        report: None,
        colour: None,
        reading: &r,
        audio: None,
        audio_pick: None,
        subtitle: None,
        hdr: HdrView::default(),
        source_url: None,
        signal: None,
        zap_ms: None,
        zap_stages: vec![],
        live: false,
        audio_only: false,
        outlook: None,
        decoder_note: None,
        attempts: None,
        container: None,
        bitstream_refusal: None,
    });
    assert_eq!(info.value_in("Network", "Last 10 s"), Some("8.0 Mbps"));
}

#[test]
fn the_overlay_shows_the_numbers_it_was_fed() {
    let mut osd = DebugOsd::shown_from_start(true);
    osd.first_frame_ms = Some(870);
    osd.frame(0.0, 8.0, 16.6);
    osd.ui.parts(2.0, 3.0, 4.0);
    osd.process
        .note(10.0, Some(1.0), Some(204_800), Some(1_048_576));
    osd.process
        .note(12.0, Some(1.5), Some(204_800), Some(1_048_576));
    let text = osd.lines(Some(&reading()), "12:00").join("\n");
    for want in [
        "build 2.0",
        "render 3.0",
        "present 4.0",
        "a/v offset 40 ms",
        "read ahead 3000 KB 3.0 s",
        "first frame 870 ms",
        "cpu 25 %  rss 200 MB  available 1024 MB",
    ] {
        assert!(text.contains(want), "no {want:?} in\n{text}");
    }
    osd.sample_strips(0.0, &reading());
    assert_eq!(osd.strip_values(Strip::Network), vec![20.0]);
}

#[test]
fn an_idle_sleep_is_not_a_stall_and_a_slow_frame_is() {
    let mut osd = DebugOsd::default();
    osd.ui.sleeping(std::time::Duration::from_secs(1));
    osd.frame(0.0, 8.0, 100.0);
    assert_eq!(osd.ui.stalls, 0);
    osd.ui.sleeping(std::time::Duration::from_millis(16));
    osd.frame(1.0, 8.0, 100.0);
    assert_eq!(osd.ui.stalls, 1);
}

#[cfg(target_os = "linux")]
#[test]
fn the_process_is_read_once_a_second() {
    let mut meter = ProcessMeter::default();
    meter.sample(5.0);
    assert!(meter.reading.rss_kb.unwrap() > 0);
    assert!(!meter.due(5.9));
    assert!(meter.due(6.0));
}

#[test]
fn every_row_and_graph_fits_the_panel_at_tv_4k_and_phone_sizes() {
    let mut osd = DebugOsd::shown_from_start(true);
    osd.first_frame_ms = Some(870);
    osd.frame(0.0, 8.0, 16.6);
    osd.ui.parts(2.0, 3.0, 4.0);
    let lines = osd.lines(Some(&reading()), "12:00").len();
    for (w, h) in [(1920.0, 1080.0), (3840.0, 2160.0), (390.0, 844.0)] {
        let lay = Layout::new(w, h, 0);
        let panel = panel_rect_with(&lay, lines, STRIPS.len());
        let last = tv_app::debug_osd::strip_rects(panel, lines, STRIPS.len() - 1).1;
        assert!(panel.y + panel.h <= lay.h, "{w}x{h}: {panel:?}");
        assert!(last.y + last.h <= panel.y + panel.h, "{w}x{h}: {last:?}");
    }
}

#[test]
fn the_developer_row_starts_the_overlay_shown_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let start = || {
        let mut a = App::stress();
        a.wait_loaded();
        a.load_saved_settings_from(dir.path());
        a
    };
    let mut a = start();
    assert!(!a.debug_osd.shown);
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.4);
    a.go_to_settings_row(Pref::DebugOverlay);
    a.press(Key::Select);
    a.settle(0.05);
    a.persist_to(dir.path());
    assert!(start().debug_osd.shown);
}

#[test]
fn recording_a_frame_costs_under_five_microseconds() {
    const BATCHES: u32 = 100;
    const FRAMES: u32 = 1_000;
    let mut osd = DebugOsd::default();
    let each = (0..BATCHES)
        .map(|batch| {
            let started = Instant::now();
            for i in batch * FRAMES..(batch + 1) * FRAMES {
                let now = f64::from(i) / 60.0;
                osd.frame(now, 8.0, 16.6);
                osd.ui.parts(2.0, 3.0, 4.0);
            }
            started.elapsed().as_secs_f64() * 1e6 / f64::from(FRAMES)
        })
        .fold(f64::INFINITY, f64::min);
    println!("metrics recorder: {each:.3} us a frame");
    assert!(each < 5.0, "{each:.3} us a frame");
}
