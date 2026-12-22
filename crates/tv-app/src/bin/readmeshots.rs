use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use glass_bench_core::focus::Key;
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Gpu, Quality};
use lumina_video_core::player_api::{ChapterMark, PlayerEvent, Track};
use tv_app::app::App;
use tv_app::art::{Style, generate};
use tv_app::overlay::Chip;
use tv_app::scenes::find;
use tv_app::stage::Stage;

const DURATION: f64 = 7080.0;

fn audio() -> Vec<Track> {
    [
        ("English", 6, true),
        ("Spanish", 6, false),
        ("French", 2, false),
        ("Japanese", 2, false),
    ]
    .iter()
    .enumerate()
    .map(|(i, (lang, ch, default))| {
        let mut t = Track::new(i as i64, "audio");
        t.lang = Some((*lang).to_string());
        t.codec = Some("EAC3".into());
        t.channels = Some(*ch);
        t.default = *default;
        t.selected = *default;
        t
    })
    .collect()
}

fn subs() -> Vec<Track> {
    [
        ("English", false),
        ("English", true),
        ("Spanish", false),
        ("French", false),
    ]
    .iter()
    .enumerate()
    .map(|(i, (lang, sdh))| {
        let mut t = Track::new(i as i64, "sub");
        t.lang = Some((*lang).to_string());
        t.sdh = *sdh;
        t
    })
    .collect()
}

fn chapters() -> Vec<ChapterMark> {
    [
        "Opening",
        "The empty hall",
        "First rehearsal",
        "The letter",
        "Storm over the harbour",
        "Dress rehearsal",
        "The concert",
        "Credits",
    ]
    .iter()
    .enumerate()
    .map(|(i, t)| ChapterMark {
        start_secs: DURATION * i as f64 / 8.0,
        title: Some((*t).to_string()),
    })
    .collect()
}

fn chip_steps(app: &App, target: Chip) -> usize {
    let s = app.playback.session.as_ref();
    let chips = s.map(tv_app::controls::chips_for).unwrap_or_default();
    let at = chips.iter().position(|c| *c == target).unwrap_or(0);
    let start = chips
        .iter()
        .position(|c| *c == Chip::PlayPause)
        .unwrap_or(0);
    (at + chips.len() - start) % chips.len().max(1)
}

fn shot(st: &mut Stage, app: &mut App, out: &Path, name: &str) -> Result<()> {
    let (w, h) = (1920.0, 1080.0);
    for _ in 0..40 {
        app.settle(0.05);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(st, w, h);
        st.r.render(&p)?;
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let (fw, fh, rgba) = st.r.read_rgba()?;
    write_png(&out.join(format!("{name}.png")), fw, fh, &rgba)
}

fn player(st: &mut Stage, bg: (glass_bench_render::TextureId, (u32, u32))) -> Result<App> {
    let mut app = App::new();
    app.wait_loaded();
    let id = find(&app, "Evening Orchestra").ok_or_else(|| anyhow::anyhow!("no movie"))?;
    app.use_fake_player();
    app.start_playback_for_scene(id);
    app.wait_loaded();
    app.set_video_live(true);
    app.video_backdrop = Some(bg);
    app.fake_event(PlayerEvent::Duration(DURATION));
    app.fake_event(PlayerEvent::Position(2460.0));
    let mut tracks = audio();
    tracks.extend(subs());
    app.fake_event(PlayerEvent::Tracks(tracks));
    app.fake_event(PlayerEvent::Chapters(chapters()));
    app.settle(0.3);
    let _ = st;
    Ok(app)
}

fn open_menu(app: &mut App, chip: Chip, downs: usize) {
    app.player_keys(&[Key::Up]);
    for _ in 0..chip_steps(app, chip) {
        app.player_keys(&[Key::Right]);
    }
    app.player_keys(&[Key::Select]);
    for _ in 0..downs {
        app.player_keys(&[Key::Down]);
    }
}

fn browse(st: &mut Stage, out: &Path) -> Result<()> {
    let mut app = App::new();
    app.wait_loaded();
    let id = find(&app, "Evening Orchestra").ok_or_else(|| anyhow::anyhow!("no movie"))?;
    app.open_tab(1);
    app.open_details(&id);
    app.wait_loaded();
    shot(st, &mut app, out, "details")?;
    for q in ["tidal", "cloud", "glass"] {
        let mut app = App::new();
        app.wait_loaded();
        app.open_tab(0);
        app.type_text(q);
        app.wait_loaded();
        shot(st, &mut app, out, &format!("search_{q}"))?;
    }
    Ok(())
}

fn setup_shot(st: &mut Stage, out: &Path) -> Result<()> {
    use tv_core::setup::fakes::{
        FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs,
    };
    let dir = std::env::temp_dir().join(format!("tvb-readme-{}", std::process::id()));
    let conns = fake_connectors(
        Arc::new(FakeBackend::new().with_found(vec![fake_found(
            "Living room server",
            "http://192.168.1.20:8096",
        )])),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    let runner =
        tv_app::setup_boot::runner(Arc::new(FakeNetwork::wired()), conns.clone(), dir.clone());
    let factory = tv_app::setup_boot::factory(fake_specs(), conns, dir.clone());
    let mut app = App::new();
    app.begin_setup(runner, factory);
    let start = std::time::Instant::now();
    while app.setup_editor().is_none_or(|e| e.detected().is_empty()) {
        anyhow::ensure!(start.elapsed().as_secs() < 20, "no detected server");
        app.settle(0.05);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    shot(st, &mut app, out, "setup_sources")?;
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}

fn main() -> Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("out/readme".into()));
    std::fs::create_dir_all(&out)?;
    let gpu = Arc::new(Gpu::headless()?);
    let mut st = Stage::with_gpu(gpu)?;
    st.r.quality = Quality::High;
    let art = generate(0x5eed_0004, 1920, 1080, Style::Film);
    let tex = st.r.create_texture(art.w, art.h, &art.rgba);
    let bg = (tex, (art.w, art.h));

    let mut app = player(&mut st, bg)?;
    app.player_keys(&[Key::Up]);
    shot(&mut st, &mut app, &out, "player_bar")?;

    let mut app = player(&mut st, bg)?;
    open_menu(&mut app, Chip::Audio, 1);
    shot(&mut st, &mut app, &out, "player_audio")?;

    let mut app = player(&mut st, bg)?;
    app.set_scene_subtitle("Wait. Where did the lamp go?");
    open_menu(&mut app, Chip::Subtitles, 2);
    shot(&mut st, &mut app, &out, "player_subtitles")?;

    let mut app = player(&mut st, bg)?;
    app.player_keys(&[Key::Right, Key::Right, Key::Right, Key::Right]);
    for _ in 0..20 {
        app.settle(0.05);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    shot(&mut st, &mut app, &out, "player_scrub")?;
    browse(&mut st, &out)?;
    setup_shot(&mut st, &out)?;
    Ok(())
}
