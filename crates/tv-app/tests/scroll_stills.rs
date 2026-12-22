use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, Mods};
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

mod common;

const SIZES: [(f32, f32); 2] = [(1280.0, 720.0), (390.0, 844.0)];

fn on(d: Destination) -> App {
    let mut a = App::stress();
    a.wait_loaded();
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn live() -> App {
    let mut a = App::new();
    a.wait_loaded();
    let ch = (1..=200)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("gen", format!("c{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            c.events.push(EpgEvent::new(
                1_800_000_000 - 3600,
                1_800_000_000 + 3 * 3600,
                &format!("Programme {i}"),
            ));
            c.guide_loaded = true;
            c
        })
        .collect();
    a.open_live_with_model(EpgModel::new(ch, 1_800_000_600, 3 * 3600));
    a.live_view_mut()
        .unwrap()
        .set_clock_offset(1_800_000_600 - tv_app::view_details::now_secs());
    a.settle(0.3);
    a
}

fn settings_end() -> App {
    let mut a = on(Destination::Settings);
    a.press(Key::Back);
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    a.settle(0.5);
    a
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
}

fn write(a: &mut App, st: &mut Stage, w: f32, h: f32, path: &std::path::Path) {
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    glass_bench_render::image_out::write_png(path, fw, fh, &rgba).unwrap();
}

#[test]
fn frame_times_when_asked() {
    if std::env::var("FRAME_TIMES").is_err() {
        return;
    }
    let mut st = common::begin();
    for (name, mut a) in [
        ("home", on(Destination::Home)),
        ("library", on(Destination::Library)),
        ("live", live()),
        ("settings", on(Destination::Settings)),
    ] {
        common::rested(&mut a, &mut st, 1280.0, 720.0);
        let mut t = Vec::new();
        for _ in 0..20 {
            let s = std::time::Instant::now();
            st.begin_frame(1.0 / 60.0);
            let p = a.paint(&mut st, 1280.0, 720.0);
            st.r.render(&p).unwrap();
            a.step(1.0 / 60.0);
            t.push(s.elapsed().as_secs_f64() * 1000.0);
        }
        t.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("FT {name} p50 {:.2} ms p99 {:.2} ms", t[10], t[19]);
    }
}

#[test]
fn scroll_stills_when_asked() {
    let Ok(dir) = std::env::var("TVBENCH_STILLS_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut st = common::begin();
    for (w, h) in SIZES {
        for name in ["home", "library", "live", "settings_end"] {
            let mut a = match name {
                "home" => on(Destination::Home),
                "library" => on(Destination::Library),
                "live" => live(),
                _ => settings_end(),
            };
            common::rested(&mut a, &mut st, w, h);
            if name == "settings_end" {
                for _ in 0..200 {
                    a.input(Event::Wheel {
                        dx: 0.0,
                        dy: -5.0,
                        lines: true,
                        mods: Mods::default(),
                    });
                    frames(&mut a, &mut st, w, h, 1);
                }
            } else {
                for _ in 0..6 {
                    a.press(Key::Down);
                    frames(&mut a, &mut st, w, h, 20);
                }
            }
            frames(&mut a, &mut st, w, h, 90);
            write(
                &mut a,
                &mut st,
                w,
                h,
                &dir.join(format!("{name}_{w}x{h}.png")),
            );
        }
    }
}
