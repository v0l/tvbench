use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::layout::Layout;
use tv_app::settings_registry as registry;
use tv_app::stage::Stage;

const SIZES: [(f32, f32); 5] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (390.0, 844.0),
    (412.0, 900.0),
];

#[test]
#[cfg_attr(windows, ignore = "over 60 s on Windows, issue 3346")]
fn the_last_row_of_every_settings_page_ends_fully_inside_the_viewport() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let ctx = registry::everything_on();
    let mut failures = Vec::new();
    for (w, h) in SIZES {
        let lay = Layout::new(w, h, 0);
        for cat in registry::visible_categories(&ctx) {
            let mut a = App::stress();
            a.wait_loaded();
            a.open_tab(tv_app::nav::Destination::Settings.index());
            a.settle(0.4);
            let slug = tv_app::settings_rows::category_slug(cat);
            if !a.open_settings(&slug) {
                continue;
            }
            a.press(Key::Right);
            for _ in 0..80 {
                a.press(Key::Down);
            }
            for _ in 0..90 {
                a.settle(0.1);
                st.begin_frame(1.0 / 60.0);
                let _ = a.paint(&mut st, w, h);
            }
            let (row, col) = a.focused().unwrap();
            let Some(r) = a.slot_rect(row, col) else {
                failures.push(format!("{w}x{h} {slug}: the last row has no rect"));
                continue;
            };
            let bottom = (h - 48.0 * lay.scale) / lay.scale;
            if r.bottom() > bottom + 0.5 || r.y < 0.0 {
                failures.push(format!(
                    "{w}x{h} {slug}: last row {:.0}..{:.0} against viewport bottom {bottom:.0}",
                    r.y,
                    r.bottom()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
