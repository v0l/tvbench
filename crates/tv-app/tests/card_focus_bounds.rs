use std::sync::Arc;

use glass_bench_core::Rect;
use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, Point};
use glass_bench_render::{Gpu, Painter};
use tv_app::app::App;
use tv_app::layout::Layout;
use tv_app::stage::Stage;

const SIZES: [(f32, f32); 4] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (1930.0, 1080.0),
    (390.0, 844.0),
];
const CAPTION: f32 = 40.0;
const SCREENS: [(&str, usize, usize); 4] = [
    ("home", 1, 2),
    ("movies", 2, 1),
    ("library", 4, 1),
    ("search", 0, 4),
];

struct Measure {
    card: Rect,
    reach: Rect,
}

fn frame(app: &mut App, st: &mut Stage, w: f32, h: f32) -> Painter {
    app.settle(1.5);
    st.begin_frame(1.0 / 60.0);
    let p = app.paint(st, w, h);
    app.step(1.0 / 60.0);
    p
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

fn measure(app: &App, p: &Painter, w: f32, h: f32) -> Option<Measure> {
    let lay = Layout::new(w, h, 0);
    let (row, col) = app.focused()?;
    let slot = app.slot_rect(row, col)?;
    let (x0, x1) = (slot.x * lay.scale, slot.right() * lay.scale);
    let (caption, grow) = if phone_page(app) {
        (0.0, 1.0)
    } else {
        (
            CAPTION,
            1.0 + tv_app::ui::skin().theme.card.focus_scale_gain,
        )
    };
    let mid_y = (slot.y + (slot.h - caption) * 0.5) * lay.scale;
    let tall = (slot.h - caption) * lay.scale * grow;
    let card = p.panel_rects().into_iter().find(|r| {
        let (cx, cy) = r.center();
        (r.h - tall).abs() < 1.5
            && (cy - mid_y).abs() < 2.0
            && cx + r.w * 0.5 > x0
            && cx - r.w * 0.5 < x1
            && r.x < (x0 + x1) * 0.5
            && r.right() > (x0 + x1) * 0.5
    })?;
    let (cx, _) = card.center();
    let reach = p
        .ring_rects()
        .into_iter()
        .filter(|r| {
            let (qx, qy) = r.center();
            (qx - cx).abs() < 1.0
                && (qy - mid_y).abs() < card.h * 0.2
                && r.w >= card.w - 1.0
                && r.w < card.w * 1.2
        })
        .fold(card, union);
    Some(Measure { card, reach })
}

fn rest(app: &App, p: &Painter, w: f32, h: f32, at: Point) -> Option<Rect> {
    let lay = Layout::new(w, h, 0);
    let grow = 1.0 + tv_app::ui::skin().theme.card.focus_scale_gain;
    let (row, col) = app.focused()?;
    let focused_left = app.slot_rect(row, col)?.x * lay.scale;
    p.panel_rects().into_iter().find(|r| {
        let ratio = r.w / r.h.max(1.0);
        r.x <= at.x
            && at.x <= r.right()
            && r.y <= at.y
            && at.y <= r.bottom()
            && (r.x - focused_left).abs() > r.w * (grow - 1.0)
            && (0.6..1.8).contains(&ratio)
            && r.w > 100.0 * lay.scale
            && r.h > 100.0 * lay.scale
    })
}

fn overflow(r: Rect, w: f32, h: f32) -> f32 {
    (-r.x)
        .max(-r.y)
        .max(r.right() - w)
        .max(r.bottom() - h)
        .max(0.0)
}

fn open(tab: usize, first_card_row: usize) -> App {
    let mut app = App::new();
    app.wait_loaded();
    app.open_tab(tab);
    if tab == 0 {
        app.type_text("the");
    }
    app.wait_loaded();
    app.settle(0.5);
    for _ in 0..12 {
        if app.focused().is_some_and(|f| f.0 >= first_card_row) {
            break;
        }
        app.press(Key::Down);
        app.settle(0.3);
    }
    app
}

fn phone_page(app: &App) -> bool {
    app.phone_home().is_some() || app.phone_library().is_some() || app.phone_search().is_some()
}

fn on_a_card(app: &App) -> bool {
    if !phone_page(app) {
        return true;
    }
    let Some(slot) = app.focused().and_then(|f| app.slot_rect(f.0, f.1)) else {
        return false;
    };
    let k = app.env.screen.density / app.env.layout.scale;
    if let Some(home) = app.phone_home() {
        return home.phone_targets().iter().any(|(cell, r)| {
            matches!(cell, tv_app::view_home::Cell::Item(..))
                && (r.x * k - slot.x).abs() < 1.0
                && (r.y * k - slot.y).abs() < 1.0
        });
    }
    if let Some(search) = app.phone_search() {
        return search.phone_targets().iter().any(|(cell, r)| {
            matches!(cell, tv_app::view_search::Cell::Item(_))
                && (r.x * k - slot.x).abs() < 1.0
                && (r.y * k - slot.y).abs() < 1.0
        });
    }
    app.phone_library().is_some_and(|lib| {
        lib.phone_targets().iter().any(|(cell, r)| {
            matches!(cell, tv_app::view_library::Cell::Item(..))
                && (r.x * k - slot.x).abs() < 1.0
                && (r.y * k - slot.y).abs() < 1.0
        })
    })
}

fn step(app: &mut App, st: &mut Stage, w: f32, h: f32, key: Key) -> bool {
    let before = app.focused();
    app.press(key);
    frame(app, st, w, h);
    app.focused() != before
}

#[test]
fn a_focused_or_hovered_card_never_grows_past_the_window() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut bad = Vec::new();
    println!("screen how size row col card_x card_y card_w card_h overflow_px");
    for (screen, tab, first) in SCREENS {
        for (w, h) in SIZES {
            let mut app = open(tab, first);
            frame(&mut app, &mut st, w, h);
            let mut seen = 0;
            let mut report = |how: &str, app: &App, p: &Painter, rest_over: f32| {
                let (row, col) = app.focused().unwrap();
                if (row < first && !phone_page(app)) || !on_a_card(app) {
                    return;
                }
                let Some(m) = measure(app, p, w, h) else {
                    bad.push(format!("{screen} {how} {w}x{h} {row},{col}: no card drawn"));
                    return;
                };
                let over = overflow(m.reach, w, h);
                let c = m.card;
                println!(
                    "{screen} {how} {w}x{h} {row} {col} {:.1} {:.1} {:.1} {:.1} {over:.1} {rest_over:.1}",
                    c.x, c.y, c.w, c.h
                );
                if over > rest_over + 0.5 {
                    bad.push(format!(
                        "{screen} {how} {w}x{h} {row},{col}: {over:.1} px past the window, {rest_over:.1} at rest"
                    ));
                }
                seen += 1;
            };
            loop {
                while step(&mut app, &mut st, w, h, Key::Left)
                    && app.focused().is_some_and(|f| f.1 > 0)
                {}
                loop {
                    let p = frame(&mut app, &mut st, w, h);
                    report("focus", &app, &p, 0.0);
                    let row = app.focused().unwrap().0;
                    if !step(&mut app, &mut st, w, h, Key::Right) || app.focused().unwrap().0 != row
                    {
                        break;
                    }
                }
                if !step(&mut app, &mut st, w, h, Key::Down) {
                    break;
                }
            }
            let mut app = open(tab, first);
            loop {
                frame(&mut app, &mut st, w, h);
                let row = app.focused().unwrap().0;
                for col in 0..64 {
                    let Some(at) = app.slot_center(row, col) else {
                        continue;
                    };
                    app.input(Event::PointerMoved(Point { x: 1.0, y: 1.0 }));
                    let before = frame(&mut app, &mut st, w, h);
                    let rest_over =
                        rest(&app, &before, w, h, at).map_or(0.0, |r| overflow(r, w, h));
                    app.input(Event::PointerMoved(Point {
                        x: at.x - 1.0,
                        y: at.y,
                    }));
                    app.input(Event::PointerMoved(at));
                    let p = frame(&mut app, &mut st, w, h);
                    if app.focused() == Some((row, col)) {
                        report("hover", &app, &p, rest_over);
                    }
                }
                if !step(&mut app, &mut st, w, h, Key::Down) {
                    break;
                }
            }
            assert!(seen > 0, "{screen} {w}x{h}: no card measured");
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
