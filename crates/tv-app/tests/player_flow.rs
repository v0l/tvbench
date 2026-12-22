use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::overlay::{Chip, Focus, Menu};
use tv_app::player::{ChapterMark, PlayerEvent, Track};
use tv_app::scenes::{SIZES, rect_violations, violations};
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_core::geom::Rect;
use tv_core::input::{Button, Event, Point, TouchPhase};
use tv_core::media::MediaId;
use tv_core::playback::{Segment, SegmentKind};

const DURATION: f64 = 600.0;

#[test]
fn a_platform_with_no_player_says_so_instead_of_pretending_to_play() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_unavailable_player(tv_app::player::NO_ANDROID_PLAYER);
    app.start_playback_for_scene(MediaId::new("demo", "movie-1"));
    app.wait_loaded();
    frame(&mut app, &mut st, 1920.0, 1080.0, 3);
    assert_eq!(app.playback_phase(), None, "the player screen stayed open");
    assert!(
        app.failure_text()
            .contains(tv_app::player::NO_ANDROID_PLAYER),
        "shown: {:?}",
        app.failure_text()
    );
}

fn tracks() -> Vec<Track> {
    let mut out = Vec::new();
    for (i, lang) in ["English", "Japanese"].iter().enumerate() {
        let mut t = Track::new(i as i64, "audio");
        t.lang = Some((*lang).to_string());
        t.selected = i == 0;
        t.default = i == 0;
        out.push(t);
    }
    let mut t = Track::new(0, "sub");
    t.lang = Some("English".into());
    out.push(t);
    out
}

fn start(id: &str, w: f32, h: f32) -> (App, Stage) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    app.use_fake_player();
    app.start_playback_for_scene(MediaId::new("demo", id));
    app.wait_loaded();
    app.set_video_live(true);
    app.fake_event(PlayerEvent::Duration(DURATION));
    app.fake_event(PlayerEvent::Position(2.0));
    app.fake_event(PlayerEvent::Tracks(tracks()));
    app.fake_event(PlayerEvent::Chapters(vec![
        ChapterMark {
            start_secs: 0.0,
            title: Some("Intro".into()),
        },
        ChapterMark {
            start_secs: 30.0,
            title: Some("Main".into()),
        },
        ChapterMark {
            start_secs: 500.0,
            title: Some("Credits".into()),
        },
    ]));
    frame(&mut app, &mut st, w, h, 3);
    (app, st)
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        app.settle(0.1);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
}

fn keys(app: &mut App, st: &mut Stage, w: f32, h: f32, ks: &[Key]) {
    for k in ks {
        app.press(*k);
        frame(app, st, w, h, 1);
    }
}

fn position(app: &mut App, st: &mut Stage, w: f32, h: f32, secs: f64) {
    app.fake_event(PlayerEvent::Position(secs));
    frame(app, st, w, h, 2);
}

fn window_rect(app: &App, r: Rect) -> Rect {
    let lay = app.env.layout;
    let map = |x: f32, y: f32| {
        let (mut x, mut y) = (x, y);
        if lay.overscan > 0.0 {
            let k = lay.content_scale();
            x = lay.w * 0.5 + (x - lay.w * 0.5) * k;
            y = lay.h * 0.5 + (y - lay.h * 0.5) * k;
        }
        (x * lay.scale, y * lay.scale)
    };
    let a = map(r.x, r.y);
    let b = map(r.right(), r.bottom());
    Rect::new(a.0, a.1, b.0 - a.0, b.1 - a.1)
}

fn click_rect(app: &mut App, r: Rect) {
    let c = window_rect(app, r).center();
    app.input(Event::PointerMoved(Point { x: c.0, y: c.1 }));
    app.settle(0.05);
    app.input(Event::PointerMoved(Point {
        x: c.0 + 1.0,
        y: c.1,
    }));
    for down in [true, false] {
        app.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
}

fn chip_index(app: &App, chip: Chip) -> usize {
    tv_app::controls::chips_for(app.playback.session.as_ref().unwrap())
        .iter()
        .position(|c| *c == chip)
        .unwrap_or_else(|| panic!("no {chip:?} chip"))
}

fn open_chip(app: &mut App, st: &mut Stage, w: f32, h: f32, chip: Chip) {
    if matches!(app.controls.overlay.focus, Focus::Seek | Focus::Menu(..)) {
        keys(app, st, w, h, &[Key::Back]);
    }
    if !matches!(app.controls.overlay.focus, Focus::Bar(_)) {
        keys(app, st, w, h, &[Key::Up]);
    }
    if matches!(app.controls.overlay.focus, Focus::Seek) {
        keys(app, st, w, h, &[Key::Down]);
    }
    let want = chip_index(app, chip);
    for _ in 0..30 {
        if app.controls.overlay.focus == Focus::Bar(want) {
            break;
        }
        keys(app, st, w, h, &[Key::Right]);
    }
    assert_eq!(app.controls.overlay.focus, Focus::Bar(want));
    keys(app, st, w, h, &[Key::Select]);
}

fn actions(app: &App) -> Vec<String> {
    app.fake_actions()
}

fn assert_no_violations(app: &mut App, st: &mut Stage, w: f32, h: f32, what: &str) {
    frame(app, st, w, h, 4);
    let p = app.paint(st, w, h);
    let boxes = st.r.measured_text_boxes(&p);
    let rects: Vec<Rect> = p.panel_rects().into_iter().filter(|r| r.w > 14.0).collect();
    let mut found = violations(&boxes, w, h, h);
    found.extend(rect_violations(&boxes, &rects, w, h, h));
    assert!(found.is_empty(), "{what} at {w}x{h}: {found:?}");
}

#[test]
fn the_movie_flow_works_at_every_size_through_the_real_key_path() {
    for (w, h) in SIZES {
        let (mut app, mut st) = start("movie-1", w, h);

        keys(&mut app, &mut st, w, h, &[Key::Up]);
        assert!(app.controls.overlay.visible());
        assert_no_violations(&mut app, &mut st, w, h, "bar");

        keys(&mut app, &mut st, w, h, &[Key::Up, Key::Right, Key::Right]);
        assert_eq!(app.controls.overlay.focus, Focus::Seek);
        assert!(app.controls.overlay.scrub.is_some());
        keys(&mut app, &mut st, w, h, &[Key::Select]);
        assert!(
            actions(&app).iter().any(|a| a.starts_with("seek_to")),
            "{:?}",
            actions(&app)
        );

        open_chip(&mut app, &mut st, w, h, Chip::Audio);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Audio, _)
        ));
        assert_no_violations(&mut app, &mut st, w, h, "audio menu");
        keys(&mut app, &mut st, w, h, &[Key::Down, Key::Select]);
        assert!(actions(&app).iter().any(|a| a.starts_with("audio ")));

        open_chip(&mut app, &mut st, w, h, Chip::Subtitles);
        assert_no_violations(&mut app, &mut st, w, h, "subtitle menu");
        keys(&mut app, &mut st, w, h, &[Key::Down, Key::Select]);

        open_chip(&mut app, &mut st, w, h, Chip::Quality);
        assert_no_violations(&mut app, &mut st, w, h, "quality menu");
        keys(&mut app, &mut st, w, h, &[Key::Back]);

        open_chip(&mut app, &mut st, w, h, Chip::Info);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Chapters, _)
        ));
        assert_no_violations(&mut app, &mut st, w, h, "chapters menu");
        keys(&mut app, &mut st, w, h, &[Key::Down, Key::Select]);
        let jumps: Vec<_> = actions(&app)
            .into_iter()
            .filter(|a| a.starts_with("seek_to"))
            .collect();
        assert!(
            jumps.last().unwrap().ends_with("seek_to 30"),
            "chapter jump at {w}x{h}: {jumps:?}"
        );
    }
}

#[test]
fn the_one_info_chip_opens_both_sections_by_key_pointer_and_touch_and_back_returns_to_it() {
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let (mut app, mut st) = start("movie-1", w, h);
        let info = chip_index(&app, Chip::Info);

        open_chip(&mut app, &mut st, w, h, Chip::Info);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Chapters, _)
        ));
        assert_eq!(app.player_hits.tabs.len(), 2, "{w}x{h}");
        keys(&mut app, &mut st, w, h, &[Key::Up, Key::Right, Key::Down]);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Stats, _)
        ));
        frame(&mut app, &mut st, w, h, 12);
        assert!(
            app.controls
                .info
                .as_ref()
                .unwrap()
                .value_in("Video", "Decoder")
                .is_some()
        );
        assert_no_violations(&mut app, &mut st, w, h, "playback tab");
        keys(&mut app, &mut st, w, h, &[Key::Back]);
        assert_eq!(
            app.controls.overlay.focus,
            Focus::Hidden,
            "key Back at {w}x{h}"
        );

        let chip = app.player_hits.chips[info].1;
        click_rect(&mut app, chip);
        frame(&mut app, &mut st, w, h, 2);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Chapters, _)
        ));
        let playback = app
            .player_hits
            .tabs
            .iter()
            .find(|(m, _)| *m == Menu::Stats)
            .unwrap()
            .1;
        click_rect(&mut app, playback);
        frame(&mut app, &mut st, w, h, 2);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Stats, _)
        ));
        let chapters = app
            .player_hits
            .tabs
            .iter()
            .find(|(m, _)| *m == Menu::Chapters)
            .unwrap()
            .1;
        click_rect(&mut app, chapters);
        frame(&mut app, &mut st, w, h, 2);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Chapters, _)
        ));
        app.press(Key::Back);
        frame(&mut app, &mut st, w, h, 2);
        assert_eq!(
            app.controls.overlay.focus,
            Focus::Hidden,
            "pointer Back at {w}x{h}"
        );

        let tap = |app: &mut App, r: Rect, id: u64| {
            let c = window_rect(app, r).center();
            let at = Point { x: c.0, y: c.1 };
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                app.input(Event::Touch { id, phase, at });
            }
        };
        app.press(Key::Up);
        frame(&mut app, &mut st, w, h, 2);
        let chip = app.player_hits.chips[info].1;
        tap(&mut app, chip, 1);
        frame(&mut app, &mut st, w, h, 2);
        assert!(
            matches!(app.controls.overlay.focus, Focus::Menu(Menu::Chapters, _)),
            "touch at {w}x{h}: {:?}",
            app.controls.overlay.focus
        );
        let playback = app
            .player_hits
            .tabs
            .iter()
            .find(|(m, _)| *m == Menu::Stats)
            .unwrap()
            .1;
        tap(&mut app, playback, 2);
        frame(&mut app, &mut st, w, h, 2);
        assert!(matches!(
            app.controls.overlay.focus,
            Focus::Menu(Menu::Stats, _)
        ));
        let outside = Rect::new(2.0, 2.0, 4.0, 4.0);
        tap(&mut app, outside, 3);
        frame(&mut app, &mut st, w, h, 2);
        assert_eq!(
            app.controls.overlay.focus,
            Focus::Hidden,
            "touch outside at {w}x{h}"
        );
    }
}

#[test]
fn the_episode_flow_works_at_every_size_with_skip_intro_countdown_and_autoplay() {
    for (w, h) in SIZES {
        let (mut app, mut st) = start("show-1-s1e1", w, h);
        app.playback_set_segments(vec![Segment {
            kind: SegmentKind::Intro,
            start_secs: 0.0,
            end_secs: 30.0,
        }]);
        position(&mut app, &mut st, w, h, 5.0);
        keys(&mut app, &mut st, w, h, &[Key::Up]);
        let skip = app.player_hits.skip.expect("skip intro card at 5 s");
        let win = window_rect(&app, skip);
        assert!(
            win.x >= 0.0 && win.right() <= w + 1.0,
            "skip card inside {w}x{h}: {win:?}"
        );
        assert_no_violations(&mut app, &mut st, w, h, "skip intro");
        let skip = app.player_hits.skip.expect("skip card still shown");
        click_rect(&mut app, skip);
        frame(&mut app, &mut st, w, h, 2);
        assert!(
            actions(&app)
                .last()
                .is_some_and(|a| a.ends_with("seek_to 30")),
            "{w}x{h} {:?} focus {:?}",
            actions(&app),
            app.controls.overlay.focus
        );

        position(&mut app, &mut st, w, h, DURATION - 12.0);
        let card = app.player_hits.card.expect("next episode card");
        let win = window_rect(&app, card);
        assert!(
            win.right() <= w + 1.0 && win.y >= 0.0,
            "card inside {w}x{h}: {win:?}"
        );
        assert_no_violations(&mut app, &mut st, w, h, "next episode card");
        let started = app.fake_started().len();
        let t0 = std::time::Instant::now();
        let deadline = t0 + std::time::Duration::from_secs(30);
        let mut i = 0u64;
        while std::time::Instant::now() < deadline {
            position(&mut app, &mut st, w, h, DURATION - 2.0);
            let now = t0 + std::time::Duration::from_secs(i * 2);
            i += 1;
            app.playback.tick_at(&app.env.data, now);
            frame(&mut app, &mut st, w, h, 2);
            if app.fake_started().len() > started {
                break;
            }
        }
        assert!(
            app.fake_started().len() > started,
            "autoplay never started the next episode at {w}x{h}"
        );
    }
}

#[test]
fn skip_credits_shows_for_a_movie_and_seeks_past_them_at_every_size() {
    for (w, h) in SIZES {
        let (mut app, mut st) = start("movie-1", w, h);
        app.playback_set_segments(vec![Segment {
            kind: SegmentKind::Credits,
            start_secs: 500.0,
            end_secs: DURATION,
        }]);
        position(&mut app, &mut st, w, h, 520.0);
        keys(&mut app, &mut st, w, h, &[Key::Up]);
        let skip = app.player_hits.skip.expect("skip credits card");
        let win = window_rect(&app, skip);
        assert!(win.right() <= w + 1.0 && win.bottom() <= h + 1.0, "{win:?}");
        assert_no_violations(&mut app, &mut st, w, h, "skip credits");
        let skip = app.player_hits.skip.expect("skip card still shown");
        click_rect(&mut app, skip);
        frame(&mut app, &mut st, w, h, 2);
        assert!(
            actions(&app)
                .last()
                .is_some_and(|a| a.ends_with("seek_to 600")),
            "{w}x{h} {:?} focus {:?}",
            actions(&app),
            app.controls.overlay.focus
        );
    }
}
