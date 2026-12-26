use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Device, Event, Point, TouchPhase};
use glass_bench_core::scale::MIN_TOUCH_DP;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_app::view_home::{Cell, Filter};

const PHONES: [(f32, f32, f32, [f32; 4]); 5] = [
    (390.0, 844.0, 1.0, [0.0, 47.0, 0.0, 34.0]),
    (412.0, 900.0, 1.0, [0.0, 24.0, 0.0, 48.0]),
    (1008.0, 2244.0, 2.25, [0.0, 40.0, 0.0, 24.0]),
    (844.0, 390.0, 1.0, [48.0, 0.0, 0.0, 21.0]),
    (320.0, 568.0, 1.0, [0.0; 4]),
];

struct Phone {
    app: App,
    st: Stage,
    w: f32,
    h: f32,
    density: f32,
}

impl Phone {
    fn new(w: f32, h: f32, density: f32, safe: [f32; 4]) -> Phone {
        let mut app = App::stress();
        app.set_screen_facts(density, safe);
        app.wait_loaded();
        let mut p = Phone {
            app,
            st: Stage::new().unwrap(),
            w,
            h,
            density,
        };
        p.frames(3);
        p
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.settle(0.05);
            self.st.begin_frame(1.0 / 60.0);
            self.app.paint(&mut self.st, self.w, self.h);
        }
    }

    fn targets(&self) -> Vec<(Cell, Rect)> {
        self.app
            .phone_home()
            .expect("the phone home")
            .phone_targets()
            .to_vec()
    }

    fn rect(&self, cell: Cell) -> Rect {
        self.targets()
            .into_iter()
            .find(|(c, _)| *c == cell)
            .unwrap_or_else(|| panic!("no {cell:?} on screen"))
            .1
    }

    fn point(&self, cell: Cell) -> Point {
        let (x, y) = self.rect(cell).center();
        Point {
            x: x * self.density,
            y: y * self.density,
        }
    }

    fn touch(&mut self, phase: TouchPhase, at: Point) {
        self.app.input(Event::Touch { id: 1, phase, at });
    }

    fn tap(&mut self, cell: Cell) {
        let at = self.point(cell);
        self.touch(TouchPhase::Started, at);
        self.touch(TouchPhase::Ended, at);
        self.frames(3);
    }

    fn filter(&self) -> Filter {
        self.app.phone_home().unwrap().phone_filter().unwrap()
    }
}

#[test]
fn every_phone_target_is_touch_sized_inside_the_safe_area() {
    for (w, h, density, safe) in PHONES {
        let p = Phone::new(w, h, density, safe);
        let (dw, dh) = (w / density, h / density);
        let targets = p.targets();
        for want in [Cell::Settings, Cell::Search, Cell::Filter(Filter::Live)] {
            assert!(targets.iter().any(|(c, _)| *c == want), "{w}x{h} {want:?}");
        }
        for (cell, r) in &targets {
            assert!(
                r.w >= MIN_TOUCH_DP && r.h >= MIN_TOUCH_DP,
                "{w}x{h} {cell:?}: {r:?} is under {MIN_TOUCH_DP} dp"
            );
            assert!(
                r.x >= safe[0] - 0.5 && r.right() <= dw - safe[2] + 0.5,
                "{w}x{h} {cell:?}: {r:?} crosses a side inset"
            );
        }
        assert!(p.rect(Cell::Search).y >= safe[1], "{w}x{h}");
        assert!(p.rect(Cell::Settings).y >= safe[1], "{w}x{h}");
        assert!(dh > safe[1] + safe[3]);
    }
}

#[test]
fn a_tv_sized_window_keeps_the_tv_home() {
    for (w, h, density) in [
        (1280.0, 800.0, 1.0),
        (1920.0, 1080.0, 1.0),
        (1920.0, 1080.0, 2.0),
        (3840.0, 2160.0, 1.0),
    ] {
        let p = Phone::new(w, h, density, [0.0; 4]);
        assert!(p.app.phone_home().is_none(), "{w}x{h} at {density}");
        assert!(p.app.menu_rect().is_some(), "{w}x{h}: the top bar");
    }
}

#[test]
fn a_tap_on_a_chip_filters_and_a_tap_on_a_poster_opens_details() {
    for (w, h, density, safe) in [PHONES[0], PHONES[2]] {
        let mut p = Phone::new(w, h, density, safe);
        p.tap(Cell::Filter(Filter::Movies));
        assert_eq!(p.filter(), Filter::Movies);
        assert_eq!(p.app.device(), Device::Touch);
        let poster = p
            .targets()
            .into_iter()
            .map(|(c, _)| c)
            .find(|c| matches!(c, Cell::Item(..)))
            .expect("a movie poster");
        p.tap(poster);
        assert_eq!(p.app.details_open(), 1, "{w}x{h}");
        p.app.press(Key::Back);
        p.frames(30);
        assert_eq!(p.app.details_open(), 0, "{w}x{h}");
        assert_eq!(p.filter(), Filter::Movies, "{w}x{h}");
    }
}

#[test]
fn resume_starts_playback() {
    let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
    p.tap(Cell::Resume);
    assert!(p.app.playing.is_some());
}

#[test]
fn every_section_is_reachable_by_touch_and_back_returns_home() {
    for (cell, screen) in [
        (Cell::Settings, "settings"),
        (Cell::Search, "search"),
        (Cell::Filter(Filter::Live), "live"),
        (Cell::LibraryAll, "library"),
    ] {
        let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
        p.tap(cell);
        assert_eq!(p.app.screen_name(), screen);
        p.app.back_pressed();
        p.frames(3);
        for _ in 0..3 {
            if p.app.screen_name() == "home" {
                break;
            }
            p.app.back_pressed();
            p.frames(3);
        }
        assert_eq!(p.app.screen_name(), "home", "back from {screen}");
    }
}

#[test]
fn a_drag_scrolls_the_page() {
    let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
    let chips = p.rect(Cell::Filter(Filter::All));
    p.touch(TouchPhase::Started, Point { x: 200.0, y: 700.0 });
    for y in [650.0, 560.0, 450.0, 300.0] {
        p.touch(TouchPhase::Moved, Point { x: 200.0, y });
        p.frames(1);
    }
    p.touch(TouchPhase::Ended, Point { x: 200.0, y: 300.0 });
    p.frames(30);
    assert!(p.rect(Cell::Filter(Filter::All)).y < chips.y - 200.0);
    assert_eq!(p.app.details_open(), 0);
}

#[test]
fn keys_keep_the_focused_phone_row_on_the_anchor_line() {
    for (w, h) in [(390.0, 844.0), (844.0, 390.0)] {
        let mut p = Phone::new(w, h, 1.0, [0.0; 4]);
        let tall = tv_app::layout::Layout::new(w, h, 0).h;
        let mut centres = Vec::new();
        for _ in 0..8 {
            p.app.press(Key::Down);
            p.frames(20);
            let (row, col) = p.app.focused().unwrap();
            let r = p
                .app
                .slot_rect(row, col)
                .expect("the focused cell is drawn");
            centres.push(r.center().1 / tall);
        }
        let anchor = tv_core::scroll::ANCHOR;
        for c in &centres[4..] {
            assert!((c - anchor).abs() < 0.03, "{w}x{h}: {centres:?}");
        }
    }
}

#[test]
fn keys_walk_the_phone_home_and_open_what_is_focused() {
    let mut p = Phone::new(390.0, 844.0, 1.0, [0.0; 4]);
    p.app.press(Key::Down);
    p.frames(3);
    p.app.press(Key::Down);
    p.frames(3);
    p.app.press(Key::Select);
    p.frames(3);
    assert_eq!(p.app.details_open(), 1);
}
