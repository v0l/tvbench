use std::sync::Arc;

use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;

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

fn key(a: &mut App, k: KeyName) {
    for down in [true, false] {
        a.input(Event::Key {
            key: k,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
    a.settle(0.1);
}

fn draw(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    for _ in 0..120 {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
}

#[test]
fn the_chip_row_is_never_clipped_and_keeps_the_focused_chip_in_view_at_four_widths() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
    ] {
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(model());
        a.settle(0.3);
        draw(&mut a, &mut st, w, h);
        key(&mut a, KeyName::Up);
        let total = a.live_view().unwrap().chip_count();
        for step in 0..total {
            draw(&mut a, &mut st, w, h);
            let v = a.live_view().unwrap();
            let band = v.chip_band;
            let draws = &v.chip_draws;
            let focus = v.chip;
            let (_, fr, fwhole) = draws[focus];
            assert!(
                fwhole,
                "{w}x{h} step {step}: focused chip {focus} is not whole at {fr:?}"
            );
            for (i, r, painted) in draws {
                if *painted {
                    let inside = r.x >= band.x && r.right() <= band.right();
                    assert!(
                        inside,
                        "{w}x{h} step {step}: chip {i} is painted clipped at {r:?} in {band:?}"
                    );
                }
            }
            for pair in draws.windows(2) {
                assert!(
                    pair[0].1.right() <= pair[1].1.x + 0.01,
                    "{w}x{h}: chips overlap {:?} {:?}",
                    pair[0].1,
                    pair[1].1
                );
            }
            let first_whole = draws.iter().filter(|d| d.2).count();
            assert!(
                first_whole >= 2,
                "{w}x{h} step {step}: only {first_whole} chips fit in {band:?} {draws:?}"
            );
            key(&mut a, KeyName::Right);
        }
        assert_eq!(a.live_view().unwrap().chip, total - 1);
    }
}

#[test]
fn a_chip_that_does_not_fit_is_not_drawn_half_cut() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(model());
    a.settle(0.3);
    draw(&mut a, &mut st, 1920.0, 1080.0);
    let v = a.live_view().unwrap();
    let g = v.geo;
    let partial: Vec<_> = v.chip_draws.iter().filter(|d| !d.2).collect();
    let whole: Vec<_> = v.chip_draws.iter().filter(|d| d.2).collect();
    assert!(
        !partial.is_empty(),
        "the fixture must overflow the row at 1920 wide"
    );
    for d in whole {
        assert!(d.1.right() <= g.x + g.w + 0.5, "{:?}", d);
    }
}
