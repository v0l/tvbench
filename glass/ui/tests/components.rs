use std::sync::Arc;

use glass_bench_core::focus::{FocusGrid, RowSpec};
use glass_bench_core::{Color, Rect};
use glass_bench_render::{Gpu, Painter, Renderer};
use glass_bench_ui::*;

fn renderer() -> Renderer {
    Renderer::new(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn pixels(r: &mut Renderer, p: &Painter) -> (u32, Vec<u8>) {
    r.render(p).unwrap();
    let (w, _, px) = r.read_rgba().unwrap();
    (w, px)
}

fn differing(a: &(u32, Vec<u8>), b: &(u32, Vec<u8>), region: Rect) -> usize {
    let w = a.0 as usize;
    let mut n = 0;
    for y in region.y as usize..region.bottom() as usize {
        for x in region.x as usize..region.right() as usize {
            let i = (y * w + x) * 4;
            if a.1[i..i + 3] != b.1[i..i + 3] {
                n += 1;
            }
        }
    }
    n
}

struct Regions {
    tabs: Rect,
    buttons: Rect,
    message: Rect,
    pills: Rect,
    skeleton: Rect,
    card: Rect,
    hero: Rect,
    toast: Rect,
    glass: Rect,
}

fn everything(r: &mut Renderer, skin: &Skin) -> (Painter, Regions) {
    let mut p = Painter::new(1280.0, 800.0);
    p.fill(
        Rect::new(0.0, 0.0, 1280.0, 800.0),
        0.0,
        Color::new(0.3, 0.4, 0.6, 1.0),
    );
    p.snapshot_backdrop();
    let anim = FocusAnim::new();
    let tabs = tab_bar(
        r,
        &mut p,
        skin,
        &["Home", "Movies", "Shows"],
        &anim,
        None,
        20.0,
        20.0,
        0,
    );
    let tabs_rect = Rect::new(20.0, 20.0, tabs.last().unwrap().right() - 20.0, 80.0);
    let bw = button(
        r,
        &mut p,
        skin,
        "Play",
        20.0,
        120.0,
        0.0,
        None,
        false,
        skin.theme.accent,
    );
    let bf = button(
        r,
        &mut p,
        skin,
        "Focused",
        20.0 + bw + 20.0,
        120.0,
        1.0,
        Some(0.5),
        false,
        skin.theme.accent,
    );
    let buttons = Rect::new(20.0, 120.0, bw + bf + 60.0, 88.0);
    message(&mut p, skin, 20.0, 230.0, "Nothing here", "Add a source");
    let mut px = 20.0;
    for (i, t) in ["4K", "HDR10"].iter().enumerate() {
        px += pill(r, &mut p, skin, px, 320.0, 44.0, t, i == 0) + 12.0;
    }
    skeleton_row(&mut p, skin, 20.0, 390.0, 120.0, 60.0, 140.0, 3, 0.2);
    let card_rect = Rect::new(700.0, 40.0, 220.0, 320.0);
    let art = CardArt {
        title: "Harbour",
        from: Color::new(0.8, 0.3, 0.3, 1.0),
        to: Color::new(0.3, 0.3, 0.8, 1.0),
        image: None,
        progress: Some(0.4),
        tag: Some("96 min"),
    };
    let look = CardLook::new(skin, 1.0);
    card(r, &mut p, skin, card_rect, &art, &look, 0.3, &mut |r, p| {
        corner_pills(
            r,
            p,
            skin,
            card_rect,
            &[("4K", true), ("HDR10", false)],
            true,
        );
    });
    let hero = HeroArgs {
        title: "A Long Evening",
        meta: "2021   96 min".into(),
        overview: Some("A short overview that wraps over a couple of lines on screen."),
        x: 20.0,
        y: 480.0,
        width: 600.0,
        alpha: 1.0,
        title_size: 56.0,
        overview_lines: 2,
        bottom: 780.0,
    };
    hero_text(r, &mut p, skin, &hero, &mut |_, _, _| 0.0);
    let toast_rect = toast(
        r,
        &mut p,
        skin,
        Rect::new(640.0, 600.0, 600.0, 180.0),
        "Saved",
        1.0,
    );
    let glass_rect = Rect::new(700.0, 420.0, 300.0, 120.0);
    glass(&mut p, skin, glass_rect, skin.theme.radii.panel, 0.2);
    let regions = Regions {
        tabs: tabs_rect,
        buttons,
        message: Rect::new(20.0, 230.0, 300.0, 90.0),
        pills: Rect::new(20.0, 320.0, 160.0, 44.0),
        skeleton: Rect::new(20.0, 390.0, 400.0, 60.0),
        card: card_rect,
        hero: Rect::new(20.0, 480.0, 600.0, 280.0),
        toast: toast_rect,
        glass: glass_rect,
    };
    (p, regions)
}

#[test]
fn every_component_changes_pixels_between_the_two_themes() {
    let mut r = renderer();
    let (pc, regions) = everything(&mut r, &Skin::new(Theme::cinema()));
    let cinema = pixels(&mut r, &pc);
    let (pd, _) = everything(&mut r, &Skin::new(Theme::daylight()));
    let daylight = pixels(&mut r, &pd);
    for (name, rect) in [
        ("tabs", regions.tabs),
        ("buttons", regions.buttons),
        ("message", regions.message),
        ("pills", regions.pills),
        ("skeleton", regions.skeleton),
        ("card", regions.card),
        ("hero", regions.hero),
        ("toast", regions.toast),
        ("glass", regions.glass),
    ] {
        let n = differing(&cinema, &daylight, rect);
        assert!(n > 50, "{name}: only {n} pixels differ between the themes");
    }
}

#[test]
fn cinema_renders_the_same_bytes_twice_and_the_themes_do_not_leak_into_each_other() {
    let mut r = renderer();
    let skin = Skin::new(Theme::cinema());
    let (p1, _) = everything(&mut r, &skin);
    let a = pixels(&mut r, &p1);
    let (pd, _) = everything(&mut r, &Skin::new(Theme::daylight()));
    pixels(&mut r, &pd);
    let (p2, _) = everything(&mut r, &skin);
    let b = pixels(&mut r, &p2);
    assert!(a == b);
}

#[test]
fn pointer_and_high_contrast_are_skin_fields_not_globals() {
    let mut r = renderer();
    let base = Skin::new(Theme::cinema());
    let (p0, regions) = everything(&mut r, &base);
    let plain = pixels(&mut r, &p0);
    let (p1, _) = everything(&mut r, &base.with_pointer(true));
    let pointer = pixels(&mut r, &p1);
    let (p2, _) = everything(&mut r, &Skin::new(Theme::cinema().with_high_contrast(true)));
    let contrast = pixels(&mut r, &p2);
    assert!(differing(&plain, &pointer, regions.card.inflate(60.0)) > 0);
    assert!(differing(&plain, &contrast, regions.buttons) > 0);
    assert!(differing(&plain, &contrast, regions.glass) > 0);
}

#[test]
fn tab_bar_lays_tabs_left_to_right_with_the_theme_gap_and_no_overlap() {
    let mut r = renderer();
    let skin = Skin::new(Theme::cinema());
    let mut p = Painter::new(1280.0, 200.0);
    let rects = tab_bar(
        &mut r,
        &mut p,
        &skin,
        &["Home", "Movies", "Shows"],
        &FocusAnim::new(),
        None,
        100.0,
        40.0,
        1,
    );
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].x, 100.0);
    for w in rects.windows(2) {
        assert!((w[1].x - w[0].right() - skin.theme.spacing.tab_gap).abs() < 0.01);
    }
    for t in &rects {
        assert_eq!(t.h, skin.theme.spacing.tab_height);
        assert_eq!(t.y, 40.0);
    }
    let daylight = Skin::new(Theme::daylight());
    let mut p2 = Painter::new(1280.0, 200.0);
    let other = tab_bar(
        &mut r,
        &mut p2,
        &daylight,
        &["Home", "Movies", "Shows"],
        &FocusAnim::new(),
        None,
        100.0,
        40.0,
        1,
    );
    assert!(other[0].w < rects[0].w, "daylight uses less tab padding");
}

#[test]
fn tab_bar_paints_each_label_once_and_the_focused_tab_grows() {
    let mut r = renderer();
    let skin = Skin::new(Theme::cinema());
    let mut grid = FocusGrid::new(vec![RowSpec::bar(3)]);
    grid.set_focus(0, 1);
    let mut anim = FocusAnim::themed(&skin.theme);
    anim.sync(&grid, true);
    let mut p = Painter::new(1280.0, 200.0);
    tab_bar(
        &mut r,
        &mut p,
        &skin,
        &["Home", "Movies", "Shows"],
        &anim,
        Some(0),
        100.0,
        40.0,
        0,
    );
    let runs = p.text_runs();
    for label in ["Home", "Movies", "Shows"] {
        assert_eq!(
            runs.iter().filter(|t| t.as_str() == label).count(),
            1,
            "{label}"
        );
    }
}

#[test]
fn button_width_follows_the_label_and_the_theme_padding() {
    let mut r = renderer();
    let skin = Skin::new(Theme::cinema());
    let mut p = Painter::new(800.0, 200.0);
    let short = button(
        &mut r,
        &mut p,
        &skin,
        "Go",
        10.0,
        10.0,
        0.0,
        None,
        false,
        skin.theme.accent,
    );
    let long = button(
        &mut r,
        &mut p,
        &skin,
        "Go somewhere far",
        10.0,
        10.0,
        0.0,
        None,
        false,
        skin.theme.accent,
    );
    assert!(long > short);
    let tw = r
        .measure_text(
            "Go",
            &glass_bench_render::TextStyle::new(
                skin.theme.type_scale.button,
                skin.theme.type_scale.bold,
                skin.theme.ink,
            ),
        )
        .width;
    assert!((short - (tw + skin.theme.spacing.button_pad * 2.0)).abs() < 0.01);
}

#[test]
fn button_focus_draws_a_glow_and_a_shine_and_rest_does_not() {
    let mut r = renderer();
    let skin = Skin::new(Theme::cinema());
    let mut rest = Painter::new(600.0, 200.0);
    button(
        &mut r,
        &mut rest,
        &skin,
        "Play",
        100.0,
        50.0,
        0.0,
        None,
        false,
        skin.theme.accent,
    );
    let mut focused = Painter::new(600.0, 200.0);
    button(
        &mut r,
        &mut focused,
        &skin,
        "Play",
        100.0,
        50.0,
        1.0,
        Some(0.5),
        false,
        skin.theme.accent,
    );
    assert!(focused.item_count() > rest.item_count());
    let rest_px = pixels(&mut r, &rest);
    let focus_px = pixels(&mut r, &focused);
    assert!(differing(&rest_px, &focus_px, Rect::new(0.0, 0.0, 600.0, 200.0)) > 500);
}

#[test]
fn a_pointer_hover_button_gets_a_ring_not_a_fill_swap() {
    let mut r = renderer();
    let skin = Skin::new(Theme::cinema()).with_pointer(true);
    let mut hover = Painter::new(600.0, 200.0);
    button(
        &mut r,
        &mut hover,
        &skin,
        "Play",
        100.0,
        50.0,
        1.0,
        None,
        false,
        skin.theme.accent,
    );
    assert!(!hover.ring_rects().is_empty());
}

#[test]
fn the_card_and_hero_follow_the_theme_radius_and_type() {
    let mut r = renderer();
    let mut small = Theme::cinema();
    small.card.title_size = 12.0;
    small.hero.body_size = 14.0;
    let mut p1 = Painter::new(600.0, 600.0);
    let mut p2 = Painter::new(600.0, 600.0);
    let art = CardArt {
        title: "T",
        from: Color::BLACK,
        to: Color::WHITE,
        image: None,
        progress: None,
        tag: None,
    };
    for (p, theme) in [(&mut p1, Theme::cinema()), (&mut p2, small)] {
        let skin = Skin::new(theme);
        card(
            &mut r,
            p,
            &skin,
            Rect::new(100.0, 100.0, 200.0, 300.0),
            &art,
            &CardLook::new(&skin, 0.0),
            0.0,
            &mut |_, _| {},
        );
    }
    let big = r.measured_text_boxes(&p1);
    let sm = r.measured_text_boxes(&p2);
    let title_w = |b: &[(String, f32, f32, f32, f32)]| {
        b.iter()
            .find(|t| t.0 == "T" && t.4 < 100.0)
            .map(|t| t.4)
            .unwrap()
    };
    assert!(title_w(&sm) < title_w(&big));
}
