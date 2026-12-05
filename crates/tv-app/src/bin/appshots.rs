use std::path::{Path, PathBuf};

use anyhow::Result;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_render::Quality;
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
    fn new(w: f32, h: f32) -> Result<Rec> {
        let q = Quality::from_env().unwrap_or(Quality::High);
        let mut st = Stage::new()?;
        st.r.quality = q;
        let mut app = App::new();
        app.wait_loaded();
        app.env.settings.quality = Some(q);
        Ok(Rec {
            st,
            app,
            frames: Vec::new(),
            w,
            h,
        })
    }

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

    fn settle_images(&mut self) -> Result<()> {
        self.app.wait_loaded();
        for _ in 0..90 {
            self.app.step(1.0 / 60.0);
            let _ = self.grab()?;
            if self.st.tex.in_flight() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for _ in 0..24 {
            self.app.step(1.0 / 60.0);
            let _ = self.grab()?;
        }
        Ok(())
    }

    fn shot(&mut self, out: &Path, name: &str) -> Result<()> {
        self.settle_images()?;
        let f = self.grab()?;
        write_png(&out.join(format!("{name}.png")), f.w, f.h, &f.rgba)
    }

    fn press(&mut self, keys: &[Key]) {
        for k in keys {
            self.app.press(*k);
            self.app.settle(0.05);
        }
    }
}

fn save_seq(out: &Path, name: &str, frames: &[Frame], pick: usize) -> Result<()> {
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

fn go_tab(r: &mut Rec, index: usize) {
    while r.app.screen_name() != "home" {
        r.press(&[Key::Back]);
        r.app.settle(0.2);
    }
    r.app.settle(1.0);
    r.press(&[Key::Up, Key::Up, Key::Up, Key::Up]);
    match index {
        0 => r.press(&[Key::Left]),
        1 => {}
        n => {
            for _ in 0..n - 1 {
                r.press(&[Key::Right]);
            }
        }
    }
    r.press(&[Key::Select]);
}

fn screens(out: &Path, w: f32, h: f32, tag: &str) -> Result<()> {
    let mut r = Rec::new(w, h)?;
    r.app.settle(0.5);
    r.shot(out, &format!("home_{tag}"))?;
    r.press(&[Key::Down, Key::Down, Key::Right]);
    r.shot(out, &format!("home_focus_{tag}"))?;
    r.press(&[Key::Select]);
    r.shot(out, &format!("details_{tag}"))?;
    r.press(&[Key::Back]);
    r.app.settle(1.0);
    go_tab(&mut r, 2);
    r.press(&[Key::Down, Key::Right]);
    r.shot(out, &format!("movies_{tag}"))?;
    go_tab(&mut r, 3);
    r.press(&[Key::Down, Key::Right]);
    r.shot(out, &format!("shows_{tag}"))?;
    go_tab(&mut r, 4);
    r.press(&[Key::Down, Key::Right, Key::Right]);
    r.shot(out, &format!("library_{tag}"))?;
    go_tab(&mut r, 0);
    r.app.type_text("ligh");
    r.shot(out, &format!("search_{tag}"))?;
    go_tab(&mut r, 5);
    r.shot(out, &format!("settings_{tag}"))?;
    Ok(())
}

fn transitions(out: &Path) -> Result<()> {
    let mut r = Rec::new(960.0, 540.0)?;
    r.app.settle(0.5);
    r.settle_images()?;
    r.frames.clear();
    r.run(10)?;
    r.app.press(Key::Down);
    r.run(30)?;
    r.app.press(Key::Right);
    r.run(30)?;
    r.app.press(Key::Right);
    r.run(40)?;
    save_seq(out, "seq_home_focus", &r.frames, 12)?;

    r.frames.clear();
    r.run(8)?;
    r.app.press(Key::Select);
    r.run(75)?;
    save_seq(out, "seq_open_details", &r.frames, 12)?;

    r.frames.clear();
    r.run(5)?;
    r.app.press(Key::Back);
    r.run(40)?;
    save_seq(out, "seq_close_details", &r.frames, 8)?;
    r.app.settle(0.5);

    r.frames.clear();
    r.run(5)?;
    for _ in 0..4 {
        r.app.press(Key::Right);
        r.run(12)?;
    }
    r.run(20)?;
    save_seq(out, "seq_row_scroll", &r.frames, 12)?;

    r.app.press(Key::Up);
    r.app.press(Key::Up);
    r.app.press(Key::Right);
    r.frames.clear();
    r.run(4)?;
    r.app.press(Key::Select);
    r.run(70)?;
    save_seq(out, "seq_library_open", &r.frames, 12)?;
    Ok(())
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/app".into()));
    let only = std::env::args().nth(2);
    match only.as_deref() {
        Some("transitions") => transitions(&out),
        Some("1080") => screens(&out, 1920.0, 1080.0, "1080"),
        Some("2160") => screens(&out, 3840.0, 2160.0, "2160"),
        _ => {
            screens(&out, 1920.0, 1080.0, "1080")?;
            screens(&out, 3840.0, 2160.0, "2160")?;
            transitions(&out)
        }
    }
}
