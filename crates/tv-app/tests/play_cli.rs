#![cfg(all(target_os = "linux", feature = "desktop"))]

use std::process::Command;

fn tvbench(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_tvbench"))
        .args(args)
        .env("VK_ICD_FILENAMES", "/usr/share/vulkan/icd.d/lvp_icd.json")
        .env("__EGL_VENDOR_LIBRARY_FILENAMES", "/nonexistent")
        .env(
            "TVBENCH_CONFIG_DIR",
            std::env::temp_dir().join(format!("tvb-play-{}", std::process::id())),
        )
        .output()
        .expect("run tvbench")
}

fn clip() -> Option<std::path::PathBuf> {
    let path = std::env::temp_dir().join(format!("tvb-play-clip-{}.mkv", std::process::id()));
    Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x180:r=25:d=1")
        .args(["-c:v", "libx265", "-pix_fmt", "yuv420p10le", "-x265-params"])
        .arg("colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,0):max-cll=0,0:log-level=error")
        .arg(&path)
        .status()
        .ok()?
        .success()
        .then_some(path)
}

#[test]
fn the_play_cli_gives_the_probe_the_alsa_bitstream_output_on_desktop_linux() {
    let dir = std::env::temp_dir().join(format!("tvb-bs-{}", std::process::id()));
    let audio = tv_app::play_cli::audio_route(
        &dir,
        std::sync::Arc::new(tv_core::audio::outputs::ProcOutputs::system()),
        tv_core::audio::host::Host::detect(),
    );
    let probe = tv_app::play_cli::app_probe_options(&dir, false, &audio, None, 0);
    assert!(
        probe.bitstream.is_some(),
        "the probe gets the bitstream output"
    );
    assert!(tv_app::bitstream_output().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unknown_arguments_print_usage_and_exit_non_zero_without_opening_a_window() {
    let out = tvbench(&["--definitely-not-an-option"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage: tvbench"));
    let help = tvbench(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("play check"));
}

#[test]
fn play_check_switches_the_audio_track_mid_run_and_prints_both_routes() {
    let path = std::env::temp_dir().join(format!("tvb-play-two-{}.mkv", std::process::id()));
    let made = Command::new("ffmpeg")
        .args("-hide_banner -loglevel error -y -f lavfi -i".split(' '))
        .arg("testsrc2=s=320x180:r=25:d=3")
        .args("-f lavfi -i sine=440:d=3 -map 0 -map 1 -map 1".split(' '))
        .args("-c:v libx264 -c:a:0 mp2 -c:a:1 ac3".split(' '))
        .arg(&path)
        .status();
    if !made.is_ok_and(|s| s.success()) {
        return;
    }
    let out = tvbench(&[
        "play",
        "check",
        path.to_str().unwrap(),
        "--seconds",
        "2",
        "--null-audio",
        "--software",
        "--switch-audio",
        "next",
        "--json",
    ]);
    let _ = std::fs::remove_file(&path);
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    let switch = &j["audio_switch"];
    assert_eq!(switch["before"]["track"], 0, "{switch}");
    assert_eq!(switch["before"]["codec"], "mp2", "{switch}");
    assert_eq!(switch["after"]["track"], 1, "{switch}");
    assert_eq!(switch["after"]["codec"], "ac3", "{switch}");
    assert_eq!(switch["after"]["route"], "DevicePcm", "{switch}");
    assert!(
        switch["after"]["position_s"].as_f64() > switch["before"]["position_s"].as_f64(),
        "{switch}"
    );
}

#[test]
fn play_caps_json_lists_gpus_decoders_displays_audio_and_the_unread() {
    let out = tvbench(&["play", "caps", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    for key in ["gpus", "video_decoders", "displays", "audio", "unread"] {
        assert!(j.get(key).is_some(), "{key}");
    }
}

#[test]
fn play_check_of_an_hdr10_clip_on_a_masked_device_shows_the_half_float_tone_mapped_path() {
    let Some(clip) = clip() else {
        return;
    };
    let out = tvbench(&[
        "play",
        "check",
        clip.to_str().unwrap(),
        "--seconds",
        "1",
        "--null-audio",
        "--software",
        "--mask-16bit",
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(j["ten_bit_in_half_float_planes"], true, "{j}");
    assert_eq!(j["plan"]["video"]["colour_path"], "TenBitInHalfFloat");
    assert_eq!(j["tone_mapped"], true);
    assert_eq!(j["gpu_validation_errors"].as_array().unwrap().len(), 0);
    assert!(j["video"]["frames_shown"].as_u64().unwrap() > 0, "{j}");
    let surfaces = j["window"]["surfaces"]
        .as_array()
        .unwrap_or_else(|| panic!("{j}"));
    assert_eq!(surfaces.len(), tv_app::surface_plan::window_plans().len());
    for s in surfaces {
        assert!(s["samples"].as_u64().unwrap() > 0, "{s}");
        assert_eq!(s["black_samples"], 0, "{s}");
        assert!(s["mean_picture_luma"].as_f64().unwrap() > 25.0, "{s}");
    }
    let _ = std::fs::remove_file(clip);
}
