use std::process::{Child, Command, Stdio};
use std::time::Duration;

use lumina_video_core::audio_output::{find_output_id, play_test_tone};

use super::null_sink::NullSink;

fn record(sink: &str, path: &std::path::Path, secs: u64) -> Child {
    let child = Command::new("timeout")
        .arg(secs.to_string())
        .args([
            "pw-record",
            "--target",
            sink,
            "-P",
            "stream.capture.sink=true",
        ])
        .args(["--rate", "48000", "--channels", "2", "--format", "s16"])
        .arg(path)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(800));
    child
}

fn rms(path: &std::path::Path) -> f64 {
    let bytes = std::fs::read(path).unwrap_or_default();
    let data = bytes.get(44..).unwrap_or(&[]);
    let samples: Vec<f64> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| i16::from_le_bytes(*c) as f64)
        .collect();
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).sqrt()
}

fn peak(path: &std::path::Path) -> f64 {
    let bytes = std::fs::read(path).unwrap_or_default();
    bytes
        .get(44..)
        .unwrap_or(&[])
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| (i16::from_le_bytes(*c) as f64).abs())
        .fold(0.0, f64::max)
}

#[test]
fn a_named_sink_target_puts_a_tone_on_the_null_sink_monitor() {
    let Some(sink) = NullSink::create("tone") else {
        eprintln!("no PipeWire here, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let silent = dir.path().join("silent.wav");
    let mut r = record(&sink.name, &silent, 3);
    r.wait().unwrap();
    let floor = rms(&silent).max(peak(&silent));

    let tone = dir.path().join("tone.wav");
    let mut r = record(&sink.name, &tone, 4);
    let id = find_output_id(&sink.name);
    let played = play_test_tone(id.as_deref(), &Default::default());
    r.wait().unwrap();
    eprintln!(
        "baseline rms {} peak {} tone rms {} peak {} result {played:?}",
        rms(&silent),
        peak(&silent),
        rms(&tone),
        peak(&tone)
    );
    assert_eq!(played, Ok(()));
    assert!(
        rms(&tone) > floor * 10.0 + 100.0,
        "tone rms {} is not above the silent baseline {floor}",
        rms(&tone)
    );
}

#[test]
fn a_sink_that_does_not_exist_reports_the_error_text() {
    let result = play_test_tone(
        Some("alsa:plughw:CARD=nosuchcard,DEV=0"),
        &Default::default(),
    );
    assert!(result.is_err(), "{result:?}");
}
