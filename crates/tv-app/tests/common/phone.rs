#![allow(dead_code)]

use glass_bench_core::geom::Rect;
use glass_bench_core::input::{Event, Point, TouchPhase};
use tv_app::app::App;
use tv_app::stage::Stage;

pub const PHONES: [(f32, f32, f32, [f32; 4]); 5] = [
    (390.0, 844.0, 1.0, [0.0, 47.0, 0.0, 34.0]),
    (412.0, 900.0, 1.0, [0.0, 24.0, 0.0, 48.0]),
    (1008.0, 2244.0, 2.25, [0.0, 40.0, 0.0, 24.0]),
    (844.0, 390.0, 1.0, [48.0, 0.0, 0.0, 21.0]),
    (320.0, 568.0, 1.0, [0.0; 4]),
];

pub struct Phone {
    pub app: App,
    pub st: Stage,
    pub w: f32,
    pub h: f32,
    pub density: f32,
}

impl Phone {
    pub fn new(w: f32, h: f32, density: f32, safe: [f32; 4]) -> Phone {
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

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.input_tick(0.05);
            self.app.settle(0.05);
            self.st.begin_frame(1.0 / 60.0);
            self.app.paint(&mut self.st, self.w, self.h);
        }
    }

    pub fn wait_art(&mut self) {
        tv_wait::until("the card art to load", || {
            self.frames(1);
            self.st.tex.in_flight() == 0
        });
        self.frames(8);
    }

    pub fn touch(&mut self, phase: TouchPhase, x: f32, y: f32) {
        self.app.input(Event::Touch {
            id: 1,
            phase,
            at: Point {
                x: x * self.density,
                y: y * self.density,
            },
        });
    }

    pub fn still(&mut self, name: &str) {
        let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
            return;
        };
        self.frames(6);
        self.st.begin_frame(1.0 / 60.0);
        let painter = self.app.paint(&mut self.st, self.w, self.h);
        self.st.r.render(&painter).unwrap();
        let (fw, fh, rgba) = self.st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("{name}_{}x{}.png", self.w, self.h));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }

    pub fn tap_rect(&mut self, r: Rect) {
        let (x, y) = r.center();
        self.touch(TouchPhase::Started, x, y);
        self.touch(TouchPhase::Ended, x, y);
        self.frames(3);
    }

    pub fn pan(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.touch(TouchPhase::Started, from.0, from.1);
        for _ in 0..8 {
            self.touch(TouchPhase::Moved, to.0, to.1);
            self.frames(2);
        }
        self.touch(TouchPhase::Ended, to.0, to.1);
        self.frames(12);
    }

    pub fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.touch(TouchPhase::Started, from.0, from.1);
        for step in 1..=4 {
            let t = step as f32 / 4.0;
            let (x, y) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            self.app.input_tick(1.0 / 60.0);
            self.touch(TouchPhase::Moved, x, y);
        }
        self.touch(TouchPhase::Ended, to.0, to.1);
    }
}
