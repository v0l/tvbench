use std::sync::Arc;

use glass_bench_core::scale::MIN_TOUCH_DP;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::layout::Layout;
use tv_app::stage::Stage;

const SIZES: [(f32, f32); 5] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (390.0, 844.0),
    (412.0, 900.0),
];

const BUTTONS: usize = 5;
const DP_PER_DESIGN_PX: f32 = 1.0;

#[test]
fn the_source_card_stacks_its_name_above_five_buttons_that_fit_and_are_touchable() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut failures = Vec::new();
    for (w, h) in SIZES {
        let mut a = App::stress();
        a.wait_loaded();
        a.open_tab(tv_app::nav::Destination::Settings.index());
        for _ in 0..12 {
            a.settle(0.3);
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
        }
        let p = a.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        let lay = Layout::new(w, h, 0);
        let Some(name) = boxes.iter().find(|b| b.0 == "Stress library") else {
            failures.push(format!("{w}x{h}: the source name is not drawn"));
            continue;
        };
        let mut rects = Vec::new();
        for c in 0..BUTTONS {
            match a.slot_rect(0, c) {
                Some(r) => rects.push(r),
                None => failures.push(format!("{w}x{h}: button {c} has no hit rect")),
            }
        }
        for (c, r) in rects.iter().enumerate() {
            let (x, y, rw, rh) = (
                r.x * lay.scale,
                r.y * lay.scale,
                r.w * lay.scale,
                r.h * lay.scale,
            );
            let overlaps =
                name.1 < x + rw && x < name.1 + name.3 && name.2 < y + rh && y < name.2 + name.4;
            if overlaps {
                failures.push(format!("{w}x{h}: the name overlaps button {c}"));
            }
            if r.x < 0.0 || r.right() > lay.w {
                failures.push(format!("{w}x{h}: button {c} leaves the screen"));
            }
            let (dw, dh) = (r.w / DP_PER_DESIGN_PX, r.h / DP_PER_DESIGN_PX);
            if dw < MIN_TOUCH_DP || dh < MIN_TOUCH_DP {
                failures.push(format!(
                    "{w}x{h}: button {c} is {dw:.0}x{dh:.0} dp, under the {MIN_TOUCH_DP} dp touch target"
                ));
            }
        }
        for pair in rects.windows(2) {
            if pair[0].right() > pair[1].x + 0.5 {
                failures.push(format!("{w}x{h}: two buttons overlap"));
            }
        }
        if name.4 > 70.0 * lay.scale {
            failures.push(format!("{w}x{h}: the name wraps over {:.0} px", name.4));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
