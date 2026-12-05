use std::path::PathBuf;

use anyhow::Result;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_render::frames::{Frame, contact_sheet, write_apng};
use tv_render::image_out::write_png;

struct Rec {
    st: Stage,
    app: App,
    frames: Vec<Frame>,
    w: f32,
    h: f32,
}

impl Rec {
    fn grab(&mut self) -> Result<Frame> {
        let p = self.app.paint(&mut self.st, self.w, self.h);
        self.st.r.render(&p)?;
        let (fw, fh, rgba) = self.st.r.read_rgba()?;
        Ok(Frame { w: fw, h: fh, rgba })
    }

    fn run(&mut self, frames: usize) -> Result<()> {
        for _ in 0..frames {
            let f = self.grab()?;
            self.frames.push(f);
            self.app.step(1.0 / 60.0);
        }
        Ok(())
    }

    fn press(&mut self, k: Key) {
        self.app.press(k);
    }
}

fn save_seq(out: &std::path::Path, name: &str, frames: &[Frame], pick: usize) -> Result<()> {
    write_apng(&out.join(format!("{name}.apng")), frames, 30)?;
    let step = (frames.len() / pick).max(1);
    let picks: Vec<&Frame> = (0..frames.len())
        .step_by(step)
        .take(pick)
        .map(|i| &frames[i])
        .collect();
    let sheet = contact_sheet(&picks, 4, 480, 10);
    write_png(
        &out.join(format!("{name}_sheet.png")),
        sheet.w,
        sheet.h,
        &sheet.rgba,
    )
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/app".into()));
    let st = Stage::new()?;
    let mut r = Rec {
        st,
        app: App::new(),
        frames: Vec::new(),
        w: 960.0,
        h: 540.0,
    };
    r.app.settle(1.0);

    r.frames.clear();
    r.run(10)?;
    r.press(Key::Down);
    r.run(30)?;
    r.press(Key::Right);
    r.run(30)?;
    r.press(Key::Right);
    r.run(40)?;
    save_seq(&out, "seq_home_focus", &r.frames, 12)?;

    r.frames.clear();
    r.run(8)?;
    r.press(Key::Select);
    r.run(45)?;
    r.run(30)?;
    save_seq(&out, "seq_open_details", &r.frames, 12)?;

    r.frames.clear();
    r.run(5)?;
    r.press(Key::Back);
    r.run(40)?;
    save_seq(&out, "seq_close_details", &r.frames, 8)?;

    r.frames.clear();
    r.run(5)?;
    for _ in 0..6 {
        r.press(Key::Right);
        r.run(12)?;
    }
    r.run(20)?;
    save_seq(&out, "seq_row_scroll", &r.frames, 12)?;

    r.w = 1920.0;
    r.h = 1080.0;
    let mut app = App::new();
    app.settle(1.0);
    r.app = app;
    r.frames.clear();
    let shots = [
        ("home", vec![]),
        ("details", vec![Key::Down, Key::Down, Key::Select]),
        ("back_home", vec![Key::Back]),
    ];
    for (name, keys) in shots {
        for k in keys {
            r.press(k);
            r.run(2)?;
        }
        r.app.settle(1.2);
        let f = r.grab()?;
        write_png(
            &out.join(format!("screen_{name}_1080.png")),
            f.w,
            f.h,
            &f.rgba,
        )?;
    }
    r.press(Key::Up);
    r.app.settle(0.5);
    for _ in 0..2 {
        r.press(Key::Up);
    }
    r.app.settle(0.5);
    r.press(Key::Select);
    r.app.settle(1.0);
    r.app.type_text("quiet");
    r.app.settle(0.6);
    let f = r.grab()?;
    write_png(&out.join("screen_search_1080.png"), f.w, f.h, &f.rgba)?;
    Ok(())
}
