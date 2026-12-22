use std::sync::Arc;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;

fn load_and_paint(app: &mut App, st: &mut Stage, w: f32, h: f32) -> glass_bench_render::Painter {
    for _ in 0..90 {
        app.settle(0.2);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
        if st.tex.in_flight() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..30 {
        app.settle(0.2);
        st.begin_frame(1.0 / 60.0);
        let _ = app.paint(st, w, h);
    }
    app.paint(st, w, h)
}

fn assert_no_image_is_stretched(
    st: &Stage,
    p: &glass_bench_render::Painter,
    label: &str,
) -> (usize, usize) {
    let mut wide_whole = 0;
    let mut tall = 0;
    for (tex, rect, uv) in p.image_draws() {
        let Some((tw, th)) = st.r.texture_size(tex) else {
            continue;
        };
        if rect.w < 40.0 || rect.h < 40.0 {
            continue;
        }
        assert!(uv.x >= -1e-4 && uv.y >= -1e-4 && uv.right() <= 1.0001 && uv.bottom() <= 1.0001);
        let shown = (uv.w * tw as f32) / (uv.h * th as f32);
        let want = rect.w / rect.h;
        assert!(
            (shown / want - 1.0).abs() < 0.01,
            "{label}: texture {tw}x{th} shown at aspect {shown} in a {}x{} rect",
            rect.w,
            rect.h
        );
        let tex_aspect = tw as f32 / th as f32;
        if want > 1.5 && rect.h < 400.0 && tex_aspect > 1.5 && uv.w > 0.999 && uv.h > 0.999 {
            wide_whole += 1;
        }
        if want < 0.8 && tex_aspect < 0.8 {
            tall += 1;
        }
    }
    (wide_whole, tall)
}

fn home(make: fn() -> App, w: f32, h: f32) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = make();
    app.wait_loaded();
    let (mut wide_whole, mut tall) = (0, 0);
    for step in 0..4 {
        let p = load_and_paint(&mut app, &mut st, w, h);
        let (a, b) = assert_no_image_is_stretched(&st, &p, &format!("{w}x{h} step {step}"));
        wide_whole += a;
        tall += b;
        app.press(Key::Down);
    }
    assert!(tall > 0, "tall tiles draw posters at their own aspect");
    assert!(
        wide_whole > 0,
        "a wide tile whose item has a thumb shows the thumb whole, not a cropped poster"
    );
}

#[test]
fn demo_home_covers_every_tile_and_uses_the_thumb_in_wide_rows() {
    home(App::new, 1920.0, 1080.0);
    home(App::new, 1280.0, 720.0);
}

#[test]
fn home_stills_when_asked() {
    let Ok(dir) = std::env::var("TVBENCH_STILLS_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0)] {
        let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        let mut app = App::new();
        app.wait_loaded();
        for downs in [0, 3] {
            for _ in 0..downs {
                app.press(Key::Down);
            }
            let p = load_and_paint(&mut app, &mut st, w, h);
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            glass_bench_render::image_out::write_png(
                &std::path::Path::new(&dir).join(format!("home_{w}x{h}_down{downs}.png")),
                fw,
                fh,
                &rgba,
            )
            .unwrap();
        }
    }
}

#[test]
fn stress_home_never_stretches_an_image() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut app = App::stress();
    app.wait_loaded();
    for _ in 0..4 {
        let p = load_and_paint(&mut app, &mut st, 1920.0, 1080.0);
        assert_no_image_is_stretched(&st, &p, "stress");
        app.press(Key::Down);
    }
}
