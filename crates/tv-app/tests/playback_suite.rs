#![cfg(target_os = "linux")]

use gstreamer::prelude::*;
use std::path::PathBuf;

use tv_app::app::App;
use tv_app::bench::conformance;
use tv_app::bench::options::Options;
use tv_app::bench::run::run_headless;
use tv_app::bench::sysinfo::Roots;
use tv_app::stage::Stage;

fn fixtures() -> Option<PathBuf> {
    let dir = std::env::var("TVBENCH_FIXTURES")
        .unwrap_or_else(|_| "/mnt/data/tmp/tvbench-fixtures".into());
    let cuts = PathBuf::from(dir).join("cuts");
    cuts.is_dir().then_some(cuts)
}

fn roots(dir: &std::path::Path) -> Roots {
    Roots {
        proc: dir.join("proc"),
        sys: dir.join("sys"),
        hdmi_state: dir.join("hdmi-state"),
    }
}

fn software_decoders_only() {
    gstreamer::init().unwrap();
    let registry = gstreamer::Registry::get();
    for name in [
        "nvh264dec",
        "nvh265dec",
        "nvh264sldec",
        "nvh265sldec",
        "vah264dec",
        "vah265dec",
        "vah264lpdec",
        "vah265lpdec",
        "vapostproc",
    ] {
        if let Some(f) = registry.lookup_feature(name) {
            f.set_rank(gstreamer::Rank::NONE);
        }
    }
}

fn play_cut(name: &str, secs: f32) {
    play_cut_with(name, secs, true);
}

const CORRECTNESS_SECS: f32 = 2.0;
const RATE_SECS: f32 = 6.0;

fn play_cut_with(name: &str, secs: f32, software_only: bool) {
    play_cut_judged(name, secs, software_only, false);
}

fn play_cut_judged(name: &str, secs: f32, software_only: bool, judge_rate: bool) {
    let Some(cuts) = fixtures() else {
        eprintln!("no fixtures, skipping {name}");
        return;
    };
    let cut = cuts.join(name);
    if !cut.is_file() {
        eprintln!("{name} is not in the fixtures, skipping");
        return;
    }
    tv_app::audio_sink::use_fake();
    if software_only {
        software_decoders_only();
    }
    let out = tempfile::tempdir().unwrap();
    let opts = Options {
        scenario: "conformance".into(),
        item: Some(cut.display().to_string()),
        play_secs: Some(secs),
        refresh_hz: Some(60.0),
        ..Options::default()
    };
    let mut stage = Stage::new().unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    let result = run_headless(
        &opts,
        app,
        &mut stage,
        (640, 360),
        out.path(),
        roots(out.path()),
    );
    let json = tv_app::bench::record::last_run(out.path())
        .unwrap_or_else(|| panic!("{name}: no result file, run said {:?}", result.err()));
    let row = conformance::judge_file(&json).unwrap();
    eprintln!("{}", conformance::table(std::slice::from_ref(&row)));
    if software_only {
        let hard: Vec<_> = row
            .problems
            .iter()
            .filter(|p| judge_rate || !p.starts_with("decoded "))
            .collect();
        assert!(hard.is_empty(), "{name}: {}", row.verdict());
        assert!(row.decoded_fps > 0.0, "{name}: no frame decoded");
    } else {
        let hard: Vec<_> = row
            .problems
            .iter()
            .filter(|p| !p.starts_with("decoded "))
            .collect();
        assert!(hard.is_empty(), "{name}: {hard:?}");
        assert!(row.decoded_fps > 0.0, "{name}: no frame decoded");
    }
    if !software_only {
        return;
    }
    assert!(
        row.decoder.starts_with("avdec_") && !row.hardware,
        "{name}: expected a software decoder, got {} hardware {}",
        row.decoder,
        row.hardware
    );
}

#[test]
#[ignore = "real GPU decoders, run with the slow profile"]
fn a_hardware_decoder_on_this_desktop_plays_or_the_suite_fails() {
    for cut in ["bbb_h264_1080p_aac.mp4", "tos_hevc10_4k_aac.mkv"] {
        play_cut_with(cut, 8.0, false);
    }
}

#[test]
fn h264_1080p_aac_in_mp4_plays() {
    play_cut("bbb_h264_1080p_aac.mp4", CORRECTNESS_SECS);
}

#[test]
fn h264_1080p_ac3_in_mkv_plays() {
    play_cut("bbb_h264_1080p_ac3.mkv", CORRECTNESS_SECS);
}

#[test]
fn hevc_8bit_1080p_aac_in_mp4_plays() {
    play_cut("bbb_hevc8_1080p_aac.mp4", CORRECTNESS_SECS);
}

#[test]
fn h264_4k_aac_in_mp4_plays() {
    play_cut("tos_h264_4k_aac.mp4", CORRECTNESS_SECS);
}

#[test]
fn hevc_8bit_4k_ac3_in_mkv_plays() {
    play_cut("tos_hevc8_4k_ac3.mkv", CORRECTNESS_SECS);
}

#[test]
fn hevc_10bit_4k_aac_in_mkv_plays() {
    play_cut("tos_hevc10_4k_aac.mkv", CORRECTNESS_SECS);
}

#[test]
#[ignore = "decode rate against wall time, run with the slow profile on an idle machine"]
fn software_decoders_keep_the_source_rate() {
    for cut in [
        "bbb_h264_1080p_aac.mp4",
        "bbb_h264_1080p_ac3.mkv",
        "bbb_hevc8_1080p_aac.mp4",
        "tos_h264_4k_aac.mp4",
        "tos_hevc8_4k_ac3.mkv",
        "tos_hevc10_4k_aac.mkv",
    ] {
        play_cut_judged(cut, RATE_SECS, true, true);
    }
}

#[test]
fn an_hls_rendition_plays() {
    let Some(cuts) = fixtures() else {
        eprintln!("no fixtures, skipping hls");
        return;
    };
    let playlist = cuts.join("bbb_hls").join("index.m3u8");
    if !playlist.is_file() {
        eprintln!("no hls cut, skipping");
        return;
    }
    tv_app::audio_sink::use_fake();
    let gpu = {
        let stage = Stage::new().unwrap();
        stage.r.gpu.clone()
    };
    let mut p = tv_app::lumina_player::LuminaPlayer::new(gpu, glass_bench_render::SCENE_FORMAT);
    use tv_app::player::{Player, PlayerEvent};
    p.start(&format!("file://{}", playlist.display()), 0)
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
    let mut position = 0.0f64;
    let mut failed = None;
    while std::time::Instant::now() < deadline && position < 2.0 && failed.is_none() {
        for e in p.poll() {
            match e {
                PlayerEvent::Position(t) => position = position.max(t),
                PlayerEvent::Failed(m) => failed = Some(m),
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    assert!(failed.is_none(), "{failed:?}");
    assert!(position >= 2.0, "position stayed at {position}");
    assert!(p.has_frame());
    assert!(p.counters().frames_decoded > 0);
    p.stop();
}
