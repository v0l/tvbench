use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use lumina_video_core::audio_output::{find_output_id, play_test_tone};

const SINK: &str = "tvb-proof-null";

struct NullSink(Child);

impl NullSink {
    fn create() -> Option<NullSink> {
        let mut cli = Command::new("pw-cli")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let line = format!(
            "create-node adapter {{ factory.name=support.null-audio-sink node.name={SINK} media.class=Audio/Sink object.linger=false audio.position=[FL FR] }}\n"
        );
        cli.stdin.as_mut()?.write_all(line.as_bytes()).ok()?;
        std::thread::sleep(Duration::from_millis(1500));
        let dump = Command::new("pw-dump").output().ok()?;
        String::from_utf8_lossy(&dump.stdout)
            .contains(SINK)
            .then_some(NullSink(cli))
    }
}

impl Drop for NullSink {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn record(path: &std::path::Path, secs: u64) -> Child {
    let child = Command::new("timeout")
        .arg(secs.to_string())
        .args([
            "pw-record",
            "--target",
            SINK,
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
    let Some(_sink) = NullSink::create() else {
        eprintln!("no PipeWire here, skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let silent = dir.path().join("silent.wav");
    let mut r = record(&silent, 3);
    r.wait().unwrap();
    let floor = rms(&silent).max(peak(&silent));

    let tone = dir.path().join("tone.wav");
    let mut r = record(&tone, 4);
    let id = find_output_id(SINK);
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
