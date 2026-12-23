use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use glass_bench_core::focus::Key;
use glass_bench_render::Quality;
use glass_bench_render::image_out::write_png;
use tv_app::app::App;
use tv_app::setup_boot;
use tv_app::stage::Stage;
use tv_core::setup::Network;
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};

struct Rec {
    st: Stage,
    app: App,
    w: f32,
    h: f32,
    n: usize,
}

impl Rec {
    fn new(w: f32, h: f32, app: App) -> Result<Rec> {
        let mut st = Stage::new()?;
        st.r.quality = Quality::High;
        Ok(Rec {
            st,
            app,
            w,
            h,
            n: 0,
        })
    }

    fn frame(&mut self) -> Result<()> {
        self.app.step(1.0 / 60.0);
        let p = self.app.paint(&mut self.st, self.w, self.h);
        self.st.r.render(&p)?;
        Ok(())
    }

    fn settle(&mut self, frames: usize) -> Result<()> {
        for _ in 0..frames {
            self.frame()?;
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }

    fn shot(&mut self, out: &Path, tag: &str, name: &str) -> Result<()> {
        self.settle(40)?;
        self.n += 1;
        let (fw, fh, rgba) = self.st.r.read_rgba()?;
        write_png(
            &out.join(format!("{:02}_{name}_{tag}.png", self.n)),
            fw,
            fh,
            &rgba,
        )
    }

    fn press(&mut self, keys: &[Key]) -> Result<()> {
        for k in keys {
            self.app.press(*k);
            self.settle(6)?;
        }
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        self.app.type_text(text);
        self.settle(3)
    }

    fn until(&mut self, what: &str, f: impl Fn(&App) -> bool) -> Result<()> {
        let start = Instant::now();
        while !f(&self.app) {
            if start.elapsed() > Duration::from_secs(20) {
                anyhow::bail!("timed out waiting for {what}");
            }
            self.settle(2)?;
        }
        Ok(())
    }
}

fn is(app: &App, name: &str) -> bool {
    app.setup_screen()
        .map(|s| format!("{s:?}").starts_with(name))
        .unwrap_or(false)
}

fn found() -> Vec<tv_core::sources::Found> {
    vec![
        fake_found("Living room server", "http://192.168.1.20:8096"),
        fake_found("Garage media", "http://192.168.1.31:8096"),
    ]
}

fn fake_app(net: FakeNetwork, jelly: FakeBackend, dir: PathBuf) -> App {
    let net: Arc<dyn Network> = Arc::new(net);
    let conns = fake_connectors(
        Arc::new(jelly),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner = setup_boot::runner(net, conns.clone(), dir.clone());
    let factory = setup_boot::factory(fake_specs(), conns, dir);
    let mut app = App::new();
    tv_app::stills::freeze(&mut app);
    app.env.settings.reduced = true;
    app.begin_setup(runner, factory);
    app
}

#[cfg(feature = "os")]
fn wifi_flow(out: &Path, w: f32, h: f32, tag: &str, dir: &Path) -> Result<()> {
    let mut net = FakeNetwork::wireless("hunter2");
    net.delay_ms = 1500;
    let jelly = FakeBackend {
        delay_ms: 10000,
        ..FakeBackend::new().with_found(found())
    };
    let mut r = Rec::new(w, h, fake_app(net, jelly, dir.join("wifi")))?;
    r.shot(out, tag, "wifi_scanning")?;
    r.until("wifi list", |a| is(a, "WifiList"))?;
    r.shot(out, tag, "wifi_list")?;
    r.press(&[Key::Down, Key::Down, Key::Select])?;
    r.until("grid", |a| is(a, "Sources"))?;
    r.shot(out, tag, "sources_detecting")?;
    r.until("detected", |a| {
        a.setup_editor().is_some_and(|e| e.detected().len() == 2)
    })?;
    r.shot(out, tag, "sources_detected")?;
    Ok(())
}

fn grid_flow(out: &Path, w: f32, h: f32, tag: &str, dir: &Path) -> Result<()> {
    let mut r = Rec::new(
        w,
        h,
        fake_app(
            FakeNetwork::wired(),
            FakeBackend::new().with_found(found()),
            dir.join("grid"),
        ),
    )?;
    r.until("detected", |a| {
        a.setup_editor().is_some_and(|e| e.detected().len() == 2)
    })?;
    r.shot(out, tag, "grid")?;
    r.press(&[Key::Left, Key::Select])?;
    r.until("code", |a| {
        a.setup_editor().is_some_and(|e| {
            matches!(
                e.stage,
                tv_core::sources::editor::Stage::QuickConnect { code: Some(_), .. }
            )
        })
    })?;
    r.shot(out, tag, "quick_connect")?;
    r.until("added", |a| is(a, "AddAnother"))?;
    r.shot(out, tag, "add_another")?;
    r.press(&[Key::Select])?;
    r.press(&[Key::Right, Key::Right, Key::Select])?;
    r.shot(out, tag, "token_form")?;
    r.press(&[Key::Select])?;
    r.type_text("nas.local")?;
    r.shot(out, tag, "address_typed")?;
    Ok(())
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/setup".into()));
    std::fs::create_dir_all(&out)?;
    let dir = std::env::temp_dir().join(format!("tvb-setupshots-{}", std::process::id()));
    let sizes: Vec<(f32, f32, String)> = match std::env::args().nth(2).as_deref() {
        Some(s) if tv_app::layout::parse_size(s).is_some() => {
            let (w, h) = tv_app::layout::parse_size(s).unwrap();
            vec![(w, h, s.to_string())]
        }
        Some("1080") => vec![(1920.0, 1080.0, "1080".into())],
        Some("2160") => vec![(3840.0, 2160.0, "2160".into())],
        _ => vec![
            (1920.0, 1080.0, "1080".into()),
            (3840.0, 2160.0, "2160".into()),
        ],
    };
    #[cfg(not(feature = "os"))]
    println!("wifi stills skipped: build with --features os");
    for (w, h, tag) in sizes {
        let tag = tag.as_str();
        #[cfg(feature = "os")]
        wifi_flow(&out, w, h, tag, &dir)?;
        grid_flow(&out, w, h, tag, &dir)?;
    }
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}
