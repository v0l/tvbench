use glass_bench_render::Painter;
use tv_app::live_paint::{self as lp, ListRowLook, RowLook};
use tv_core::epg::{EpgChannel, EpgEvent};
use tv_core::geom::Rect;
use tv_core::media::MediaId;

fn channel() -> EpgChannel {
    let mut c = EpgChannel::new(MediaId::new("tuner", "7"), 7, "Zebra One");
    c.guide_loaded = true;
    c.events = vec![
        EpgEvent::new(0, 3600, "Morning Show"),
        EpgEvent::new(3600, 7200, "Noon News"),
    ];
    c
}

fn area() -> Rect {
    Rect::new(100.0, 200.0, 1000.0, 400.0)
}

fn offsets() -> Vec<f32> {
    vec![-60.0, -30.0, -1.0, 0.0, 40.0, 90.0, 250.0, 330.0, 380.0]
}

fn has(p: &Painter, needle: &str) -> bool {
    p.text_runs().iter().any(|t| t.contains(needle))
}

#[test]
fn a_live_list_row_partly_above_or_below_the_clip_keeps_all_its_text() {
    let c = channel();
    for dy in offsets() {
        let a = area();
        let rect = Rect::new(a.x, a.y + dy, a.w, 110.0);
        let mut p = Painter::new(1280.0, 720.0);
        p.push_clip(a);
        lp::paint_list_row(
            &mut p,
            rect,
            a,
            &ListRowLook {
                channel: &c,
                now: 100,
                focused: false,
                focus_visible: false,
            },
        );
        p.pop_clip();
        for want in ["7", "Zebra One", "Now Morning Show", "Next"] {
            assert!(has(&p, want), "offset {dy}: missing text {want:?}");
        }
    }
}

#[test]
fn a_programme_row_partly_clipped_keeps_its_text() {
    let c = channel();
    let e = c.events[0].clone();
    for dy in offsets() {
        let a = area();
        let rect = Rect::new(a.x, a.y + dy, a.w, 110.0);
        let mut p = Painter::new(1280.0, 720.0);
        p.push_clip(a);
        lp::paint_programme_row(&mut p, rect, a, &e, 100, false, false);
        p.pop_clip();
        assert!(has(&p, "Morning Show"), "offset {dy}: missing title");
        assert!(has(&p, " to "), "offset {dy}: missing time line");
    }
}

#[test]
fn a_channel_cell_partly_clipped_keeps_its_text() {
    let c = channel();
    for dy in offsets() {
        let a = area();
        let rect = Rect::new(a.x, a.y + dy, 400.0, 100.0);
        let mut p = Painter::new(1280.0, 720.0);
        p.push_clip(a);
        lp::paint_channel_cell(
            &mut p,
            rect,
            a,
            &c,
            &RowLook {
                focused: false,
                focus_visible: false,
                now: 100,
            },
        );
        p.pop_clip();
        assert!(has(&p, "Zebra One"), "offset {dy}: missing name");
        assert!(has(&p, "7"), "offset {dy}: missing number");
    }
}
