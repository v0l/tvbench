use std::sync::Arc;

use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Event, Point};
use glass_bench_render::Gpu;
use lumina_video_core::player_api::{ChapterMark, PlayerEvent, Track};
use tv_app::app::App;
use tv_app::overlay::{Focus, Menu};
use tv_app::stage::Stage;
use tv_core::media::MediaId;

const W: f32 = 1280.0;
const H: f32 = 480.0;

fn lists(m: Menu) -> bool {
    match m {
        Menu::Audio | Menu::Subtitles | Menu::Quality | Menu::Speed | Menu::Aspect => true,
        Menu::Chapters | Menu::Stats => true,
        Menu::Info => false,
        Menu::Programme => false,
    }
}

fn tracks(kind: &str, n: i64) -> Vec<Track> {
    (0..n)
        .map(|i| {
            let mut t = Track::new(i, kind);
            t.lang = Some(format!("Language {i}"));
            t.codec = Some("aac".into());
            t.selected = i == 0;
            t
        })
        .collect()
}

fn playing() -> (App, Stage) {
    let st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.wait_loaded();
    a.use_fake_player();
    a.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    a.wait_loaded();
    a.set_video_live(true);
    a.playback.session.as_mut().unwrap().live = false;
    a.fake_event(PlayerEvent::Duration(3600.0));
    a.fake_event(PlayerEvent::Position(2.0));
    let mut all = tracks("audio", 14);
    all.extend(tracks("sub", 14));
    a.fake_event(PlayerEvent::Tracks(all));
    a.playback.session.as_mut().unwrap().chapters = (0..20)
        .map(|i| ChapterMark {
            start_secs: i as f64 * 120.0,
            title: Some(format!("Chapter {i}")),
        })
        .collect();
    (a, st)
}

fn with_quality(a: &mut App) {
    use tv_core::playback::{PlayMethod, QualityOption, QualityOptions, StreamInfo};
    let current = StreamInfo {
        container: None,
        video_codec: None,
        audio_codec: None,
        width: None,
        height: None,
        bitrate: None,
        method: PlayMethod::DirectPlay,
        reason: None,
        colour: None,
        video_profile: None,
        video_level: None,
        frame_rate: None,
        bit_depth: None,
    };
    a.playback.session.as_mut().unwrap().quality = Some(QualityOptions {
        options: (0..12)
            .map(|i| QualityOption {
                id: format!("q{i}"),
                label: format!("Quality {i}"),
                max_bitrate: Some(1_000_000 * (i + 1)),
                width: None,
                height: None,
                direct: i == 0,
            })
            .collect(),
        current,
        selected: "q0".into(),
        can_transcode: true,
    });
}

fn frames(a: &mut App, st: &mut Stage, n: usize) {
    for _ in 0..n {
        a.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, W, H);
    }
}

fn rows(a: &App) -> Vec<Rect> {
    a.player_hits.menu.iter().map(|(_, r)| *r).collect()
}

fn walk(menu: Menu) -> Result<usize, String> {
    let (mut a, mut st) = playing();
    with_quality(&mut a);
    frames(&mut a, &mut st, 4);
    a.controls.overlay.idle = 0.0;
    a.controls.overlay.focus = Focus::Menu(menu, 0);
    frames(&mut a, &mut st, 8);
    let before = rows(&a);
    if before.len() < 2 {
        return Err(format!(
            "{menu:?}: fewer than two rows on screen ({})",
            before.len()
        ));
    }
    let lay = tv_app::layout::Layout::new(W, H, 0);
    let at = |r: &Rect| Point {
        x: (r.x + r.w * 0.5) * lay.scale,
        y: (r.y + r.h * 0.5) * lay.scale,
    };
    let first_row_y = before[0].y;
    for r in before.iter().chain(before.iter().rev()) {
        a.input(Event::PointerMoved(at(r)));
        frames(&mut a, &mut st, 3);
        a.controls.overlay.idle = 0.0;
        let now = rows(&a);
        if now.first().map(|r| r.y) != Some(first_row_y) {
            return Err(format!(
                "{menu:?}: the list moved on hover, first row {first_row_y} became {:?}",
                now.first()
            ));
        }
    }
    Ok(before.len())
}

#[test]
fn hovering_never_scrolls_any_player_menu() {
    let menus = [
        Menu::Audio,
        Menu::Subtitles,
        Menu::Quality,
        Menu::Speed,
        Menu::Aspect,
        Menu::Chapters,
        Menu::Info,
        Menu::Stats,
        Menu::Programme,
    ];
    let mut failures = Vec::new();
    let mut walked = Vec::new();
    for m in menus {
        if !lists(m) {
            continue;
        }
        match walk(m) {
            Ok(n) => walked.push((m, n)),
            Err(e) => failures.push(e),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert_eq!(walked.len(), 7, "{walked:?}");
}
