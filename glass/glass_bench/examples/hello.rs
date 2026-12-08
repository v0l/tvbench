mod common;

use glass_bench::ui::{button, glass, tab_bar};
use glass_bench::{
    Color, FocusAnim, FocusGrid, Key, Painter, Rect, Renderer, RowSpec, Scale, Skin, TextStyle,
    Theme,
};

const CARDS: usize = 8;
const TABS: [&str; 4] = ["Home", "Movies", "Shows", "Settings"];

struct Hello {
    skin: Skin,
    grid: FocusGrid,
    anim: FocusAnim,
    clock: f32,
}

impl common::Demo for Hello {
    fn key(&mut self, key: Key) {
        self.grid.press(key);
        self.anim.moved_to(self.grid.focus());
        if key == Key::Select {
            self.skin = Skin::new(if self.skin.theme.name == "cinema" {
                Theme::daylight()
            } else {
                Theme::cinema()
            });
        }
    }

    fn frame(&mut self, r: &mut Renderer, dt: f32, w: f32, h: f32) -> Painter {
        self.clock += dt;
        self.anim.sync(&self.grid, false);
        self.anim.step(dt, false);
        let sc = Scale::fit(w, h, 1080.0, 1500.0);
        let mut p = Painter::new(w, h);
        p.fill(Rect::new(0.0, 0.0, w, h), 0.0, self.skin.theme.ink);
        p.push_scale_about(0.0, 0.0, sc.factor);
        tab_bar(
            r, &mut p, &self.skin, &TABS, &self.anim, None, 110.0, 48.0, 0,
        );
        let focus = self.grid.focus();
        let pitch = 300.0;
        let scroll = (focus.col as f32 * pitch - 700.0).max(0.0);
        for i in 0..CARDS {
            let rect = Rect::new(110.0 + i as f32 * pitch - scroll, 420.0, 260.0, 380.0);
            let f = self.anim.amt(focus.row, i).clamp(0.0, 1.0);
            let hue = i as f32 / CARDS as f32;
            let a = Color::new(0.2 + 0.5 * hue, 0.3, 0.8 - 0.5 * hue, 1.0);
            p.push_scale_about(rect.center().0, rect.center().1, 1.0 + 0.1 * f);
            p.shadow(
                rect,
                20.0,
                30.0 + 60.0 * f,
                Color::BLACK.alpha(0.5),
                0.0,
                20.0,
            );
            p.gradient(rect, 20.0, a, a.mix(Color::BLACK, 0.5), 160.0);
            glass(
                &mut p,
                &self.skin,
                Rect::new(rect.x, rect.bottom() - 80.0, rect.w, 80.0),
                20.0,
                0.2,
            );
            let label = format!("Card {}", i + 1);
            p.text(
                rect.x + 20.0,
                rect.bottom() - 60.0,
                &label,
                TextStyle::new(30.0, 700, self.skin.paper(1.0)).width(220.0),
            );
            p.pop_transform();
        }
        button(
            r,
            &mut p,
            &self.skin,
            "Select swaps theme",
            110.0,
            200.0,
            0.0,
            None,
            true,
            self.skin.theme.accent,
        );
        p.pop_transform();
        p
    }
}

fn main() {
    let grid = FocusGrid::new(vec![RowSpec::strip(CARDS)]);
    common::run_window(Hello {
        skin: Skin::new(Theme::cinema()),
        grid,
        anim: FocusAnim::new(),
        clock: 0.0,
    });
}
