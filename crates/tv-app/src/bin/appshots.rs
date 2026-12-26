use std::path::{Path, PathBuf};

use anyhow::Result;
use glass_bench_core::focus::Key;
use glass_bench_render::Quality;
use glass_bench_render::frames::{Frame, contact_sheet, write_apng};
use glass_bench_render::image_out::write_png;
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;

struct Rec {
    st: Stage,
    app: App,
    frames: Vec<Frame>,
    w: f32,
    h: f32,
    problems: Vec<String>,
}

impl Rec {
    fn new(w: f32, h: f32) -> Result<Rec> {
        let q = Quality::from_env_var("TVBENCH_QUALITY").unwrap_or(Quality::High);
        let mut st = Stage::new()?;
        st.r.quality = q;
        let mut app = App::new();
        let design = (h / tv_app::layout::DESIGN_H).min(w / tv_app::layout::MIN_W);
        app.set_screen_facts(design, [0.0; 4]);
        tv_app::stills::freeze(&mut app);
        app.wait_loaded();
        app.pin_quality_for_run(q);
        Ok(Rec {
            st,
            app,
            frames: Vec::new(),
            w,
            h,
            problems: Vec::new(),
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

    fn check(&mut self, ok: bool, what: &str) {
        if !ok {
            self.problems.push(what.to_string());
        }
    }

    fn select_pref(&mut self, pref: Pref) {
        self.app.go_to_settings_row(pref);
        self.press(&[Key::Select]);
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

fn go_tab(r: &mut Rec, to: Destination) {
    while r.app.screen_name() != "home" || r.app.details_open() > 0 {
        r.press(&[Key::Back]);
        r.app.settle(1.0);
    }
    r.app.settle(1.0);
    r.press(&[Key::Up, Key::Up, Key::Up, Key::Up]);
    let from = Destination::Home.index();
    let steps = to.index() + Destination::ALL.len() - from;
    let steps = steps % Destination::ALL.len();
    if steps <= Destination::ALL.len() / 2 {
        for _ in 0..steps {
            r.press(&[Key::Right]);
        }
    } else {
        for _ in 0..Destination::ALL.len() - steps {
            r.press(&[Key::Left]);
        }
    }
    r.press(&[Key::Select]);
    r.app.wait_loaded();
    r.app.settle(0.5);
    r.check(
        r.app.screen_name() == to.name(),
        &format!("tab {} did not open, on {}", to.name(), r.app.screen_name()),
    );
}

fn screens(out: &Path, w: f32, h: f32, tag: &str) -> Result<Vec<String>> {
    let mut r = Rec::new(w, h)?;
    r.app.idle_override = Some(0.0);
    r.app.settle(0.5);
    r.shot(out, &format!("home_{tag}"))?;
    r.press(&[Key::Down, Key::Down, Key::Right]);
    r.shot(out, &format!("home_focus_{tag}"))?;
    r.press(&[Key::Down, Key::Down]);
    r.shot(out, &format!("home_lower_rows_{tag}"))?;
    r.press(&[Key::Up, Key::Up, Key::Up, Key::Up]);
    r.press(&[Key::Down]);
    r.press(&[Key::Down]);
    r.press(&[Key::Select]);
    r.shot(out, &format!("details_movie_{tag}"))?;
    r.press(&[Key::Back]);
    r.app.settle(1.0);
    go_tab(&mut r, Destination::Shows);
    r.press(&[Key::Down, Key::Right, Key::Select]);
    r.check(r.app.details_open() == 1, "series details opened");
    r.shot(out, &format!("details_series_{tag}"))?;
    r.press(&[Key::Down, Key::Right]);
    r.shot(out, &format!("details_seasons_{tag}"))?;
    go_tab(&mut r, Destination::Shows);
    r.press(&[Key::Down, Key::Select]);
    r.check(r.app.details_open() == 1, "anime details opened");
    r.shot(out, &format!("details_anime_{tag}"))?;
    r.press(&[Key::Down, Key::Right, Key::Right]);
    r.shot(out, &format!("details_episodes_{tag}"))?;
    go_tab(&mut r, Destination::Movies);
    r.press(&[Key::Down, Key::Right]);
    r.shot(out, &format!("movies_{tag}"))?;
    go_tab(&mut r, Destination::Shows);
    r.press(&[Key::Down, Key::Right]);
    r.shot(out, &format!("shows_{tag}"))?;
    r.press(&[Key::Up, Key::Right, Key::Right, Key::Select]);
    r.shot(out, &format!("shows_anime_filter_{tag}"))?;
    go_tab(&mut r, Destination::Library);
    r.press(&[Key::Down, Key::Right, Key::Right]);
    r.shot(out, &format!("library_{tag}"))?;
    go_tab(&mut r, Destination::Search);
    r.shot(out, &format!("search_empty_{tag}"))?;
    r.app.type_text("ligh");
    r.shot(out, &format!("search_results_{tag}"))?;
    r.app.type_text("zzzz");
    r.shot(out, &format!("search_no_match_{tag}"))?;
    go_tab(&mut r, Destination::Settings);
    r.shot(out, &format!("settings_{tag}"))?;
    r.select_pref(Pref::HighContrast);
    r.check(
        r.app.env.settings.high_contrast,
        "high contrast was switched on",
    );
    r.check(r.app.env.settings.overscan == 0, "overscan stayed at zero");
    r.shot(out, &format!("settings_high_contrast_{tag}"))?;
    go_tab(&mut r, Destination::Home);
    r.shot(out, &format!("home_high_contrast_{tag}"))?;
    r.press(&[Key::Down, Key::Down, Key::Right, Key::Select]);
    r.shot(out, &format!("details_high_contrast_{tag}"))?;
    go_tab(&mut r, Destination::Shows);
    r.press(&[Key::Down, Key::Right]);
    r.shot(out, &format!("shows_high_contrast_{tag}"))?;
    go_tab(&mut r, Destination::Settings);
    r.select_pref(Pref::HighContrast);
    r.check(
        !r.app.env.settings.high_contrast,
        "high contrast was switched off",
    );
    go_tab(&mut r, Destination::Home);
    r.app.wait_loaded();
    r.app.idle_override = Some(5.0);
    r.app.settle(6.0);
    r.check(r.app.saver_active(), "screensaver started");
    r.shot(out, &format!("screensaver_{tag}"))?;
    r.press(&[Key::Select]);
    r.check(!r.app.saver_active(), "screensaver woke");
    r.app.idle_override = Some(0.0);
    r.app.use_fake_player();
    go_tab(&mut r, Destination::Home);
    r.press(&[Key::Down, Key::Select]);
    r.app.wait_loaded();
    r.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Duration(7080.0));
    r.app
        .fake_event(lumina_video_core::player_api::PlayerEvent::Position(2460.0));
    r.app.settle(0.5);
    r.shot(out, &format!("now_playing_{tag}"))?;
    Ok(r.problems)
}

fn empty_states(out: &Path, w: f32, h: f32, tag: &str) -> Result<Vec<String>> {
    let st = Stage::new()?;
    let mut st = st;
    st.r.quality = Quality::High;
    let mut r = Rec {
        st,
        app: empty_app(
            "[[provider]]\nid='jf'\ntype='jellyfin'\nname='Living room server'\nurl='http://127.0.0.1:1'\n",
        ),
        frames: Vec::new(),
        w,
        h,
        problems: Vec::new(),
    };
    r.app.idle_override = Some(0.0);
    r.shot(out, &format!("home_server_unreachable_{tag}"))?;
    let mut r2 = Rec {
        st: Stage::new()?,
        app: empty_app(""),
        frames: Vec::new(),
        w,
        h,
        problems: Vec::new(),
    };
    r2.st.r.quality = Quality::High;
    r2.app.idle_override = Some(0.0);
    r2.shot(out, &format!("home_no_sources_{tag}"))?;
    Ok(Vec::new())
}

fn empty_app(toml: &str) -> App {
    let mut r = tv_app::data::base_registry();
    let cfg = tv_core::registry::Config::parse(toml).unwrap();
    let failures = r.build(&cfg, &tv_core::registry::MemoryCredentials::default());
    let mut d = tv_app::data::Data::new(r);
    d.failures = failures;
    d.timeout = std::time::Duration::from_secs(2);
    let mut a = App::with_data(d);
    tv_app::stills::freeze(&mut a);
    a.wait_loaded();
    a
}

fn transitions(out: &Path) -> Result<Vec<String>> {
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
    Ok(r.problems)
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/app".into()));
    let only = std::env::args().nth(2);
    let mut problems: Vec<String> = Vec::new();
    match only.as_deref() {
        Some(s) if tv_app::layout::parse_size(s).is_some() => {
            let (w, h) = tv_app::layout::parse_size(s).unwrap();
            problems.extend(screens(&out, w, h, s)?);
            problems.extend(empty_states(&out, w, h, s)?);
        }
        Some("transitions") => problems.extend(transitions(&out)?),
        Some("1080") => {
            problems.extend(screens(&out, 1920.0, 1080.0, "1080")?);
            problems.extend(empty_states(&out, 1920.0, 1080.0, "1080")?);
        }
        Some("2160") => {
            problems.extend(screens(&out, 3840.0, 2160.0, "2160")?);
            problems.extend(empty_states(&out, 3840.0, 2160.0, "2160")?);
        }
        _ => {
            problems.extend(screens(&out, 1920.0, 1080.0, "1080")?);
            problems.extend(empty_states(&out, 1920.0, 1080.0, "1080")?);
            problems.extend(screens(&out, 3840.0, 2160.0, "2160")?);
            problems.extend(empty_states(&out, 3840.0, 2160.0, "2160")?);
            problems.extend(transitions(&out)?);
        }
    }
    if !problems.is_empty() {
        anyhow::bail!(
            "{} appshots checks failed: {}",
            problems.len(),
            problems.join("; ")
        );
    }
    Ok(())
}
