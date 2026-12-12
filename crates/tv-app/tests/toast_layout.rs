use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;

const LUMINA_NOTE: &str = "Cannot play: vapostproc is not available (the VA driver may be hidden from GStreamer): NVIDIA NVDEC decoders are present but they output CUDA memory, not DMABuf; using NVDEC with CPU download";

const SIZES: [(f32, f32); 5] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (390.0, 844.0),
    (412.0, 900.0),
    (3840.0, 2160.0),
];

fn toast_boxes(st: &mut Stage, text: &str, w: f32, h: f32) -> Vec<(String, f32, f32, f32, f32)> {
    let mut a = App::stress();
    a.wait_loaded();
    a.settle(0.5);
    a.show_toast(text);
    a.settle(0.6);
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.measured_text_boxes(&p)
        .into_iter()
        .filter(|b| b.0.len() > 3 && text.contains(b.0.as_str()))
        .collect()
}

#[test]
fn the_toast_still_renders_at_each_size_when_asked() {
    let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (390.0, 844.0)] {
        let mut a = App::stress();
        a.wait_loaded();
        a.settle(0.5);
        a.show_toast(LUMINA_NOTE);
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("toast_{}x{}.png", w as u32, h as u32));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn a_toast_stays_up_then_goes_on_the_shared_stack() {
    let mut a = App::stress();
    a.wait_loaded();
    a.show_toast("Saved");
    a.settle(1.0);
    assert_eq!(a.toast_text(), Some("Saved"));
    a.show_toast("Second");
    assert_eq!(a.toast_text(), Some("Second"));
    a.settle(3.0);
    assert_eq!(a.toast_text(), None);
}

#[test]
fn a_long_toast_wraps_inside_the_safe_area() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in SIZES {
        let boxes = toast_boxes(&mut st, LUMINA_NOTE, w, h);
        assert!(!boxes.is_empty(), "{w}x{h}: the toast was not painted");
        for b in &boxes {
            assert!(
                b.1 >= 16.0,
                "{w}x{h}: starts at {} left of the safe area",
                b.1
            );
            assert!(
                b.1 + b.3 <= w - 16.0,
                "{w}x{h}: ends at {} past the safe area",
                b.1 + b.3
            );
            assert!(
                b.2 >= 0.0 && b.2 + b.4 <= h,
                "{w}x{h}: leaves the screen vertically"
            );
        }
    }
}

#[test]
fn a_long_toast_takes_more_than_one_line() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let narrow = toast_boxes(&mut st, LUMINA_NOTE, 390.0, 844.0);
    let one_line = toast_boxes(&mut st, "Cannot play: x", 390.0, 844.0);
    assert_eq!(one_line.len(), 1);
    assert!(narrow.len() >= 2, "{} lines", narrow.len());
    assert!(narrow.len() <= 6, "{} lines", narrow.len());
    let joined: Vec<&str> = narrow.iter().map(|b| b.0.as_str()).collect();
    assert_eq!(joined.join(" "), LUMINA_NOTE, "the whole message is shown");
}
