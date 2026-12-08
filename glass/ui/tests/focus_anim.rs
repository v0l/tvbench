use glass_bench_core::Color;
use glass_bench_core::focus::{FocusGrid, Key, RowSpec};
use glass_bench_render::Quality;
use glass_bench_ui::{FocusAnim, Theme};

fn grid() -> FocusGrid {
    FocusGrid::new(vec![RowSpec::strip(4), RowSpec::strip(4)])
}

fn settle(a: &mut FocusAnim, frames: usize) {
    for _ in 0..frames {
        a.step(1.0 / 60.0, false);
    }
}

#[test]
fn the_focused_cell_springs_up_and_the_others_stay_down() {
    let g = grid();
    let mut a = FocusAnim::themed(&Theme::cinema());
    a.sync(&g, false);
    assert_eq!(a.amt(0, 0), 0.0);
    settle(&mut a, 60);
    assert!((a.amt(0, 0) - 1.0).abs() < 0.01);
    assert_eq!(a.amt(0, 1), 0.0);
    assert_eq!(a.amt(1, 0), 0.0);
}

#[test]
fn moving_focus_hands_the_amount_over_and_starts_a_shine() {
    let mut g = grid();
    let mut a = FocusAnim::themed(&Theme::cinema());
    a.sync(&g, true);
    g.press(Key::Right);
    a.moved_to(g.focus());
    a.sync(&g, false);
    settle(&mut a, 8);
    assert!(a.amt(0, 1) > 0.2 && a.amt(0, 1) < 1.0);
    assert!(a.amt(0, 0) > 0.0 && a.amt(0, 0) < 1.0);
    settle(&mut a, 60);
    assert!((a.amt(0, 1) - 1.0).abs() < 0.01);
    assert!(a.amt(0, 0).abs() < 0.01);
}

#[test]
fn shine_runs_for_the_theme_duration_then_goes() {
    let g = grid();
    let theme = Theme::cinema();
    let mut a = FocusAnim::themed(&theme);
    a.sync(&g, true);
    a.moved_to(g.focus());
    assert!(a.shine_at(0, 0, false).is_none());
    a.step(0.3, false);
    assert!(a.shine_at(0, 0, false).is_some());
    assert!(a.shine_at(0, 0, true).is_none());
    a.step(theme.motion.shine_seconds + 0.5, false);
    assert!(a.shine_at(0, 0, false).is_none());
}

#[test]
fn reduced_motion_in_the_theme_turns_every_spring_into_a_snap() {
    let mut g = grid();
    let mut a = FocusAnim::themed(&Theme::cinema().with_reduced_motion(true));
    a.sync(&g, false);
    assert_eq!(a.amt(0, 0), 1.0);
    g.press(Key::Down);
    a.moved_to(g.focus());
    a.sync(&g, false);
    assert_eq!(a.amt(1, 0), 1.0);
    assert_eq!(a.amt(0, 0), 0.0);
    a.step(1.0 / 60.0, false);
    assert!(a.shine_at(1, 0, false).is_none());
}

#[test]
fn without_reduced_motion_the_first_frame_is_not_a_snap() {
    let g = grid();
    let mut a = FocusAnim::themed(&Theme::cinema());
    a.sync(&g, false);
    a.step(1.0 / 60.0, false);
    assert!(a.amt(0, 0) < 0.5);
}

#[test]
fn a_stiffer_theme_spring_arrives_sooner() {
    let g = grid();
    let soft = Theme::cinema();
    let mut stiff = Theme::cinema();
    stiff.motion.focus_stiffness *= 4.0;
    stiff.motion.focus_damping *= 2.0;
    let mut a = FocusAnim::themed(&soft);
    let mut b = FocusAnim::themed(&stiff);
    a.sync(&g, false);
    b.sync(&g, false);
    settle(&mut a, 6);
    settle(&mut b, 6);
    assert!(b.amt(0, 0) > a.amt(0, 0));
}

#[test]
fn the_cinema_palette_and_a_second_theme_differ_in_every_colour_token() {
    let c = Theme::cinema();
    let d = Theme::daylight();
    assert_ne!(c.paper, d.paper);
    assert_ne!(c.ink, d.ink);
    assert_ne!(c.accent, d.accent);
    assert_ne!(c.card.focus_shadow_alpha, d.card.focus_shadow_alpha);
    assert_eq!(c.card.shadow_color, Color::BLACK);
}

#[test]
fn the_quality_profile_is_reachable_for_ui_code() {
    assert_eq!(Quality::Low.profile().blur_divisor, 16);
}
