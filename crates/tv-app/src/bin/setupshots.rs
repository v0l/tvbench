use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use tv_app::app::App;
use tv_app::setup_boot;
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_core::setup::fakes::{FakeNetwork, FakeServer};
use tv_core::setup::{Server, ServerApi};
use tv_providers::jellyfin_setup::JellyfinSetup;
use tv_render::Quality;
use tv_render::image_out::write_png;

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

    fn submit(&mut self) -> Result<()> {
        self.press(&[Key::Down, Key::Down, Key::Down, Key::Down, Key::Down])?;
        self.press(&[Key::Right, Key::Right, Key::Right, Key::Right, Key::Select])
    }
}

fn is(app: &App, name: &str) -> bool {
    app.setup_screen()
        .map(|s| format!("{s:?}").starts_with(name))
        .unwrap_or(false)
}

fn fake_app(net: FakeNetwork, api: Arc<dyn ServerApi>, dir: PathBuf) -> App {
    let runner = setup_boot::runner(Arc::new(net), api, dir);
    let mut app = App::new();
    app.begin_setup(runner);
    app
}

fn sample_servers() -> Vec<Server> {
    vec![
        FakeServer::sample(),
        Server {
            id: "b2".into(),
            name: "Garage media".into(),
            address: "http://192.168.1.31:8096".into(),
        },
    ]
}

fn wifi_flow(out: &Path, w: f32, h: f32, tag: &str, dir: &Path) -> Result<()> {
    let mut net = FakeNetwork::wireless("hunter2");
    net.delay_ms = 4000;
    let mut api = FakeServer::new(sample_servers());
    api.delay_ms = 4000;
    let mut r = Rec::new(w, h, fake_app(net, Arc::new(api), dir.join("wifi")))?;
    r.shot(out, tag, "wifi_scanning")?;
    r.until("wifi list", |a| is(a, "WifiList"))?;
    r.shot(out, tag, "wifi_list")?;
    r.press(&[Key::Select])?;
    r.shot(out, tag, "wifi_password_empty")?;
    r.type_text("nope")?;
    r.press(&[
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Right,
    ])?;
    r.shot(out, tag, "wifi_password_typed")?;
    r.press(&[Key::Right, Key::Right, Key::Right, Key::Select])?;
    r.shot(out, tag, "wifi_connecting")?;
    r.until("wifi failed", |a| is(a, "WifiFailed"))?;
    r.shot(out, tag, "wifi_failed")?;
    r.press(&[Key::Select])?;
    r.type_text("hunter2")?;
    r.submit()?;
    r.until("discovering", |a| is(a, "Discovering"))?;
    r.shot(out, tag, "discovering")?;
    r.until("server list", |a| is(a, "ServerList"))?;
    r.shot(out, tag, "server_list")?;
    Ok(())
}

fn manual_flow(out: &Path, w: f32, h: f32, tag: &str, dir: &Path) -> Result<()> {
    let mut api = FakeServer::new(vec![]);
    api.delay_ms = 300;
    let mut r = Rec::new(
        w,
        h,
        fake_app(FakeNetwork::wired(), Arc::new(api), dir.join("manual")),
    )?;
    r.until("no servers", |a| is(a, "NoServers"))?;
    r.shot(out, tag, "no_servers")?;
    r.press(&[Key::Down, Key::Select])?;
    r.type_text("192.168.1.20")?;
    r.shot(out, tag, "address_typed")?;
    r.submit()?;
    r.until("unreachable", |a| is(a, "ServerUnreachable"))?;
    r.shot(out, tag, "server_unreachable")?;
    Ok(())
}

fn real_flow(out: &Path, w: f32, h: f32, tag: &str, dir: &Path) -> Result<()> {
    let url = std::env::var("TVBENCH_JELLYFIN_URL")?;
    let user = std::env::var("TVBENCH_JELLYFIN_USER")?;
    let pw = std::env::var("TVBENCH_JELLYFIN_PASSWORD")?;
    let target = std::env::var("TVBENCH_DISCOVERY_TARGET")?.parse()?;
    let config = dir.join("real");
    let api = Arc::new(JellyfinSetup::with_broadcast("tvbench-shots", target));
    let owner = api
        .login(&url, &user, &pw)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut r = Rec::new(w, h, fake_app(FakeNetwork::wired(), api, config.clone()))?;
    r.until("quick connect code", |a| {
        matches!(
            a.setup_screen(),
            Some(tv_core::setup::Screen::QuickConnect { code: Some(_), .. })
        )
    })?;
    r.shot(out, tag, "quick_connect")?;
    let code = match r.app.setup_screen() {
        Some(tv_core::setup::Screen::QuickConnect { code: Some(c), .. }) => c.clone(),
        _ => unreachable!(),
    };
    ureq::post(&format!("{url}/QuickConnect/Authorize"))
        .query("code", &code)
        .header(
            "Authorization",
            &format!(
                "MediaBrowser Client=\"shots\", Device=\"d\", DeviceId=\"approver\", Version=\"1\", Token=\"{}\"",
                owner.token
            ),
        )
        .send_empty()?;
    r.until("done", |a| is(a, "Done"))?;
    r.shot(out, tag, "done")?;
    let toml = std::fs::read_to_string(config.join("providers.toml"))?;
    anyhow::ensure!(!toml.contains(&owner.token), "token leaked into the toml");
    println!("providers.toml:\n{toml}");
    Ok(())
}

fn password_flow(out: &Path, w: f32, h: f32, tag: &str, dir: &Path) -> Result<()> {
    let mut api = FakeServer::new(vec![FakeServer::sample()]);
    api.quick_connect = false;
    let mut r = Rec::new(
        w,
        h,
        fake_app(FakeNetwork::wired(), Arc::new(api), dir.join("password")),
    )?;
    r.until("user name", |a| is(a, "UserName"))?;
    r.shot(out, tag, "user_name_quick_connect_off")?;
    r.type_text("ada")?;
    r.submit()?;
    r.type_text("wrong")?;
    r.shot(out, tag, "password_masked")?;
    r.submit()?;
    r.until("failed", |a| is(a, "SignInFailed"))?;
    r.shot(out, tag, "sign_in_failed")?;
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
    for (w, h, tag) in sizes {
        let tag = tag.as_str();
        wifi_flow(&out, w, h, tag, &dir)?;
        manual_flow(&out, w, h, tag, &dir)?;
        password_flow(&out, w, h, tag, &dir)?;
        if std::env::var("TVBENCH_JELLYFIN_URL").is_ok() {
            real_flow(&out, w, h, tag, &dir)?;
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}
