use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Gpu, Quality};
use tv_app::app::App;
use tv_app::data::{Data, base_registry};
use tv_app::scenes::{SIZES, enter, scenes, violations};
use tv_app::stage::Stage;
use tv_core::registry::{Config, MemoryCredentials};

fn env(n: &str) -> Option<String> {
    std::env::var(n).ok().filter(|v| !v.is_empty())
}

fn jellyfin_app() -> Option<App> {
    let url = env("TVBENCH_JELLYFIN_URL")?;
    let user = env("TVBENCH_JELLYFIN_USER")?;
    let pw = env("TVBENCH_JELLYFIN_PASSWORD")?;
    let j = tv_providers::jellyfin::Jellyfin::new("jf", "Jellyfin", &url, "tvbench-layoutshots");
    let s = j.login(&user, &pw).ok()?;
    let creds = MemoryCredentials::default();
    tv_core::registry::CredentialStore::set(&creds, "jf", &format!("{}:{}", s.user_id, s.token))
        .ok()?;
    let mut r = base_registry();
    let cfg = Config::parse(&format!(
        "[[provider]]\nid='jf'\ntype='jellyfin'\nname='Jellyfin'\nurl='{url}'\ncredentials='jf'\n"
    ))
    .ok()?;
    r.build(&cfg, &creds);
    Some(App::with_data(Data::new(r)))
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/layout".into()));
    let only_size = std::env::args()
        .nth(2)
        .and_then(|s| tv_app::layout::parse_size(&s));
    let only_scene = std::env::args().nth(3);
    std::fs::create_dir_all(&out)?;
    let gpu = Arc::new(Gpu::headless()?);
    let mut bad = 0;
    let sizes: Vec<(f32, f32)> = match only_size {
        Some(s) => vec![s],
        None => SIZES.to_vec(),
    };
    for (w, h) in sizes {
        if only_size.is_some_and(|s| s != (w, h)) {
            continue;
        }
        let mut st = Stage::with_gpu(gpu.clone())?;
        st.r.quality = Quality::High;
        for scene in scenes() {
            if only_scene.as_deref().is_some_and(|n| n != scene.name) {
                continue;
            }
            let mut app = jellyfin_app().unwrap_or_else(App::stress);
            if let Some(style) = env("TVBENCH_STYLE") {
                app.env.settings.style = tv_app::theme::style_or_default(&style).to_string();
            }
            tv_app::stills::freeze(&mut app);
            let density = env("TVBENCH_DENSITY").and_then(|v| v.parse().ok());
            let safe = env("TVBENCH_SAFE").map(|v| {
                let mut n = v.split(',').filter_map(|p| p.parse().ok());
                [(); 4].map(|_| n.next().unwrap_or(0.0))
            });
            app.set_screen_facts(density.unwrap_or(1.0), safe.unwrap_or_default());
            app.wait_loaded();
            if let Err(e) = enter(&mut app, &scene) {
                println!("{w}x{h} {}: SKIP {e}", scene.name);
                continue;
            }
            for _ in 0..40 {
                app.settle(0.05);
                st.begin_frame(1.0 / 60.0);
                let p = app.paint(&mut st, w, h);
                st.r.render(&p)?;
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let p = app.paint(&mut st, w, h);
            let boxes = st.r.measured_text_boxes(&p);
            st.r.render(&p)?;
            let rows_from = tv_app::scenes::rows_from(&scene, &boxes, h);
            let v = violations(&boxes, w, h, rows_from);
            for line in &v {
                println!("{w}x{h} {}: {line}", scene.name);
            }
            bad += v.len();
            let (fw, fh, rgba) = st.r.read_rgba()?;
            write_png(
                &out.join(format!("{}_{}x{}.png", scene.name, w, h)),
                fw,
                fh,
                &rgba,
            )?;
        }
    }
    println!("violations: {bad}");
    Ok(())
}
