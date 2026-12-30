use std::collections::BTreeSet;
use std::sync::Arc;

use glasswork_check::{Screen, audit_change, audit_states};
use glasswork_core::Scale;
use glasswork_core::input::{Event, Point};
use glasswork_paint::{Painter, Quality};
use glasswork_render::Gpu;
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::scenes::{enter, scenes};
use tv_app::settings_registry::{Kind, kind_of, visible_categories, visible_rows};
use tv_app::stage::Stage;

const SIZES: [(f32, f32); 2] = [(1920.0, 1080.0), (390.0, 844.0)];
const PARTS: usize = 8;
const SETTLE_FRAMES: usize = 8;

struct Walk {
    st: Stage,
    size: (f32, f32),
    dirty: Vec<String>,
    lit: usize,
}

impl Walk {
    fn new(size: (f32, f32)) -> Walk {
        Walk {
            st: Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap(),
            size,
            dirty: Vec::new(),
            lit: 0,
        }
    }

    fn shot(&mut self, app: &mut App) -> (Painter, Screen) {
        let (w, h) = self.size;
        app.controls.overlay.idle = 0.0;
        app.settle(1.0);
        self.st.reduced = true;
        let _ = app.paint(&mut self.st, w, h);
        tv_wait::until("the pictures to load", || {
            let _ = app.paint(&mut self.st, w, h);
            self.st.tex.in_flight() == 0
        });
        for _ in 0..SETTLE_FRAMES {
            app.controls.overlay.idle = 0.0;
            app.step(0.1);
            let _ = app.paint(&mut self.st, w, h);
        }
        let p = app.paint(&mut self.st, w, h);
        let factor = tv_app::layout::Layout::new(w, h, 0).scale;
        let scale = Scale {
            factor,
            width_dp: w / factor,
            height_dp: h / factor,
        };
        let screen = Screen::new(&p, scale)
            .base(tv_app::ui::ink())
            .controls(app.controls());
        (p, screen)
    }

    fn judge(&mut self, what: &str, app: &mut App, rest: Option<&(Painter, Screen)>) {
        let (p, screen) = self.shot(app);
        self.lit += screen
            .controls
            .iter()
            .filter(|c| c.state.has_cursor())
            .count();
        let (w, h) = self.size;
        for q in Quality::ALL {
            let screen = screen.clone().quality(q);
            let mut found = vec![audit_states(&mut self.st.r, &p, &screen)];
            for (c, ratio) in screen.state_ratios(&p) {
                if !c.state.is_rest() {
                    println!("{what} {w} {q:?}: {} {} {ratio:.2}:1", c.label, c.state);
                }
            }
            found
                .extend(rest.map(|(a, b)| audit_change((a, &b.clone().quality(q)), (&p, &screen))));
            for r in found.iter().filter(|r| !r.is_clean()) {
                self.dirty
                    .push(format!("{what} {w}x{h} {q:?}: {}", r.message()));
            }
        }
    }

    fn cells(&mut self, what: &str, app: &mut App) {
        let rest = self.shot(app);
        self.judge(what, app, None);
        if app.playback.is_active() {
            for stop in app.player_stops() {
                let name = format!("{what} on {stop:?}");
                app.controls.overlay.skip_focused = false;
                app.controls.overlay.card_focused = false;
                app.controls.overlay.focus = stop;
                self.judge(&name, app, Some(&rest));
            }
            if app.player_hits.skip.is_some() {
                app.controls.overlay.skip_focused = true;
                self.judge(&format!("{what} on skip"), app, None);
                app.controls.overlay.skip_focused = false;
            }
            if app.player_hits.card.is_some() {
                app.controls.overlay.card_focused = true;
                self.judge(&format!("{what} on the next card"), app, None);
            }
            return;
        }
        let mut done = BTreeSet::new();
        while let Some(cell) = app.focus_cells().into_iter().find(|c| !done.contains(c)) {
            done.insert(cell);
            app.focus_slot(cell.0, cell.1);
            self.judge(&format!("{what} at {cell:?}"), app, Some(&rest));
        }
    }

    fn pointer(&mut self, what: &str, app: &mut App) {
        let _ = self.shot(app);
        for (row, col) in app.shown_cells() {
            let Some(at) = app.slot_center(row, col) else {
                continue;
            };
            let (x, y) = (at.x + 1.0, at.y + 1.0);
            app.input(Event::PointerMoved(Point { x, y }));
            app.input(Event::PointerMoved(at));
            self.judge(&format!("{what} pointer at {row},{col}"), app, None);
        }
    }

    fn finish(self, what: &str) {
        println!("{what}: {} lit controls judged", self.lit);
        assert!(self.lit > 0, "{what}: nothing was ever lit");
        assert!(self.dirty.is_empty(), "{}", self.dirty.join("\n"));
    }
}

fn walk_scenes(part: usize) {
    for size in SIZES {
        let mut w = Walk::new(size);
        for scene in scenes().iter().skip(part).step_by(PARTS) {
            let mut app = App::stress();
            tv_app::stills::freeze(&mut app);
            app.wait_loaded();
            enter(&mut app, scene).unwrap();
            w.cells(scene.name, &mut app);
        }
        w.finish("scenes");
    }
}

#[test]
fn every_lit_control_is_visible_on_the_first_scenes() {
    walk_scenes(0);
}

#[test]
fn every_lit_control_is_visible_on_the_second_scenes() {
    walk_scenes(1);
}

#[test]
fn every_lit_control_is_visible_on_the_third_scenes() {
    walk_scenes(2);
}

#[test]
fn every_lit_control_is_visible_on_the_fourth_scenes() {
    walk_scenes(3);
}

#[test]
fn every_lit_control_is_visible_on_the_fifth_scenes() {
    walk_scenes(4);
}

#[test]
fn every_lit_control_is_visible_on_the_sixth_scenes() {
    walk_scenes(5);
}

#[test]
fn every_lit_control_is_visible_on_the_seventh_scenes() {
    walk_scenes(6);
}

#[test]
fn every_lit_control_is_visible_on_the_eighth_scenes() {
    walk_scenes(7);
}

#[test]
fn every_hovered_control_is_visible_on_each_kind_of_page() {
    let mut w = Walk::new(SIZES[0]);
    for name in [
        "home",
        "movies",
        "live",
        "settings",
        "sources_add",
        "sources_keyboard",
        "search_results",
        "details_long_movie",
    ] {
        let mut app = App::stress();
        tv_app::stills::freeze(&mut app);
        app.wait_loaded();
        let scene = scenes().into_iter().find(|s| s.name == name).unwrap();
        enter(&mut app, &scene).unwrap();
        w.pointer(name, &mut app);
    }
    w.finish("pointer");
}

#[test]
fn every_settings_row_is_visible_when_focused_on_a_tv() {
    walk_settings(SIZES[0], false);
}

#[test]
fn every_settings_row_is_visible_when_focused_on_a_tv_in_high_contrast() {
    walk_settings(SIZES[0], true);
}

#[test]
fn every_settings_row_is_visible_when_focused_on_a_phone() {
    walk_settings(SIZES[1], false);
}

#[test]
fn every_settings_row_is_visible_when_focused_on_a_phone_in_high_contrast() {
    walk_settings(SIZES[1], true);
}

fn walk_settings(size: (f32, f32), high: bool) {
    let mut kinds = BTreeSet::new();
    let mut w = Walk::new(size);
    let mut app = App::stress();
    tv_app::stills::freeze(&mut app);
    app.wait_loaded();
    app.env.settings.high_contrast = high;
    app.open_tab(Destination::Settings.index());
    app.settle(0.3);
    w.cells("sources", &mut app);
    let ctx = app.settings_view().unwrap().context();
    for id in visible_categories(&ctx) {
        for pref in visible_rows(id, &ctx) {
            if kind_of(pref) == Some(Kind::Info) {
                continue;
            }
            app.go_to_settings_row(pref);
            assert_eq!(app.settings_view().unwrap().focused_pref(), Some(pref));
            kinds.insert(format!("{:?}", kind_of(pref).unwrap()));
            w.judge(&format!("{} high={high}", pref.label()), &mut app, None);
        }
    }
    w.finish("settings");
    for k in [
        Kind::Toggle,
        Kind::Choice,
        Kind::Picker,
        Kind::Number,
        Kind::Open,
        Kind::Action,
    ] {
        assert!(kinds.contains(&format!("{k:?}")), "{k:?} not in {kinds:?}");
    }
}
