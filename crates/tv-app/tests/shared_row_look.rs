use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use tv_app::live_rows::{LiveRows, Window};
use tv_app::panel::ROW_H;
use tv_app::stage::Stage;
use tv_app::ui;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

fn stage() -> Stage {
    ui::set_pointer_mode(false);
    ui::set_high_contrast(false);
    Stage::with_gpu(std::sync::Arc::new(
        glass_bench_render::Gpu::headless().unwrap(),
    ))
    .unwrap()
}

fn channel() -> EpgChannel {
    let mut c = EpgChannel::new(MediaId::new("tuner", "7"), 7, "Zebra One");
    c.guide_loaded = true;
    c.events = vec![EpgEvent::new(0, 3600, "Morning Show")];
    c
}

fn pixel(st: &mut Stage, p: &Painter, x: usize, y: usize) -> [u8; 3] {
    st.begin_frame(1.0 / 60.0);
    st.r.render(p).unwrap();
    let (w, _, rgba) = st.r.read_rgba().unwrap();
    let i = (y * w as usize + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

fn backdrop() -> Painter {
    let mut p = Painter::new(1280.0, 720.0);
    p.fill(Rect::new(0.0, 0.0, 1280.0, 720.0), 0.0, ui::ink());
    p
}

fn live_row(p: &mut Painter, rect: Rect, focused: bool) {
    let m = EpgModel::new(vec![channel()], 100, 3 * 3600);
    let area = Rect::new(rect.x, rect.y, rect.w, rect.h);
    let mut rows = LiveRows::default();
    let win = Window {
        first: 0,
        end: 1,
        offset: 0.0,
        row_h: rect.h,
        gap: 0.0,
        focus: focused.then_some(0),
        current: None,
        reduced: true,
    };
    for _ in 0..3 {
        rows.step(1.0 / 60.0);
        rows.list_rows(&mut Painter::new(1280.0, 720.0), area, &m, 100, false, &win);
    }
    rows.list_rows(p, area, &m, 100, false, &win);
}

fn shared_row(p: &mut Painter, rect: Rect, focused: bool) {
    reference_row(p, rect, if focused { 1.0 } else { 0.0 });
}

fn reference_row(p: &mut Painter, rect: Rect, focus: f32) {
    let look = ui::look();
    let w = glass_bench_ui::Weights {
        focus,
        pointer: ui::pointer_mode(),
        ..Default::default()
    };
    let stack = look.style(glass_bench_ui::Surface::Row).resolve(&w);
    let mut cmds = Vec::new();
    glass_bench_ui::effects::expand_stack(
        &stack,
        rect,
        ui::row_radius_for(rect),
        1.0,
        &look.colors(),
        look.quality,
        &mut cmds,
    );
    glass_bench_ui::effects::replay(&cmds, p);
}

const SPOTS: [(f32, f32); 3] = [(0.5, 0.06), (0.93, 0.5), (0.02, 0.5)];

fn spots(st: &mut Stage, draw: &dyn Fn(&mut Painter, Rect, bool), focused: bool) -> Vec<[u8; 3]> {
    let rect = Rect::new(100.0, 250.0, 1000.0, 110.0);
    let mut p = backdrop();
    draw(&mut p, rect, focused);
    SPOTS
        .iter()
        .map(|(fx, fy)| {
            pixel(
                st,
                &p,
                (rect.x + rect.w * fx) as usize,
                (rect.y + rect.h * fy) as usize,
            )
        })
        .collect()
}

#[test]
fn a_live_row_and_the_shared_row_surface_have_the_same_rest_and_focus_pixels() {
    let mut st = stage();
    for focused in [false, true] {
        let live = spots(&mut st, &live_row, focused);
        let shared = spots(&mut st, &shared_row, focused);
        assert_eq!(live, shared, "focused {focused}");
    }
}

#[test]
fn a_panel_row_uses_the_same_corner_radius_as_the_shared_row() {
    let mut st = stage();
    let rect = Rect::new(100.0, 250.0, 1000.0, ROW_H);
    let mut shared = backdrop();
    shared_row(&mut shared, rect, true);
    let mut panelled = backdrop();
    reference_row(&mut panelled, rect, 1.0);
    let corner =
        |st: &mut Stage, p: &Painter| pixel(st, p, rect.x as usize + 1, rect.y as usize + 1);
    assert_eq!(corner(&mut st, &shared), corner(&mut st, &panelled));
    let r = ui::row_radius_for(rect);
    assert!((r - ui::skin().theme.list.row_radius).abs() < 0.01);
}

#[test]
fn the_row_look_comes_from_the_installed_theme_tokens() {
    ui::set_high_contrast(false);
    let theme = ui::theme();
    let style = ui::row_style();
    let focus = style.focus.expect("focus stack");
    let fills: Vec<f32> = focus
        .as_slice()
        .iter()
        .filter_map(|fx| match fx {
            glass_bench_ui::Fx::Fill { a, .. } => Some(*a),
            _ => None,
        })
        .collect();
    assert!(fills.contains(&theme.focus.fill), "{fills:?}");
    let ring = style
        .pointer_focus
        .expect("pointer focus")
        .as_slice()
        .iter()
        .find_map(|fx| match fx {
            glass_bench_ui::Fx::Border { w, a, .. } => Some((*w, *a)),
            _ => None,
        })
        .expect("pointer ring");
    assert_eq!(
        ring,
        (
            theme.focus.pointer_ring_width,
            theme.focus.pointer_ring_alpha
        )
    );
}

#[test]
fn settings_and_the_shared_row_read_the_same_look() {
    for hc in [false, true] {
        let settings = tv_app::view_settings::look(hc, tv_core::scroll::ANCHOR);
        let shared = tv_app::theme::look(hc, glass_bench_render::Quality::High);
        for s in glass_bench_ui::SURFACES {
            assert_eq!(settings.style(s), shared.style(s), "{} hc {hc}", s.name());
        }
        assert_eq!(settings.theme.list.row_radius, shared.theme.list.row_radius);
    }
}
