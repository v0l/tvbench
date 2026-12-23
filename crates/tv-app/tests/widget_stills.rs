use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use glass_bench_core::focus::Key;
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::scenes::{enter, scenes};
use tv_app::setup_boot;
use tv_app::stage::Stage;
use tv_app::view_settings::Pref;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;
use tv_core::setup::fakes::{FakeBackend, FakeNetwork, fake_connectors, fake_found, fake_specs};
use tv_core::setup::{Network, Screen};

const T0: i64 = 1_800_000_000;
const LONG: &str = "Cannot play: vapostproc is not available (the VA driver may be hidden from GStreamer): NVIDIA NVDEC decoders are present but they output CUDA memory, not DMABuf; using NVDEC with CPU download";

fn out() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("TVBENCH_STILLS_DIR")?);
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn snap(st: &mut Stage, a: &mut App, dir: &std::path::Path, name: &str, w: f32, h: f32) {
    snap_frames(st, a, dir, name, w, h, 90);
}

fn snap_frames(
    st: &mut Stage,
    a: &mut App,
    dir: &std::path::Path,
    name: &str,
    w: f32,
    h: f32,
    frames: usize,
) {
    for _ in 0..frames {
        a.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(st, w, h);
        st.r.render(&p).unwrap();
    }
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = dir.join(format!("{name}_{}x{}.png", w as u32, h as u32));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

fn model() -> EpgModel {
    let kinds = [
        ("Entertainment", "BBC One"),
        ("Freesat Movies", "Film4"),
        ("Sky Sports", "SkySp F1"),
        ("Sky News", "Sky News"),
        ("Freesat Kids", "CBBC"),
        ("Freesat Music", "Heart"),
    ];
    let chans: Vec<EpgChannel> = kinds
        .iter()
        .enumerate()
        .map(|(i, (b, n))| {
            let mut c = EpgChannel::new(MediaId::new("sat", format!("c{i}")), 100 + i as u32, n);
            c.bouquets = vec![b.to_string()];
            c.events = vec![EpgEvent::new(T0 - 600, T0 + 3000, "Programme")];
            c.guide_loaded = true;
            c
        })
        .collect();
    EpgModel::new(chans, T0, 3 * 3600)
}

#[test]
fn frame_cost_when_asked() {
    let (Some(kind), Some(frames)) = (
        std::env::var("TVBENCH_COST").ok(),
        std::env::var("TVBENCH_COST_FRAMES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok()),
    ) else {
        return;
    };
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = if kind == "toast" {
        let mut a = App::stress();
        a.wait_loaded();
        a.settle(0.5);
        a
    } else {
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(model());
        a.settle(0.3);
        a.press(Key::Up);
        a
    };
    for i in 0..frames {
        if kind == "toast" && i % 100 == 0 {
            a.show_toast(LONG);
        }
        a.step(1.0 / 60.0);
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(&mut st, 1280.0, 720.0);
    }
}

#[test]
fn settings_state_stills_when_asked() {
    let Some(dir) = out() else {
        return;
    };
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1920.0, 1080.0), (390.0, 844.0)] {
        let mut a = App::stress();
        tv_app::stills::freeze(&mut a);
        a.wait_loaded();
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.settle(0.3);
        for (name, pref) in [
            ("settings_choice_row", Pref::Quality),
            ("settings_toggle_row", Pref::ReducedMotion),
            ("settings_number_row", Pref::Overscan),
        ] {
            a.go_to_settings_row(pref);
            snap(&mut st, &mut a, &dir, name, w, h);
        }
        let mut a = App::stress();
        tv_app::stills::freeze(&mut a);
        a.wait_loaded();
        a.open_tab(tv_app::nav::Destination::Settings.index());
        a.settle(0.3);
        a.press(Key::Right);
        snap(&mut st, &mut a, &dir, "settings_source_button", w, h);
        a.press(Key::Right);
        snap(&mut st, &mut a, &dir, "settings_source_next_button", w, h);
    }
}

#[test]
fn widget_stills_when_asked() {
    let Some(dir) = out() else {
        return;
    };
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        for (name, text) in [("toast_short", "Saved"), ("toast_long", LONG)] {
            let mut a = App::stress();
            a.wait_loaded();
            a.settle(0.5);
            a.show_toast(text);
            snap_frames(&mut st, &mut a, &dir, name, w, h, 30);
        }
        let scene = scenes()
            .into_iter()
            .find(|s| s.name == "sources_form_iptv")
            .unwrap();
        let mut a = App::stress();
        tv_app::stills::freeze(&mut a);
        a.wait_loaded();
        enter(&mut a, &scene).unwrap();
        snap(&mut st, &mut a, &dir, "sources_form", w, h * 0.6);
        let scene = scenes()
            .into_iter()
            .find(|s| s.name == "sources_add")
            .unwrap();
        let mut a = App::stress();
        tv_app::stills::freeze(&mut a);
        a.wait_loaded();
        enter(&mut a, &scene).unwrap();
        for _ in 0..4 {
            a.press(Key::Down);
        }
        snap(&mut st, &mut a, &dir, "sources_list", w, h);
    }
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (390.0, 844.0),
        (3840.0, 2160.0),
    ] {
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(model());
        a.settle(0.3);
        snap(&mut st, &mut a, &dir, "live_chips_start", w, h);
        a.press(Key::Up);
        a.settle(0.2);
        let n = a.live_view().unwrap().chip_count();
        for _ in 0..n - 1 {
            a.press(Key::Right);
        }
        snap(&mut st, &mut a, &dir, "live_chips_last", w, h);
    }
    let d = std::env::temp_dir().join(format!("tvb-stills-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let conns = fake_connectors(
        Arc::new(
            FakeBackend::new()
                .with_found(vec![fake_found("Living room", "http://192.168.1.20:8096")]),
        ),
        Arc::new(FakeBackend::new()),
        Arc::new(FakeBackend::new()),
    );
    for (w, h) in [(1280.0, 720.0), (390.0, 844.0)] {
        let net: Arc<dyn Network> = Arc::new(FakeNetwork::wired());
        let runner = setup_boot::runner(net, conns.clone(), d.clone());
        let factory = setup_boot::factory(fake_specs(), conns.clone(), d.clone());
        let mut a = App::new();
        tv_app::config::override_config_dir_on_this_thread(Some(d.clone()));
        a.begin_setup(runner, factory);
        while !matches!(a.setup_screen(), Some(Screen::Sources)) {
            a.step(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(3));
        }
        for _ in 0..5 {
            a.press(Key::Down);
        }
        snap(&mut st, &mut a, &dir, "setup_list", w, h);
    }
}
