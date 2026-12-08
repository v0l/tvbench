use std::sync::Arc;

use glass_bench_core::{Rect, Scale};
use glass_bench_render::{Gpu, Painter, Renderer};
use glass_bench_ui::*;

const SIZES: [(f32, f32); 8] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
];

const TABS: [&str; 5] = ["Search", "Home", "Movies", "Shows", "Settings"];

type Boxes = (Vec<(String, f32, f32, f32, f32)>, Vec<Rect>);

fn scene(r: &mut Renderer, skin: &Skin, w: f32, h: f32) -> (Painter, Boxes) {
    let sc = Scale::fit(w, h, 1080.0, 1500.0);
    let mut p = Painter::new(w, h);
    p.push_scale_about(0.0, 0.0, sc.factor);
    let anim = FocusAnim::new();
    let tabs = tab_bar(r, &mut p, skin, &TABS, &anim, None, 110.0, 48.0, 1);
    let mut x = 110.0;
    let mut buttons = Vec::new();
    for label in ["Play", "More info"] {
        let bw = button(
            r,
            &mut p,
            skin,
            label,
            x,
            200.0,
            0.0,
            None,
            false,
            skin.theme.accent,
        );
        buttons.push(Rect::new(x, 200.0, bw, skin.theme.spacing.button_height));
        x += bw + 40.0;
    }
    message(
        &mut p,
        skin,
        110.0,
        340.0,
        "Nothing here yet",
        "Add a source to see it",
    );
    let mut px = 110.0;
    for label in ["4K", "HDR10", "Atmos"] {
        let pw = pill(r, &mut p, skin, px, 480.0, 44.0, label, px == 110.0);
        px += pw + skin.theme.spacing.pill_gap;
    }
    skeleton_row(&mut p, skin, 110.0, 600.0, 240.0, 140.0, 260.0, 4, 0.3);
    toast(
        r,
        &mut p,
        skin,
        Rect::new(0.0, 0.0, sc.width_dp, sc.height_dp),
        "Saved to library",
        1.0,
    );
    p.pop_transform();
    let mut rects = tabs;
    rects.extend(buttons);
    let boxes = r.measured_text_boxes(&p);
    (p, (boxes, rects))
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.right() - 1.0
        && b.x < a.right() - 1.0
        && a.y < b.bottom() - 1.0
        && b.y < a.bottom() - 1.0
}

#[test]
fn both_themes_render_without_overlap_at_the_eight_sizes() {
    let mut r = Renderer::new(Arc::new(Gpu::headless().unwrap())).unwrap();
    for theme in [Theme::cinema(), Theme::daylight()] {
        let skin = Skin::new(theme);
        for (w, h) in SIZES {
            let (p, (boxes, rects)) = scene(&mut r, &skin, w, h);
            r.render(&p).unwrap();
            let sc = Scale::fit(w, h, 1080.0, 1500.0);
            for b in &boxes {
                assert!(
                    b.1 >= -1.0 && b.2 >= -1.0,
                    "{} {w}x{h}: {:?} outside",
                    theme.name,
                    b.0
                );
                assert!(
                    b.1 + b.3 <= w + 1.0,
                    "{} {w}x{h}: {:?} past right edge",
                    theme.name,
                    b.0
                );
            }
            for (i, a) in boxes.iter().enumerate() {
                for b in &boxes[i + 1..] {
                    let ra = Rect::new(a.1, a.2, a.3, a.4);
                    let rb = Rect::new(b.1, b.2, b.3, b.4);
                    assert!(
                        !overlaps(&ra, &rb),
                        "{} {w}x{h}: {:?} overlaps {:?}",
                        theme.name,
                        a.0,
                        b.0
                    );
                }
            }
            for (i, a) in rects.iter().enumerate() {
                for b in &rects[i + 1..] {
                    assert!(!overlaps(a, b), "{} {w}x{h}: controls overlap", theme.name);
                }
                assert!(
                    sc.px(a.right()) <= w + 1.0 || a.y > 100.0,
                    "{} {w}x{h}: control past edge",
                    theme.name
                );
            }
        }
    }
}

#[test]
fn the_two_themes_draw_different_pictures() {
    let mut r = Renderer::new(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut shots = Vec::new();
    for theme in [Theme::cinema(), Theme::daylight()] {
        let (p, _) = scene(&mut r, &Skin::new(theme), 1280.0, 720.0);
        r.render(&p).unwrap();
        shots.push(r.read_rgba().unwrap().2);
    }
    assert_ne!(shots[0], shots[1]);
}

#[test]
fn cinema_keeps_the_values_tvbench_shipped() {
    let t = Theme::cinema();
    assert_eq!(
        t.paper,
        glass_bench_core::Color::new(0.953, 0.933, 0.902, 1.0)
    );
    assert_eq!(
        t.ink,
        glass_bench_core::Color::new(0.043, 0.063, 0.086, 1.0)
    );
    assert_eq!(t.radii.panel, 44.0);
    assert_eq!(t.spacing.tab_height, 80.0);
    assert_eq!(t.type_scale.tab, 30.0);
    assert_eq!(t.glass.ring_width, 1.5);
}

#[test]
fn high_contrast_changes_the_glass_fill() {
    let mut r = Renderer::new(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut shots = Vec::new();
    for hc in [false, true] {
        let skin = Skin::new(Theme::cinema().with_high_contrast(hc));
        let mut p = Painter::new(400.0, 200.0);
        glass(
            &mut p,
            &skin,
            Rect::new(20.0, 20.0, 360.0, 160.0),
            44.0,
            0.15,
        );
        r.render(&p).unwrap();
        shots.push(r.read_rgba().unwrap().2);
    }
    assert_ne!(shots[0], shots[1]);
}
