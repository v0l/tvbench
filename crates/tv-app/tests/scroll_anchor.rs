use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::layout::Layout;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_core::media::MediaId;

const SIZES: [(f32, f32); 4] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (390.0, 844.0),
];

fn app_on(d: Destination) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(0.5);
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
}

fn fraction(a: &App, w: f32, h: f32) -> Option<(usize, f32)> {
    let (row, col) = a.focused()?;
    let r = a.slot_rect(row, col)?;
    let lay = Layout::new(w, h, 0);
    Some((row, r.center().1 / lay.h))
}

fn walk(a: &mut App, st: &mut Stage, w: f32, h: f32, presses: usize) -> Vec<(usize, usize, f32)> {
    let mut out = Vec::new();
    for n in 0..=presses {
        frames(a, st, w, h, 60);
        if let Some((row, f)) = fraction(a, w, h) {
            out.push((n, row, f));
        }
        a.press(Key::Down);
    }
    out
}

fn make(name: &str) -> App {
    match name {
        "home" => app_on(Destination::Home),
        "movies" => app_on(Destination::Movies),
        "library" => app_on(Destination::Library),
        "settings" => app_on(Destination::Settings),
        _ => {
            let mut a = app_on(Destination::Home);
            a.open_details(&MediaId::new("demo", "show-1"));
            a.settle(1.0);
            a
        }
    }
}

#[test]
fn measure_focused_row_fraction() {
    for (w, h) in SIZES {
        for name in ["home", "movies", "library", "settings", "details"] {
            let mut a = make(name);
            let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
            let rows = walk(&mut a, &mut st, w, h, 8);
            let line: Vec<String> = rows
                .iter()
                .map(|(n, row, f)| format!("d{n}:r{row}:{f:.2}"))
                .collect();
            println!("MEASURE {w}x{h} {name} {}", line.join(" "));
        }
    }
}
