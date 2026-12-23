use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Color;
use glass_bench_render::{Gpu, Quality};
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::ui;

fn lin(c: f32) -> f32 {
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn lum(px: &[u8]) -> f32 {
    0.2126 * lin(px[0] as f32 / 255.0)
        + 0.7152 * lin(px[1] as f32 / 255.0)
        + 0.0722 * lin(px[2] as f32 / 255.0)
}

fn region_contrast(rgba: &[u8], w: usize, x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let mut lo = f32::MAX;
    let mut hi = 0.0f32;
    let mut vals = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            vals.push(lum(&rgba[(y * w + x) * 4..]));
        }
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
    lo = lo.min(vals[vals.len() / 10]);
    hi = hi.max(vals[vals.len() - 1 - vals.len() / 50]);
    (hi + 0.05) / (lo + 0.05)
}

fn settings_frame(high: bool) -> (Vec<u8>, usize) {
    let gpu = Arc::new(Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.idle_override = Some(0.0);
    a.env.settings.quality = Some(Quality::High);
    a.env.settings.high_contrast = high;
    a.press(Key::Up);
    for _ in 0..tv_app::nav::Destination::Settings.index() - 1 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "settings");
    a.settle(1.5);
    let p = a.paint(&mut st, 1920.0, 1080.0);
    st.r.render(&p).unwrap();
    let (w, _, rgba) = st.r.read_rgba().unwrap();
    (rgba, w as usize)
}

#[test]
fn high_contrast_makes_the_settings_hint_text_clearly_stronger() {
    let (normal, w) = settings_frame(false);
    let (strong, _) = settings_frame(true);
    let hint_box = (580, 300, 1200, 700);
    let n = region_contrast(&normal, w, hint_box.0, hint_box.1, hint_box.2, hint_box.3);
    let s = region_contrast(&strong, w, hint_box.0, hint_box.1, hint_box.2, hint_box.3);
    assert!(s > n * 1.05, "contrast went from {n:.2} to {s:.2}");
    assert!(
        s >= 7.0,
        "high contrast reaches WCAG AAA for the hint text: {s:.2}"
    );
}

#[test]
fn panel_colors_meet_aaa_in_high_contrast_and_text_is_stronger() {
    ui::set_high_contrast(true);
    let (panel, text) = glass_bench_ui::panel_colors(&ui::skin());
    assert!(
        glass_bench_ui::contrast_ratio(Color::new(panel.r, panel.g, panel.b, 1.0), text) >= 7.0
    );
    let dim = ui::txt(0.4);
    let normal = {
        ui::set_high_contrast(false);
        ui::txt(0.4)
    };
    assert!(dim.r > normal.r || dim.a > normal.a);
    ui::set_high_contrast(false);
}

#[test]
fn high_contrast_setting_is_in_settings_and_toggles() {
    let mut a = App::new();
    a.wait_loaded();
    a.press(Key::Up);
    for _ in 0..tv_app::nav::Destination::Settings.index() - 1 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "settings");
    a.go_to_settings_row(tv_app::view_settings::Pref::HighContrast);
    a.press(Key::Select);
    assert!(a.env.settings.high_contrast);
    a.press(Key::Select);
    assert!(!a.env.settings.high_contrast);
}
