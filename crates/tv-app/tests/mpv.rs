use std::process::Command;
use std::time::{Duration, Instant};

use tv_app::player::{MpvIpc, Player, PlayerEvent, Track, mpv_available};

fn make_video(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tvb-{name}-{}.mp4", std::process::id()));
    let ok = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=12:size=320x180:rate=24",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=12"])
        .args(["-f", "lavfi", "-i", "sine=frequency=660:duration=12"])
        .args([
            "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264",
        ])
        .args(["-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .args([
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:1",
            "language=jpn",
        ])
        .arg(&p)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "ffmpeg is needed to generate the test video");
    p
}

fn collect(p: &mut MpvIpc, until: impl Fn(&[PlayerEvent]) -> bool, secs: u64) -> Vec<PlayerEvent> {
    let mut all = Vec::new();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(secs) {
        all.extend(p.poll());
        if until(&all) {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    all
}

fn headless() -> Vec<String> {
    ["--vo=null", "--ao=null", "--no-config", "--hwdec=no"]
        .map(String::from)
        .to_vec()
}

fn audio_tracks(ev: &[PlayerEvent]) -> Vec<Track> {
    ev.iter()
        .rev()
        .find_map(|e| match e {
            PlayerEvent::Tracks(t) if t.iter().filter(|x| x.kind == "audio").count() == 2 => {
                Some(t.clone())
            }
            _ => None,
        })
        .map(|t| t.into_iter().filter(|x| x.kind == "audio").collect())
        .unwrap_or_default()
}

fn has_position_at_least(ev: &[PlayerEvent], secs: f64) -> bool {
    ev.iter()
        .any(|e| matches!(e, PlayerEvent::Position(t) if *t >= secs))
}

#[test]
fn mpv_plays_from_the_resume_position_and_reports_position_and_tracks() {
    if !mpv_available() {
        eprintln!("skipped: mpv is not installed");
        return;
    }
    let video = make_video("resume");
    let mut p = MpvIpc::with_args(headless());
    p.start(video.to_str().unwrap(), 6).unwrap();
    let ev = collect(
        &mut p,
        |e| has_position_at_least(e, 6.0) && audio_tracks(e).len() == 2,
        15,
    );
    let first = ev.iter().find_map(|e| {
        if let PlayerEvent::Position(t) = e {
            Some(*t)
        } else {
            None
        }
    });
    assert!(
        first.unwrap_or(0.0) >= 5.5,
        "started at the resume position, got {first:?}"
    );
    let audio = audio_tracks(&ev);
    assert_eq!(audio.len(), 2);
    assert!(audio.iter().any(|t| t.lang.as_deref() == Some("jpn")));
    p.stop();
    assert!(!p.is_running());
    let _ = std::fs::remove_file(video);
}

#[test]
fn mpv_obeys_pause_seek_and_audio_pick_and_reports_the_end() {
    if !mpv_available() {
        return;
    }
    let video = make_video("control");
    let mut p = MpvIpc::with_args(headless());
    p.start(video.to_str().unwrap(), 0).unwrap();
    let ev = collect(&mut p, |e| audio_tracks(e).len() == 2, 15);
    let jpn = audio_tracks(&ev)
        .iter()
        .find(|t| t.lang.as_deref() == Some("jpn"))
        .expect("japanese track")
        .id;
    p.set_audio(jpn);
    let ev = collect(
        &mut p,
        |e| audio_tracks(e).iter().any(|t| t.id == jpn && t.selected),
        8,
    );
    assert!(
        audio_tracks(&ev).iter().any(|t| t.id == jpn && t.selected),
        "mpv confirmed the audio switch"
    );

    p.toggle_pause();
    let ev = collect(
        &mut p,
        |e| e.iter().any(|x| matches!(x, PlayerEvent::Paused(true))),
        5,
    );
    assert!(ev.iter().any(|x| matches!(x, PlayerEvent::Paused(true))));
    p.toggle_pause();

    p.seek(8.0);
    let ev = collect(&mut p, |e| has_position_at_least(e, 7.0), 8);
    assert!(has_position_at_least(&ev, 7.0), "seek moved the position");

    let ev = collect(
        &mut p,
        |e| e.iter().any(|x| matches!(x, PlayerEvent::Ended { .. })),
        20,
    );
    assert!(
        ev.iter()
            .any(|x| matches!(x, PlayerEvent::Ended { finished: true })),
        "mpv reported end of file: {ev:?}"
    );
    p.stop();
    let _ = std::fs::remove_file(video);
}

#[test]
fn a_missing_binary_is_a_clear_error() {
    let mut p = MpvIpc::with_args(Vec::new());
    p.set_binary("tvbench-no-such-player");
    let err = p.start("/nonexistent.mp4", 0).unwrap_err();
    assert!(err.contains("not installed"), "{err}");
}
