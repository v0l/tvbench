use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use tv_app::live_rows::{LiveRows, Window};
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

const NOW: i64 = 100;

const ROWS: usize = 5;
const SHOWN: usize = ROWS - 1;

fn channel() -> EpgChannel {
    let mut c = EpgChannel::new(MediaId::new("tuner", "7"), 7, "Zebra One");
    c.guide_loaded = true;
    c.events = vec![
        EpgEvent::new(0, 3600, "Morning Show"),
        EpgEvent::new(3600, 7200, "Noon News"),
    ];
    c
}

fn model() -> EpgModel {
    EpgModel::new(vec![channel(); ROWS], NOW, 3 * 3600)
}

fn area() -> Rect {
    Rect::new(100.0, 200.0, 1000.0, 400.0)
}

fn offsets() -> Vec<f32> {
    vec![-60.0, -30.0, -1.0, 0.0, 40.0, 90.0, 250.0, 330.0, 380.0]
}

fn window(dy: f32, focused: bool) -> Window {
    Window {
        first: SHOWN,
        end: ROWS,
        offset: SHOWN as f32 * 110.0 - dy,
        row_h: 110.0,
        gap: 0.0,
        focus: focused.then_some(SHOWN),
        current: None,
        reduced: true,
    }
}

fn has(p: &Painter, needle: &str) -> bool {
    p.text_runs().iter().any(|t| t.contains(needle))
}

fn settled(rows: &mut LiveRows, p: &mut Painter, f: impl Fn(&mut LiveRows, &mut Painter)) {
    for _ in 0..3 {
        rows.step(1.0 / 60.0);
        let mut scratch = Painter::new(1280.0, 720.0);
        f(rows, &mut scratch);
    }
    f(rows, p);
}

#[test]
fn a_live_list_row_partly_above_or_below_the_clip_keeps_all_its_text() {
    let m = model();
    for dy in offsets() {
        let a = area();
        let mut rows = LiveRows::default();
        let mut p = Painter::new(1280.0, 720.0);
        p.push_clip(a);
        settled(&mut rows, &mut p, |r, p| {
            r.list_rows(p, a, &m, NOW, false, &window(dy, false));
        });
        p.pop_clip();
        for want in ["7", "Zebra One", "Now Morning Show", "Next"] {
            assert!(has(&p, want), "offset {dy}: missing text {want:?}");
        }
    }
}

#[test]
fn a_programme_row_partly_clipped_keeps_its_text() {
    let events: Vec<EpgEvent> = (0..ROWS).map(|_| channel().events[0].clone()).collect();
    for dy in offsets() {
        let a = area();
        let mut rows = LiveRows::default();
        let mut p = Painter::new(1280.0, 720.0);
        p.push_clip(a);
        settled(&mut rows, &mut p, |r, p| {
            r.programme_rows(p, a, &events, NOW, &window(dy, false));
        });
        p.pop_clip();
        assert!(has(&p, "Morning Show"), "offset {dy}: missing title");
        assert!(has(&p, " to "), "offset {dy}: missing time line");
    }
}

#[test]
fn a_channel_cell_partly_clipped_keeps_its_text() {
    let m = model();
    for dy in offsets() {
        let a = Rect::new(100.0, 200.0, 400.0, 400.0);
        let mut rows = LiveRows::default();
        let mut p = Painter::new(1280.0, 720.0);
        p.push_clip(a);
        settled(&mut rows, &mut p, |r, p| {
            r.grid_cells(p, a, &m, &window(dy, false));
        });
        p.pop_clip();
        assert!(has(&p, "Zebra One"), "offset {dy}: missing name");
        assert!(has(&p, "7"), "offset {dy}: missing number");
    }
}

fn render(st: &mut Stage, p: &Painter) -> Vec<u8> {
    st.begin_frame(1.0 / 60.0);
    st.r.render(p).unwrap();
    st.r.read_rgba().unwrap().2
}

#[test]
fn a_partly_clipped_row_never_paints_outside_the_list_area() {
    use std::sync::Arc;
    let gpu = Arc::new(glass_bench_render::Gpu::headless().unwrap());
    let mut st = Stage::with_gpu(gpu).unwrap();
    let m = model();
    let a = area();
    let blank = render(&mut st, &Painter::new(1280.0, 720.0));
    for dy in [-60.0, -30.0, -1.0, 330.0, 380.0] {
        let mut rows = LiveRows::default();
        let mut p = Painter::new(1280.0, 720.0);
        p.push_clip(a);
        settled(&mut rows, &mut p, |r, p| {
            r.list_rows(p, a, &m, NOW, false, &window(dy, true));
        });
        p.pop_clip();
        let img = render(&mut st, &p);
        let mut inside = 0;
        for y in 0..720usize {
            for x in 0..1280usize {
                let i = (y * 1280 + x) * 4;
                let in_area = (x as f32) >= a.x
                    && (x as f32) < a.right()
                    && (y as f32) >= a.y
                    && (y as f32) < a.bottom();
                if in_area {
                    if img[i..i + 4] != blank[i..i + 4] {
                        inside += 1;
                    }
                } else {
                    assert_eq!(
                        img[i..i + 4],
                        blank[i..i + 4],
                        "offset {dy}: pixel ({x}, {y}) outside the list area was painted"
                    );
                }
            }
        }
        assert!(inside > 0, "offset {dy}: nothing painted inside the area");
    }
}
