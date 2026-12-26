use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::frame_pump::{Acquired, FramePump, FrameSurface, GpuBusy, Ready};
use tv_app::stage::Stage;

type Frame = (u32, (u32, u32));

struct StalledSurface {
    held: Arc<AtomicBool>,
    size: (u32, u32),
    presented: Arc<Mutex<Vec<Frame>>>,
    n: u32,
}

impl FrameSurface for StalledSurface {
    type Frame = Frame;
    type Config = (u32, u32);

    fn acquire(&mut self) -> Acquired<Frame> {
        while self.held.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.n += 1;
        Acquired::Frame((self.n, self.size))
    }

    fn configure(&mut self, config: &(u32, u32)) {
        self.size = *config;
    }

    fn present(&mut self, frame: Frame) {
        self.presented.lock().unwrap().push(frame);
    }
}

fn loaded() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    a
}

fn wait_frame(pump: &FramePump<StalledSurface>) -> Ready<Frame> {
    let mut ready = None;
    tv_wait::until("a frame from the pump", || {
        ready = pump.take();
        ready.is_some()
    });
    ready.unwrap()
}

#[test]
fn keys_and_resizes_pressed_during_a_held_acquire_are_all_applied() {
    let mut expected = loaded();
    for _ in 0..5 {
        expected.press(Key::Down);
    }
    expected.settle(0.5);
    let want_focus = expected.focused();

    let mut app = loaded();
    let presented = Arc::new(Mutex::new(Vec::new()));
    let held = Arc::new(AtomicBool::new(true));
    let pump = FramePump::spawn(
        StalledSurface {
            held: held.clone(),
            size: (1280, 720),
            presented: presented.clone(),
            n: 0,
        },
        || {},
    );
    pump.configure((1280, 720));
    pump.want_frame();

    for _ in 0..5 {
        app.press(Key::Down);
        assert!(pump.take().is_none());
        pump.want_frame();
        std::thread::sleep(Duration::from_millis(40));
    }
    pump.configure((1920, 1080));
    pump.want_frame();
    pump.want_frame();
    assert!(
        pump.take().is_none(),
        "a frame arrived while the acquire was held"
    );
    held.store(false, Ordering::SeqCst);

    let ready = wait_frame(&pump);
    assert_eq!(ready.frame.1, (1920, 1080), "the resize was not applied");
    app.settle(0.5);
    assert_eq!(app.focused(), want_focus, "a key was lost");
    pump.present(ready.frame);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(presented.lock().unwrap().len(), 1);
}

#[test]
fn the_busy_hint_names_n_and_the_measured_baseline() {
    let mut busy = GpuBusy::new();
    for _ in 0..40 {
        assert!(busy.note(1.0, 16.7).is_none());
    }
    let need = busy.frames_needed(16.7);
    let mut hint = None;
    for _ in 0..need {
        hint = hint.or(busy.note(100.0, 16.7));
    }
    let hint = hint.expect("no hint after the slow frames");
    assert!(hint.contains(&format!("{need} frames")));
    assert!(hint.contains("p95"));
}

fn overlaps(a: (f32, f32, f32, f32), b: glass_bench_core::geom::Rect) -> bool {
    a.0 < b.right() && a.0 + a.2 > b.x && a.1 < b.bottom() && a.1 + a.3 > b.y
}

#[test]
fn the_busy_toast_box_does_not_overlap_the_menu_or_the_clock_at_each_size() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let text = tv_app::frame_pump::toast_text(24);
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (390.0, 844.0),
        (412.0, 900.0),
    ] {
        let mut a = App::stress();
        a.wait_loaded();
        a.settle(0.5);
        a.show_toast(&text);
        a.settle(0.6);
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        let toast: Vec<_> = boxes
            .iter()
            .filter(|b| b.0.len() > 8 && text.contains(b.0.as_str()))
            .collect();
        assert!(!toast.is_empty(), "{w}x{h}: the toast was not painted");
        match a.menu_rect() {
            Some(menu) => {
                for t in &toast {
                    let t = (t.1, t.2, t.3, t.4);
                    assert!(!overlaps(t, menu), "{w}x{h}: toast overlaps the menu");
                }
            }
            None => {
                let home = a.phone_home().expect("a menu or the phone home");
                for (cell, r) in home.phone_targets().iter().take(6) {
                    for t in &toast {
                        let t = (t.1, t.2, t.3, t.4);
                        assert!(!overlaps(t, *r), "{w}x{h}: toast overlaps {cell:?}");
                    }
                }
            }
        }
        for t in &toast {
            let t = (t.1, t.2, t.3, t.4);
            assert!(
                t.0 >= 16.0 && t.0 + t.2 <= w - 16.0,
                "{w}x{h}: outside the safe area"
            );
            for c in boxes.iter().filter(|b| {
                let s = b.0.as_str();
                s.len() == 5 && s.as_bytes()[2] == b':'
            }) {
                let c = glass_bench_core::geom::Rect::new(c.1, c.2, c.3, c.4);
                assert!(!overlaps(t, c), "{w}x{h}: toast overlaps the clock");
            }
        }
    }
}

#[test]
fn the_busy_toast_still_renders_when_asked() {
    let Some(dir) = std::env::var_os("TVBENCH_STILLS_DIR") else {
        return;
    };
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::stress();
    a.wait_loaded();
    a.settle(0.5);
    a.show_toast(&tv_app::frame_pump::toast_text(24));
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(&mut st, 1280.0, 720.0);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join("gpu_busy_1280x720.png");
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}
