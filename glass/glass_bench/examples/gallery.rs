mod common;

use std::path::PathBuf;
use std::sync::Arc;

use glass_bench::render::image_out::write_png;
use glass_bench::ui::{blur_ramp, button, glass, message, pill, skeleton_row, tab_bar, toast};
use glass_bench::{
    Color, FocusAnim, Gpu, Key, Painter, Rect, Renderer, Scale, Skin, TextStyle, Theme,
};

const TABS: [&str; 5] = ["Search", "Home", "Movies", "Shows", "Settings"];

fn gallery(r: &mut Renderer, skin: &Skin, w: f32, h: f32) -> Painter {
    let th = skin.theme;
    let sc = Scale::fit(w, h, 1080.0, 1500.0);
    let mut p = Painter::new(w, h);
    p.fill(Rect::new(0.0, 0.0, w, h), 0.0, th.ink);
    p.gradient(
        Rect::new(0.0, 0.0, w, h),
        0.0,
        th.accent.alpha(0.35),
        th.ink,
        100.0,
    );
    p.push_scale_about(0.0, 0.0, sc.factor);
    p.snapshot_backdrop();
    glass(
        &mut p,
        skin,
        Rect::new(96.0, 44.0, 1180.0, 88.0),
        th.radii.panel,
        0.15,
    );
    let mut anim = FocusAnim::new();
    anim.step(0.0, true);
    tab_bar(r, &mut p, skin, &TABS, &anim, None, 110.0, 48.0, 1);
    let mut x = 110.0;
    for (label, primary) in [("Play", true), ("More info", false)] {
        x += button(
            r, &mut p, skin, label, x, 200.0, 0.0, None, primary, th.accent,
        ) + 40.0;
    }
    button(
        r,
        &mut p,
        skin,
        "Focused",
        x,
        200.0,
        1.0,
        Some(0.5),
        false,
        th.accent,
    );
    message(
        &mut p,
        skin,
        110.0,
        340.0,
        "Nothing here yet",
        "Add a source to see it",
    );
    let mut px = 110.0;
    for (i, label) in ["4K", "HDR10", "Atmos"].iter().enumerate() {
        px += pill(r, &mut p, skin, px, 480.0, 44.0, label, i == 0) + th.spacing.pill_gap;
    }
    skeleton_row(&mut p, skin, 110.0, 600.0, 240.0, 140.0, 260.0, 5, 0.3);
    p.text(
        110.0,
        800.0,
        th.name,
        TextStyle::new(th.type_scale.title, th.type_scale.bold, skin.paper(0.9)),
    );
    blur_ramp(&mut p, Rect::new(0.0, 960.0, 1920.0, 120.0), 4);
    toast(
        r,
        &mut p,
        skin,
        Rect::new(0.0, 0.0, sc.width_dp, sc.height_dp),
        "Saved to library",
        1.0,
    );
    p.pop_transform();
    let _ = Color::WHITE;
    p
}

struct Window {
    skin: Skin,
}

impl common::Demo for Window {
    fn key(&mut self, key: Key) {
        if key == Key::Select {
            self.skin = Skin::new(if self.skin.theme.name == "cinema" {
                Theme::daylight()
            } else {
                Theme::cinema()
            });
        }
    }

    fn frame(&mut self, r: &mut Renderer, _dt: f32, w: f32, h: f32) -> Painter {
        gallery(r, &self.skin, w, h)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--window") {
        common::run_window(Window {
            skin: Skin::new(Theme::cinema()),
        });
        return;
    }
    let out = PathBuf::from(args.first().cloned().unwrap_or("out/gallery".into()));
    let mut r = Renderer::new(Arc::new(Gpu::headless().unwrap())).unwrap();
    for theme in [Theme::cinema(), Theme::daylight()] {
        let p = gallery(&mut r, &Skin::new(theme), 960.0, 540.0);
        r.render(&p).unwrap();
        let (w, h, rgba) = r.read_rgba().unwrap();
        let path = out.join(format!("{}.png", theme.name));
        write_png(&path, w, h, &rgba).unwrap();
        println!("{}", path.display());
    }
}
