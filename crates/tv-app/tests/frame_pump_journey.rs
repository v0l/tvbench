use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::frame_pump::{Acquired, FramePump, FrameSurface, GpuBusy, Ready};
use tv_app::stage::Stage;
use tv_core::focus::Key;

type Frame = (u32, (u32, u32));

struct StalledSurface {
    stall: Duration,
    size: (u32, u32),
    presented: Arc<Mutex<Vec<Frame>>>,
    n: u32,
}

impl FrameSurface for StalledSurface {
    type Frame = Frame;
    type Config = (u32, u32);

    fn acquire(&mut self) -> Acquired<Frame> {
        std::thread::sleep(self.stall);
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
    let t = Instant::now();
    loop {
        if let Some(r) = pump.take() {
            return r;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no frame after the stall");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn keys_and_resizes_pressed_during_a_three_second_acquire_stall_are_all_applied() {
    let mut expected = loaded();
    for _ in 0..5 {
        expected.press(Key::Down);
    }
    expected.settle(0.5);
    let want_focus = expected.focused();

    let mut app = loaded();
    let presented = Arc::new(Mutex::new(Vec::new()));
    let pump = FramePump::spawn(
        StalledSurface {
            stall: Duration::from_millis(3000),
            size: (1280, 720),
            presented: presented.clone(),
            n: 0,
        },
        || {},
    );
    pump.configure((1280, 720));
    pump.want_frame();
    let stalled_from = Instant::now();
    let frame_interval = Duration::from_micros(16_667);

    for _ in 0..5 {
        let t = Instant::now();
        app.press(Key::Down);
        assert!(pump.take().is_none());
        pump.want_frame();
        assert!(
            t.elapsed() < frame_interval,
            "a key took {:?} while the acquire was blocked",
            t.elapsed()
        );
        std::thread::sleep(Duration::from_millis(40));
    }
    let t = Instant::now();
    pump.configure((1920, 1080));
    pump.want_frame();
    pump.want_frame();
    assert!(t.elapsed() < frame_interval);
    assert!(stalled_from.elapsed() < Duration::from_secs(2));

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

fn overlaps(a: (f32, f32, f32, f32), b: tv_core::geom::Rect) -> bool {
    a.0 < b.right() && a.0 + a.2 > b.x && a.1 < b.bottom() && a.1 + a.3 > b.y
}

#[test]
fn the_busy_toast_box_does_not_overlap_the_menu_or_the_clock_at_each_size() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let text = tv_app::frame_pump::toast_text(24);
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (390.0, 844.0), (412.0, 900.0)] {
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
        let menu = a.menu_rect().expect("menu");
        for t in &toast {
            let t = (t.1, t.2, t.3, t.4);
            assert!(!overlaps(t, menu), "{w}x{h}: toast overlaps the menu");
            assert!(
                t.0 >= 16.0 && t.0 + t.2 <= w - 16.0,
                "{w}x{h}: outside the safe area"
            );
            for c in boxes.iter().filter(|b| {
                let s = b.0.as_str();
                s.len() == 5 && s.as_bytes()[2] == b':'
            }) {
                let c = tv_core::geom::Rect::new(c.1, c.2, c.3, c.4);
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
