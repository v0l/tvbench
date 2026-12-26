use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::audio_control::Row;
use tv_app::layout::Layout;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;

const AA_SMALL: f32 = 4.5;
const AA_LARGE: f32 = 3.0;
const LARGE_TEXT_PX: f32 = 24.0;
const PAPER: [f32; 3] = [0.043, 0.063, 0.086];
const LABEL_ALPHA: f32 = 0.92;
const DIM_ALPHA: f32 = 0.6;

fn lin(c: f32) -> f32 {
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn ratio(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn over(alpha: f32, bg: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| PAPER[i] * alpha + bg[i] * (1.0 - alpha))
}

fn needed(font_px: f32) -> f32 {
    if font_px < LARGE_TEXT_PX {
        AA_SMALL
    } else {
        AA_LARGE
    }
}

fn check(high: bool) -> Vec<String> {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    let rows = [
        ("choice", Pref::Quality),
        ("number", Pref::Overscan),
        ("toggle", Pref::ReducedMotion),
        ("picker", Pref::Audio(Row::Output)),
        ("link", Pref::Metadata),
        ("action", Pref::Audio(Row::TestSound)),
    ];
    let (w, h) = (1920.0, 1080.0);
    for (kind, pref) in rows {
        let mut a = App::stress();
        a.wait_loaded();
        a.env.settings.high_contrast = high;
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.go_to_settings_row(pref);
        for _ in 0..24 {
            a.settle(0.3);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, _, rgba) = st.r.read_rgba().unwrap();
        let (row, _) = a.focused().unwrap();
        let rect = a.slot_rect(row, 0).unwrap();
        let s = Layout::new(w, h, 0).scale;
        let (px, py) = (
            ((rect.x + 6.0) * s) as usize,
            (rect.center().1 * s) as usize,
        );
        let i = (py * fw as usize + px) * 4;
        let bg = [0, 1, 2].map(|k| rgba[i + k] as f32 / 255.0);
        let boxes = st.r.measured_text_boxes(&p);
        let inside: Vec<_> = boxes
            .iter()
            .filter(|b| {
                b.1 >= rect.x * s - 1.0
                    && b.1 + b.3 <= rect.right() * s + 1.0
                    && b.2 >= rect.y * s - 1.0
                    && b.2 + b.4 <= rect.bottom() * s + 1.0
            })
            .collect();
        if inside.is_empty() {
            failures.push(format!(
                "{kind} high={high}: no text inside the focused row"
            ));
        }
        for b in inside {
            let font = b.4 / 1.25;
            let alpha = if b.0 == pref.label() {
                LABEL_ALPHA
            } else {
                DIM_ALPHA
            };
            let r = ratio(over(alpha, bg), bg);
            if r < needed(font) {
                failures.push(format!(
                    "{kind} high={high}: {:?} ({font:.0} px) has contrast {r:.2}, needs {}",
                    b.0,
                    needed(font)
                ));
            }
        }
    }
    failures
}

#[test]
fn text_on_a_focused_row_keeps_wcag_aa_contrast_for_every_row_kind() {
    let failures = check(false);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn text_on_a_focused_row_keeps_wcag_aa_contrast_in_high_contrast_mode() {
    let failures = check(true);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
