use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use glass_bench_core::focus::Key;
use glass_bench_render::image_out::write_png;
use glass_bench_render::{Gpu, Quality};
use lumina_video_core::player_api::{ChapterMark, PlayerEvent, Track};
use tv_app::app::App;
use tv_app::art::{Style, generate};
use tv_app::nav::Destination;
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

fn real_shot(st: &mut Stage, app: &mut App, out: &Path, name: &str) -> Result<()> {
    let (w, h) = (1920.0, 1080.0);
    let started = std::time::Instant::now();
    let mut quiet = 0;
    while quiet < 30 && started.elapsed() < IMAGE_WAIT {
        app.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(st, w, h);
        st.r.render(&p)?;
        quiet = if st.tex.in_flight() == 0 {
            quiet + 1
        } else {
            0
        };
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let (fw, fh, rgba) = st.r.read_rgba()?;
    println!(
        "{name}: {} images still loading after {:.1} s",
        st.tex.in_flight(),
        started.elapsed().as_secs_f32()
    );
    write_png(&out.join(format!("{name}.png")), fw, fh, &rgba)
}

const IMAGE_WAIT: std::time::Duration = std::time::Duration::from_secs(40);
const GUIDE_WAIT: std::time::Duration = std::time::Duration::from_secs(240);
const PICTURE_WAIT: std::time::Duration = std::time::Duration::from_secs(40);

fn guide_counts(app: &App) -> (usize, usize, usize) {
    let Some(v) = app.live_view() else {
        return (0, 0, 0);
    };
    let channels = v.model.channels();
    (
        channels.len(),
        channels.iter().filter(|c| !c.events.is_empty()).count(),
        channels.iter().map(|c| c.events.len()).sum(),
    )
}

fn wait_for_guide(st: &mut Stage, app: &mut App) -> Result<()> {
    let started = std::time::Instant::now();
    let mut steady = (0usize, std::time::Instant::now());
    loop {
        app.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(st, 1920.0, 1080.0);
        st.r.render(&p)?;
        std::thread::sleep(std::time::Duration::from_millis(15));
        let (channels, with_guide, programmes) = guide_counts(app);
        if programmes != steady.0 {
            steady = (programmes, std::time::Instant::now());
        }
        let busy = app
            .live_view()
            .is_some_and(|v| v.loading || v.is_refreshing());
        let settled = programmes > 0 && !busy && steady.1.elapsed().as_secs() >= 4;
        if settled || started.elapsed() > GUIDE_WAIT {
            println!(
                "guide: {}, {with_guide} with a guide, {} after {:.1} s{}",
                tv_core::count::counted(channels, "channel"),
                tv_core::count::counted(programmes, "programme"),
                started.elapsed().as_secs_f32(),
                if settled { "" } else { ", STILL LOADING" }
            );
            anyhow::ensure!(programmes > 0, "the guide never loaded a programme");
            return Ok(());
        }
    }
}

fn real(
    out: &Path,
    details: &str,
    play: &str,
    query: &str,
    home_downs: usize,
    play_at: f64,
) -> Result<()> {
    let gpu = Arc::new(Gpu::headless()?);
    let mut st = Stage::with_gpu(gpu.clone())?;
    st.r.quality = Quality::High;
    let mut app = App::from_config();
    app.env.data.reporter.observe_only();
    app.wall_clock = Box::new(|| "20:15".to_string());
    app.wait_loaded();
    app.pin_quality_for_run(Quality::High);
    app.open_tab(Destination::Home.index());
    app.wait_loaded();
    for _ in 0..home_downs {
        app.player_keys(&[Key::Down]);
    }
    real_shot(&mut st, &mut app, out, "home")?;

    app.open_tab(Destination::Movies.index());
    app.wait_loaded();
    real_shot(&mut st, &mut app, out, "movies")?;

    app.open_tab(Destination::Shows.index());
    app.wait_loaded();
    real_shot(&mut st, &mut app, out, "shows")?;

    let id = find(&app, details).ok_or_else(|| anyhow::anyhow!("no item named {details}"))?;
    app.open_tab(Destination::Movies.index());
    app.open_details(&id);
    app.wait_loaded();
    real_shot(&mut st, &mut app, out, "details")?;

    app.open_tab(Destination::Search.index());
    app.type_text(query);
    app.wait_loaded();
    real_shot(&mut st, &mut app, out, "search")?;

    app.open_tab(Destination::Live.index());
    app.wait_loaded();
    wait_for_guide(&mut st, &mut app)?;
    let refresh = app
        .live_view()
        .and_then(|v| (0..v.chip_count()).find(|i| v.chip_label(*i) == "Refresh guide"));
    if let Some(at) = refresh {
        app.player_keys(&[Key::Up]);
        for _ in 0..at {
            app.player_keys(&[Key::Right]);
        }
        app.player_keys(&[Key::Select]);
        println!(
            "guide: reading from the air: {}",
            app.live_view().is_some_and(|v| v.is_refreshing())
        );
        wait_for_guide(&mut st, &mut app)?;
        for _ in 0..at {
            app.player_keys(&[Key::Left]);
        }
        app.player_keys(&[Key::Down]);
    }
    real_shot(&mut st, &mut app, out, "live")?;

    let id = find(&app, play).ok_or_else(|| anyhow::anyhow!("no item named {play}"))?;
    lumina_video_core::output_choice::silence(true);
    app.use_lumina(gpu, &mut st);
    app.open_tab(Destination::Home.index());
    app.start_playback_for_scene(id);
    let started = std::time::Instant::now();
    let mut seen = None;
    while started.elapsed() < PICTURE_WAIT {
        app.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(&mut st, 1920.0, 1080.0);
        st.r.render(&p)?;
        std::thread::sleep(std::time::Duration::from_millis(12));
        let pos = app.playback_position().unwrap_or(0.0);
        if seen.is_none() && pos > 0.0 {
            seen = Some((pos, std::time::Instant::now()));
        }
        if seen.is_some_and(|(_, at)| at.elapsed().as_secs() >= 3) {
            break;
        }
    }
    println!(
        "player: {play} at {:.1} s, phase {:?}",
        app.playback_position().unwrap_or(0.0),
        app.playback_phase()
    );
    anyhow::ensure!(seen.is_some(), "{play} never started playing");
    app.playback.player.seek_to(play_at);
    let sought = std::time::Instant::now();
    while sought.elapsed() < PICTURE_WAIT {
        app.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(&mut st, 1920.0, 1080.0);
        st.r.render(&p)?;
        std::thread::sleep(std::time::Duration::from_millis(12));
        let pos = app.playback_position().unwrap_or(0.0);
        if pos >= play_at + 2.0 {
            break;
        }
    }
    println!(
        "player: sought to {:.1} s",
        app.playback_position().unwrap_or(0.0)
    );
    app.player_keys(&[Key::Up]);
    for _ in 0..20 {
        app.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(&mut st, 1920.0, 1080.0);
        st.r.render(&p)?;
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    let (fw, fh, rgba) = st.r.read_rgba()?;
    write_png(&out.join("player.png"), fw, fh, &rgba)?;
    for _ in 0..chip_steps(&app, Chip::Audio) {
        app.player_keys(&[Key::Right]);
    }
    app.player_keys(&[Key::Select]);
    for _ in 0..20 {
        app.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let p = app.paint(&mut st, 1920.0, 1080.0);
        st.r.render(&p)?;
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    let (fw, fh, rgba) = st.r.read_rgba()?;
    write_png(&out.join("player_audio.png"), fw, fh, &rgba)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--real") {
        let [_, out, details, play, query, home_downs, play_at] = args.as_slice() else {
            anyhow::bail!(
                "usage: readmeshots --real OUT DETAILS_TITLE PLAY_TITLE SEARCH_TEXT HOME_ROWS_DOWN PLAY_AT_SECS"
            );
        };
        anyhow::ensure!(
            std::env::var_os("TVBENCH_CONFIG_DIR").is_some(),
            "--real reads the sources in TVBENCH_CONFIG_DIR: point it at a copy of a config directory"
        );
        let out = PathBuf::from(out);
        std::fs::create_dir_all(&out)?;
        return real(
            &out,
            details,
            play,
            query,
            home_downs.parse()?,
            play_at.parse()?,
        );
    }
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
