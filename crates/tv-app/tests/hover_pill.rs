use std::sync::Arc;

use glass_bench_render::{Gpu, Painter};
use tv_app::live_paint::{self as lp, ListRowLook};
use tv_app::stage::Stage;
use tv_app::ui;
use tv_core::epg::{EpgChannel, EpgEvent};
use tv_core::geom::Rect;
use tv_core::media::MediaId;

fn channel() -> EpgChannel {
    let mut c = EpgChannel::new(MediaId::new("tuner", "7"), 7, "Zebra One");
    c.guide_loaded = true;
    c.events = vec![EpgEvent::new(0, 3600, "Morning Show")];
    c
}

fn corner_luma(st: &mut Stage, pointer: bool, focused: bool) -> f32 {
    ui::set_pointer_mode(pointer);
    let c = channel();
    let area = Rect::new(100.0, 200.0, 1000.0, 400.0);
    let rect = Rect::new(100.0, 250.0, 1000.0, 110.0);
    let mut p = Painter::new(1280.0, 720.0);
    p.fill(Rect::new(0.0, 0.0, 1280.0, 720.0), 0.0, ui::INK);
    p.push_clip(area);
    lp::paint_list_row(
        &mut p,
        rect,
        area,
        &ListRowLook {
            channel: &c,
            now: 100,
            focused,
            focus_visible: true,
            pending: false,
        },
    );
    p.pop_clip();
    st.begin_frame(1.0 / 60.0);
    st.r.render(&p).unwrap();
    let (w, _, rgba) = st.r.read_rgba().unwrap();
    ui::set_pointer_mode(false);
    let i = ((300 * w as usize) + 700) * 4;
    rgba[i] as f32 + rgba[i + 1] as f32 + rgba[i + 2] as f32
}

#[test]
fn a_hovered_row_draws_lighter_than_the_keyboard_focus_pill_and_brighter_than_rest() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let rest = corner_luma(&mut st, true, false);
    let hover = corner_luma(&mut st, true, true);
    let keyed = corner_luma(&mut st, false, true);
    assert!(hover > rest + 6.0, "hover {hover} is brighter than rest {rest}");
    assert!(keyed > hover + 60.0, "keyboard focus {keyed} is fuller than hover {hover}");
}

#[test]
fn the_hover_fill_is_derived_from_the_rest_value() {
    let rest = 0.08;
    let hover = ui::hover_fill(rest);
    assert!(hover > rest);
    assert!(hover < ui::skin().theme.focus.fill);
    assert_eq!(ui::pill_alpha(rest, false), rest);
}
