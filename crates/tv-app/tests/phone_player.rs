#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::geom::Rect;
use glass_bench_core::input::TouchPhase;
use glass_bench_core::scale::MIN_TOUCH_DP;
use phone::{PHONES, Phone};
use tv_app::overlay::Chip;
use tv_app::overlay_view::PlayerHits;
use tv_app::scenes::{PlayerState, enter_player, violations};

const TV: (f32, f32, f32, [f32; 4]) = (1280.0, 800.0, 1.0, [0.0; 4]);

fn k(p: &Phone) -> f32 {
    p.density / p.app.env.layout.scale
}

fn dp_rect(p: &Phone, r: Rect) -> Rect {
    let k = k(p);
    Rect::new(r.x / k, r.y / k, r.w / k, r.h / k)
}

fn hits(p: &Phone) -> &PlayerHits {
    &p.app.player_hits
}

fn chip(p: &Phone, chip: Chip) -> Rect {
    dp_rect(
        p,
        hits(p)
            .chips
            .iter()
            .find(|(c, _)| *c == chip)
            .unwrap_or_else(|| panic!("no {chip:?} chip"))
            .1,
    )
}

fn open(at: (f32, f32, f32, [f32; 4]), state: PlayerState) -> Phone {
    let (w, h, density, safe) = at;
    let mut p = Phone::new(w, h, density, safe);
    enter_player(&mut p.app, state).unwrap();
    p.frames(8);
    p
}

fn tap_at(p: &mut Phone, x: f32, y: f32) {
    p.touch(TouchPhase::Started, x, y);
    p.touch(TouchPhase::Ended, x, y);
    p.frames(3);
}

fn short_tap(p: &mut Phone, x: f32, y: f32) {
    p.touch(TouchPhase::Started, x, y);
    p.touch(TouchPhase::Ended, x, y);
}

#[test]
fn the_phone_player_bar_is_touch_sized_and_inside_the_safe_area() {
    for at in [PHONES[0], PHONES[1], PHONES[2], PHONES[3]] {
        let (w, h, density, safe) = at;
        let p = open(at, PlayerState::Bar);
        let bar = dp_rect(&p, hits(&p).bar.expect("bar painted"));
        assert!(bar.x >= safe[0] - 0.5, "{w}x{h} bar {bar:?} under left inset");
        assert!(
            bar.right() <= (w / density) - safe[2] + 0.5,
            "{w}x{h} bar {bar:?} past right inset"
        );
        assert!(
            bar.bottom() <= h / density - safe[3] + 0.5,
            "{w}x{h} bar {bar:?} under bottom inset"
        );
        let seek = dp_rect(&p, hits(&p).seek.expect("seek row painted"));
        assert!(seek.h >= MIN_TOUCH_DP, "{w}x{h} seek row {seek:?}");
        let knob = dp_rect(&p, hits(&p).knob.expect("handle painted"));
        assert!(
            knob.w >= 16.0 && knob.h >= 16.0,
            "{w}x{h} handle {knob:?} too small to grab"
        );
        for (c, r) in &hits(&p).chips {
            let r = dp_rect(&p, *r);
            assert!(
                r.w >= MIN_TOUCH_DP - 0.5 && r.h >= MIN_TOUCH_DP - 0.5,
                "{w}x{h} {c:?} chip {r:?} under {MIN_TOUCH_DP} dp"
            );
            assert!(
                r.x >= safe[0] - 0.5 && r.bottom() <= h / density - safe[3] + 0.5,
                "{w}x{h} {c:?} chip {r:?} outside the safe area"
            );
        }
        assert!(!hits(&p).chips.is_empty(), "{w}x{h} no chips");
    }
}

#[test]
fn portrait_wraps_the_chips_and_landscape_lays_them_out_from_the_aspect() {
    let portrait = open(PHONES[0], PlayerState::Bar);
    let rows = |p: &Phone| {
        let ys: Vec<i32> = hits(p)
            .chips
            .iter()
            .map(|(_, r)| dp_rect(p, *r).y.round() as i32)
            .collect();
        let mut uniq = ys.clone();
        uniq.sort();
        uniq.dedup();
        uniq.len()
    };
    assert!(rows(&portrait) >= 2, "portrait chips in one row");
    let landscape = open(PHONES[3], PlayerState::Bar);
    assert_eq!(rows(&landscape), 1, "landscape chips wrap");
    let pb = dp_rect(&landscape, hits(&landscape).bar.unwrap());
    assert!(
        pb.h < 390.0 / 2.0,
        "landscape bar {pb:?} takes half the height"
    );
    let tv = open(TV, PlayerState::Bar);
    let tv_bar = hits(&tv).bar.unwrap();
    assert!(
        tv_bar.w > 900.0,
        "the tv player keeps its wide bar: {tv_bar:?}"
    );
}

#[test]
fn a_tap_toggles_the_controls_without_pausing() {
    let mut p = open(PHONES[0], PlayerState::BarHidden);
    assert!(!p.app.controls.overlay.visible());
    let before = p.app.fake_actions().len();
    tap_at(&mut p, 195.0, 300.0);
    assert!(p.app.controls.overlay.visible(), "tap did not show controls");
    assert!(
        !p.app
            .fake_actions()
            .iter()
            .any(|a| a.contains("pause")),
        "{:?}",
        p.app.fake_actions()
    );
    assert!(p.app.fake_actions().len() == before);
    p.frames(12);
    tap_at(&mut p, 195.0, 300.0);
    assert!(!p.app.controls.overlay.visible(), "tap did not hide controls");
}

#[test]
fn a_tap_on_a_chip_acts_on_it() {
    let mut p = open(PHONES[0], PlayerState::Bar);
    let pause = chip(&p, Chip::PlayPause);
    let (x, y) = pause.center();
    tap_at(&mut p, x, y);
    assert!(
        p.app.fake_actions().iter().any(|a| a.contains("pause")),
        "{:?}",
        p.app.fake_actions()
    );
}

#[test]
fn a_drag_on_the_seek_bar_scrubs_and_release_seeks() {
    let mut p = open(PHONES[0], PlayerState::Bar);
    let seek = dp_rect(&p, hits(&p).seek.expect("seek row painted"));
    let y = seek.y + seek.h * 0.5;
    let at = |f: f32| seek.x + seek.w * f;
    p.touch(TouchPhase::Started, at(0.25), y);
    for step in 1..=4 {
        p.touch(TouchPhase::Moved, at(0.25 + 0.25 * step as f32 / 4.0), y);
        p.frames(1);
    }
    let scrub = p.app.controls.overlay.scrub.expect("scrubbing");
    let duration = p.app.playback.session.as_ref().unwrap().duration;
    assert!(
        (scrub - duration * 0.5).abs() < duration * 0.05,
        "scrub at {scrub} of {duration}"
    );
    p.touch(TouchPhase::Ended, at(0.5), y);
    p.frames(3);
    assert!(p.app.controls.overlay.scrub.is_none());
    assert!(
        p.app.fake_actions().iter().any(|a| a.starts_with("seek_to")),
        "{:?}",
        p.app.fake_actions()
    );
}

#[test]
fn a_double_tap_left_skips_back_and_right_skips_forward() {
    let mut p = open(PHONES[0], PlayerState::BarHidden);
    short_tap(&mut p, 100.0, 300.0);
    short_tap(&mut p, 102.0, 302.0);
    p.frames(3);
    assert!(
        p.app.fake_actions().iter().any(|a| a == "seek -10"),
        "{:?}",
        p.app.fake_actions()
    );
    let before = p.app.fake_actions().len();
    short_tap(&mut p, 300.0, 300.0);
    short_tap(&mut p, 298.0, 301.0);
    p.frames(3);
    assert!(
        p.app.fake_actions()[before..].iter().any(|a| a == "seek 30"),
        "{:?}",
        p.app.fake_actions()
    );
}

#[test]
fn a_double_tap_needs_the_taps_close_in_time() {
    let mut p = open(PHONES[0], PlayerState::BarHidden);
    short_tap(&mut p, 100.0, 300.0);
    p.frames(40);
    short_tap(&mut p, 100.0, 300.0);
    p.frames(3);
    assert!(
        !p.app.fake_actions().iter().any(|a| a.starts_with("seek ")),
        "{:?}",
        p.app.fake_actions()
    );
}

#[test]
fn a_swipe_from_the_left_edge_exits_the_player() {
    let mut p = open(PHONES[0], PlayerState::BarHidden);
    assert!(p.app.playback.is_active());
    p.touch(TouchPhase::Started, 2.0, 300.0);
    for step in 1..=6 {
        p.touch(TouchPhase::Moved, 2.0 + 20.0 * step as f32, 300.0);
        p.frames(1);
    }
    p.touch(TouchPhase::Ended, 122.0, 300.0);
    p.frames(3);
    assert!(!p.app.playback.is_active(), "still playing after swipe back");
}

#[test]
fn a_paused_player_keeps_the_controls_up() {
    let mut p = open(PHONES[0], PlayerState::Paused);
    p.app
        .player_keys(&[glass_bench_core::focus::Key::Up]);
    p.frames(60);
    assert!(p.app.controls.overlay.visible(), "the bar hid while paused");
    let r = chip(&p, Chip::PlayPause);
    assert!(r.w >= MIN_TOUCH_DP);
}

#[test]
fn keys_still_drive_the_phone_player() {
    let mut p = open(PHONES[0], PlayerState::BarHidden);
    let pause = {
        p.app.player_keys(&[glass_bench_core::focus::Key::Up]);
        p.frames(3);
        assert!(p.app.controls.overlay.visible());
        chip(&p, Chip::PlayPause)
    };
    p.app.player_keys(&[glass_bench_core::focus::Key::Select]);
    p.frames(1);
    assert!(
        p.app.fake_actions().iter().any(|a| a.contains("pause")),
        "{:?}",
        p.app.fake_actions()
    );
    assert!(pause.w >= MIN_TOUCH_DP);
}

#[test]
fn the_phone_player_text_stays_inside_the_window() {
    for at in [PHONES[0], PHONES[1], PHONES[2], PHONES[3]] {
        let mut p = open(at, PlayerState::Bar);
        let painter = p.app.paint(&mut p.st, p.w, p.h);
        let boxes = p.st.r.measured_text_boxes(&painter);
        let v = violations(&boxes, p.w, p.h, p.h);
        assert!(v.is_empty(), "{:?}: {v:#?}", at);
    }
}

fn still(p: &mut Phone, name: &str) {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    for _ in 0..4 {
        p.frames(1);
    }
    p.st.begin_frame(1.0 / 60.0);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    p.st.r.render(&painter).unwrap();
    let (fw, fh, rgba) = p.st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join(format!("{name}_{}x{}.png", p.w, p.h));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

#[test]
fn write_stills_of_the_phone_player() {
    for at in [PHONES[0], PHONES[1], PHONES[2], PHONES[3], TV] {
        let mut p = open(at, PlayerState::Bar);
        still(&mut p, "phone_player_bar");
        let seek = dp_rect(&p, hits(&p).seek.expect("seek row painted"));
        let y = seek.y + seek.h * 0.5;
        p.touch(TouchPhase::Started, seek.x + seek.w * 0.4, y);
        p.touch(TouchPhase::Moved, seek.x + seek.w * 0.6, y);
        p.frames(2);
        still(&mut p, "phone_player_scrub");
        p.touch(TouchPhase::Ended, seek.x + seek.w * 0.6, y);
        p.frames(2);
        let mut paused = open(at, PlayerState::Paused);
        paused
            .app
            .player_keys(&[glass_bench_core::focus::Key::Up]);
        paused.frames(4);
        still(&mut paused, "phone_player_paused");
    }
}
