#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::TouchPhase;
use glass_bench_core::scale::MIN_TOUCH_DP;
use phone::{PHONES, Phone};
use tv_app::overlay::{Chip, Menu};
use tv_app::overlay_view::PlayerHits;
use tv_app::playback::{Flow, Phase};
use tv_app::scenes::{PLAYER_SCENES, PlayerState, enter_player, violations};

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
        assert!(
            bar.x >= safe[0] - 0.5,
            "{w}x{h} bar {bar:?} under left inset"
        );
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
    assert!(
        p.app.controls.overlay.visible(),
        "tap did not show controls"
    );
    assert!(
        !p.app.fake_actions().iter().any(|a| a.contains("pause")),
        "{:?}",
        p.app.fake_actions()
    );
    assert!(p.app.fake_actions().len() == before);
    p.frames(12);
    tap_at(&mut p, 195.0, 300.0);
    assert!(
        !p.app.controls.overlay.visible(),
        "tap did not hide controls"
    );
}

#[test]
fn a_tap_on_the_bar_itself_keeps_the_controls_up() {
    let mut p = open(PHONES[0], PlayerState::Bar);
    let bar = dp_rect(&p, hits(&p).bar.expect("bar"));
    tap_at(&mut p, bar.x + 3.0, bar.y + 3.0);
    assert!(
        p.app.controls.overlay.visible(),
        "a near miss hid the controls"
    );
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
        p.app
            .fake_actions()
            .iter()
            .any(|a| a.starts_with("seek_to")),
        "{:?}",
        p.app.fake_actions()
    );
}

#[test]
fn the_handle_stays_under_the_finger_along_the_whole_track() {
    for at in [PHONES[0], PHONES[3]] {
        let mut p = open(at, PlayerState::Bar);
        let knob = dp_rect(&p, hits(&p).knob.expect("handle painted"));
        let (start, y) = knob.center();
        p.touch(TouchPhase::Started, start, y);
        for target in [0.3, 0.5, 0.7] {
            let x = at.0 / at.2 * target;
            p.touch(TouchPhase::Moved, x, y);
            p.frames(2);
            let now = dp_rect(&p, hits(&p).knob.expect("handle while scrubbing"));
            assert!(
                (now.center().0 - x).abs() < 1.0,
                "{at:?}: finger at {x}, handle at {}",
                now.center().0
            );
        }
        p.touch(TouchPhase::Ended, start, y);
    }
}

fn drag_list(p: &mut Phone, dy: f32) {
    let area = dp_rect(p, hits(p).list_area[0]);
    let x = area.center().0;
    let from = area.bottom() - 4.0;
    p.touch(TouchPhase::Started, x, from);
    p.touch(TouchPhase::Moved, x, from - 20.0);
    p.touch(TouchPhase::Moved, x, from - dy);
}

#[test]
fn a_menu_list_follows_the_finger_row_for_row() {
    let mut p = open(PHONES[0], PlayerState::Subtitles);
    let rows = &hits(&p).menu;
    assert!(rows.len() >= 3, "{rows:?}");
    let step = dp_rect(&p, rows[1].1).y - dp_rect(&p, rows[0].1).y;
    let first = rows[0].0;
    drag_list(&mut p, step * 2.0);
    p.frames(1);
    assert_eq!(hits(&p).menu[0].0, first + 2, "{:?}", hits(&p).menu);
}

#[test]
fn playback_info_follows_the_finger() {
    let mut p = open(PHONES[0], PlayerState::PlaybackInfo);
    p.app.player_keys(&[Key::Up, Key::Left, Key::Down]);
    p.frames(30);
    let menu = p.app.controls.overlay.focus.menu();
    assert_eq!(menu, Some(Menu::Stats));
    let before = p.app.controls.info_scroll[0].offset();
    assert!(
        p.app.controls.info_scroll[0].max() >= before + 80.0,
        "nothing to scroll"
    );
    drag_list(&mut p, 80.0);
    let moved = p.app.controls.info_scroll[0].offset() - before;
    assert!(
        (moved - 80.0).abs() < 1.0,
        "moved {moved} for an 80 dp drag"
    );
}

#[test]
fn turning_the_phone_relays_the_controls_out() {
    let mut p = open(PHONES[0], PlayerState::Bar);
    let tall = dp_rect(&p, hits(&p).bar.expect("bar"));
    (p.w, p.h) = (PHONES[0].1, PHONES[0].0);
    p.frames(4);
    let wide = dp_rect(&p, hits(&p).bar.expect("bar after turning"));
    assert!(wide.w > tall.w * 1.8, "{tall:?} {wide:?}");
    assert!(wide.h < tall.h, "{tall:?} {wide:?}");
    assert!(wide.bottom() <= p.h, "{wide:?}");
}

fn every_player_state_fits(at: (f32, f32, f32, [f32; 4])) {
    let (w, h, density, safe) = at;
    let (w, h) = (w / density, h / density);
    for (name, state) in PLAYER_SCENES {
        let mut p = open(at, *state);
        let got = hits(&p).clone();
        let areas = got
            .chips
            .iter()
            .map(|(_, r)| *r)
            .chain(got.tabs.iter().map(|(_, r)| *r))
            .chain(
                [
                    got.bar,
                    got.seek,
                    got.skip,
                    got.card,
                    got.menu_rect,
                    got.retry,
                ]
                .into_iter()
                .flatten(),
            )
            .chain([got.panel_back, got.programme].into_iter().flatten())
            .chain(got.list_area.iter().copied())
            .filter(|r| r.w > 0.0);
        for r in areas {
            let r = dp_rect(&p, r);
            assert!(
                r.x >= safe[0] - 0.5
                    && r.y >= safe[1] - 0.5
                    && r.right() <= w - safe[2] + 0.5
                    && r.bottom() <= h - safe[3] + 0.5,
                "{name} {w}x{h}: {r:?} outside the safe area"
            );
        }
        let painter = p.app.paint(&mut p.st, p.w, p.h);
        let boxes = p.st.r.measured_text_boxes(&painter);
        let out = violations(&boxes, p.w, p.h, p.h);
        assert!(out.is_empty(), "{name} {w}x{h}: {out:#?}");
    }
}

#[test]
fn every_player_state_fits_a_portrait_phone() {
    every_player_state_fits(PHONES[0]);
}

#[test]
fn every_player_state_fits_a_landscape_phone() {
    every_player_state_fits(PHONES[3]);
}

#[test]
fn every_player_state_fits_the_smallest_phone() {
    every_player_state_fits(PHONES[4]);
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
        p.app.fake_actions()[before..]
            .iter()
            .any(|a| a == "seek 30"),
        "{:?}",
        p.app.fake_actions()
    );
}

#[test]
fn a_double_tap_skips_even_when_the_first_tap_raises_the_bar_under_the_finger() {
    let (w, h) = (PHONES[3].0, PHONES[3].1);
    for (x, want) in [(w * 0.2, "seek -10"), (w * 0.8, "seek 30")] {
        let mut p = open(PHONES[3], PlayerState::BarHidden);
        let before = p.app.fake_actions().len();
        short_tap(&mut p, x, h * 0.6);
        p.frames(3);
        let bar = dp_rect(&p, hits(&p).bar.expect("bar"));
        assert!(bar.contains(x + 8.0, h * 0.6), "{bar:?}");
        short_tap(&mut p, x + 8.0, h * 0.6);
        p.frames(3);
        assert_eq!(p.app.fake_actions()[before..], [want.to_string()]);
    }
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
    assert!(
        !p.app.playback.is_active(),
        "still playing after swipe back"
    );
}

#[test]
fn a_paused_player_keeps_the_controls_up() {
    let mut p = open(PHONES[0], PlayerState::Paused);
    p.app.player_keys(&[glass_bench_core::focus::Key::Up]);
    p.frames(60);
    assert!(p.app.controls.overlay.visible(), "the bar hid while paused");
    let r = chip(&p, Chip::PlayPause);
    assert!(r.w >= MIN_TOUCH_DP);
}

#[test]
fn a_stalled_stream_says_so_and_a_tap_on_the_card_tries_again() {
    for at in [PHONES[0], PHONES[3], TV] {
        let mut p = open(at, PlayerState::Stalled);
        let painter = p.app.paint(&mut p.st, p.w, p.h);
        assert!(
            painter.text_runs().iter().any(|t| t.contains("stalled")),
            "{at:?}: {:?}",
            painter.text_runs()
        );
        let card = dp_rect(&p, hits(&p).retry.expect("stall card"));
        let (x, y) = card.center();
        tap_at(&mut p, x, y);
        let flow = &p.app.playback.session.as_ref().unwrap().flow;
        assert!(matches!(flow, Flow::Recovering(_)), "{at:?}: {flow:?}");
    }
}

#[test]
fn a_tap_on_the_loading_screen_does_what_it_did_before() {
    let mut p = open(PHONES[0], PlayerState::BarHidden);
    p.app.playback.session.as_mut().unwrap().phase = Phase::Failed("gone".into());
    p.frames(2);
    let mut key = open(PHONES[0], PlayerState::BarHidden);
    key.app.playback.session.as_mut().unwrap().phase = Phase::Failed("gone".into());
    key.frames(2);
    key.app.player_keys(&[Key::Select]);
    key.frames(3);
    tap_at(&mut p, 195.0, 300.0);
    assert_eq!(p.app.playback.is_active(), key.app.playback.is_active());
    assert_eq!(p.app.fake_actions(), key.app.fake_actions());
    assert_eq!(p.app.controls.overlay.focus, key.app.controls.overlay.focus);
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
    if std::env::var_os("TVBENCH_SHOTS").is_none() {
        return;
    }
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
        paused.app.player_keys(&[glass_bench_core::focus::Key::Up]);
        paused.frames(4);
        still(&mut paused, "phone_player_paused");
    }
}
