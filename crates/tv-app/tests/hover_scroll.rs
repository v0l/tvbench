use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::focus::Key;
use tv_core::geom::Rect;
use tv_core::input::{Event, KeyName, Mods, Point};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;
const W: f32 = 1280.0;
const H: f32 = 720.0;

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
}

fn channels(n: usize) -> Vec<EpgChannel> {
    (1..=n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            let mut t = T0 - 3600;
            while t < T0 + 86400 {
                c.events.push(EpgEvent::new(t, t + 1800, &format!("Programme {i} {t}")));
                t += 1800;
            }
            c.guide_loaded = true;
            c
        })
        .collect()
}

fn live() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(EpgModel::new(channels(200), T0 + 600, 3 * 3600));
    a.settle(0.3);
    a
}

fn stress_on(d: Destination) -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn app_for(name: &str) -> App {
    match name {
        "live" => live(),
        "library" => stress_on(Destination::Library),
        "movies" => stress_on(Destination::Movies),
        "settings" => {
            let mut a = App::new();
            a.wait_loaded();
            a.open_tab(Destination::Settings.index());
            a.wait_loaded();
            a.settle(0.5);
            a
        }
        _ => {
            let mut a = App::stress();
            a.wait_loaded();
            a.open_tab(Destination::Search.index());
            a.wait_loaded();
            a.settle(0.3);
            for c in "a".chars() {
                a.input(Event::Text(c.to_string()));
            }
            a.settle(1.5);
            a
        }
    }
}

fn snapshot(a: &App) -> Vec<((usize, usize), Rect)> {
    a.focus_cells()
        .into_iter()
        .filter_map(|(r, c)| a.slot_rect(r, c).map(|rect| ((r, c), rect)))
        .collect()
}

fn move_to(a: &mut App, p: Point) {
    a.input(Event::PointerMoved(p));
}

fn key(a: &mut App, k: KeyName) {
    for down in [true, false] {
        a.input(Event::Key {
            key: k,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
}

fn wheel(a: &mut App, dy: f32) {
    a.input(Event::Wheel {
        dx: 0.0,
        dy,
        lines: true,
        mods: Mods::default(),
    });
}

fn lower_cells(a: &App, h: f32) -> Vec<(usize, usize)> {
    a.focus_cells()
        .into_iter()
        .filter(|(r, c)| {
            *r < tv_app::view_settings::COLUMN_BASE
                && a.slot_center(*r, *c)
                .is_some_and(|p| p.y > h * 0.45 && p.y < h * 0.95 && p.x > 0.0)
        })
        .collect()
}

fn unmoved(before: &[((usize, usize), Rect)], a: &App) -> Result<(), String> {
    for ((r, c), rect) in before {
        if let Some(now) = a.slot_rect(*r, *c)
            && ((now.y - rect.y).abs() > 0.5 || (now.x - rect.x).abs() > 0.5)
        {
            return Err(format!("cell {r},{c} moved from {rect:?} to {now:?}"));
        }
    }
    Ok(())
}

#[test]
fn moving_the_pointer_over_the_rows_never_scrolls_any_screen() {
    let mut st = stage();
    for name in ["live", "library", "movies", "settings", "search"] {
        let mut a = app_for(name);
        frames(&mut a, &mut st, W, H, 20);
        let before = snapshot(&a);
        assert!(!before.is_empty(), "{name}: nothing drawn");
        let cells = lower_cells(&a, H);
        assert!(!cells.is_empty(), "{name}: no row below the anchor line");
        for (r, c) in cells.iter().cycle().take(30) {
            let p = a.slot_center(*r, *c).unwrap();
            move_to(&mut a, p);
            frames(&mut a, &mut st, W, H, 8);
            if let Err(e) = unmoved(&before, &a) {
                panic!("{name}: pointer move scrolled: {e}");
            }
        }
        frames(&mut a, &mut st, W, H, 90);
        if let Err(e) = unmoved(&before, &a) {
            panic!("{name}: a still pointer kept scrolling: {e}");
        }
    }
}

#[test]
fn a_still_pointer_over_a_long_live_list_holds_the_offset() {
    let mut st = stage();
    let mut a = live();
    frames(&mut a, &mut st, W, H, 20);
    let cells = lower_cells(&a, H);
    let (r, c) = cells[cells.len() / 2];
    let p = a.slot_center(r, c).unwrap();
    move_to(&mut a, p);
    frames(&mut a, &mut st, W, H, 2);
    let held = a.live_view().unwrap().scroll_offset();
    for _ in 0..120 {
        frames(&mut a, &mut st, W, H, 1);
        assert_eq!(a.live_view().unwrap().scroll_offset(), held);
    }
}

#[test]
fn wheel_then_pointer_then_click_then_keys_on_the_live_list() {
    let mut st = stage();
    let mut a = live();
    frames(&mut a, &mut st, W, H, 20);
    let start = a.live_view().unwrap().scroll_offset();
    assert_eq!(start, 0.0);

    wheel(&mut a, -3.0);
    frames(&mut a, &mut st, W, H, 60);
    let wheeled = a.live_view().unwrap().scroll_offset();
    assert!(wheeled > 0.0, "wheel down scrolls the list");
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().scroll_offset(), wheeled, "and it stops");

    let cells = lower_cells(&a, H);
    let mut seen = Vec::new();
    for (r, c) in cells.iter().take(6) {
        let p = a.slot_center(*r, *c).unwrap();
        move_to(&mut a, p);
        frames(&mut a, &mut st, W, H, 6);
        seen.push(a.focused());
        assert_eq!(a.live_view().unwrap().scroll_offset(), wheeled);
    }
    seen.dedup();
    assert!(seen.len() > 1, "the highlight follows the pointer: {seen:?}");

    let (r, c) = cells[0];
    let p = a.slot_center(r, c).unwrap();
    a.input(Event::PointerMoved(p));
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: tv_core::input::Button::Left,
            down,
        });
    }
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().scroll_offset(), wheeled, "a click does not recentre");
    let clicked = a.live_view().unwrap().model.focus_row();

    key(&mut a, KeyName::Down);
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().model.focus_row(), clicked + 1);
    key(&mut a, KeyName::Up);
    key(&mut a, KeyName::Up);
    frames(&mut a, &mut st, W, H, 60);
    assert_eq!(a.live_view().unwrap().model.focus_row(), clicked - 1);
    let _ = Key::Down;
}
