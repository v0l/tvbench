use std::sync::Arc;

use glass_bench_core::input::{Button, Event, KeyName, Mods, Point, TouchPhase};
use glass_bench_render::Gpu;
use glass_bench_ui::{Theme, contrast_ratio};
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;
const SIZES: [(f32, f32); 5] = [
    (360.0, 780.0),
    (1024.0, 768.0),
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
];

fn model(n: usize) -> EpgModel {
    let kinds = [
        "Entertainment",
        "Freesat Movies",
        "Sky Sports",
        "Sky News",
        "Freesat Kids",
        "Freesat Music",
    ];
    let chans: Vec<EpgChannel> = (0..n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("sat", format!("c{i}")),
                100 + i as u32,
                &format!("Channel {i}"),
            );
            c.bouquets = vec![kinds[i % kinds.len()].to_string()];
            c.events = vec![EpgEvent::new(T0 - 600, T0 + 3000, "Programme")];
            c.guide_loaded = true;
            c
        })
        .collect();
    EpgModel::new(chans, T0, 3 * 3600)
}

fn live(n: usize) -> (App, Stage) {
    let st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(model(n));
    a.settle(0.3);
    (a, st)
}

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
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

fn tap_point(a: &mut App, at: Point) {
    a.input(Event::Touch {
        id: 1,
        phase: TouchPhase::Started,
        at,
    });
    a.input(Event::Touch {
        id: 1,
        phase: TouchPhase::Ended,
        at,
    });
    a.settle(0.2);
}

fn click_point(a: &mut App, at: Point) {
    a.input(Event::PointerMoved(at));
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: Button::Left,
            down,
        });
    }
    a.settle(0.2);
}

#[test]
fn a_key_press_moves_the_chip_focus_and_select_changes_the_group() {
    let (mut a, mut st) = live(6);
    frames(&mut a, &mut st, 1280.0, 720.0, 5);
    key(&mut a, KeyName::Up);
    assert!(a.live_view().unwrap().chips_focus);
    let before = a.live_view().unwrap().model.group();
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Right);
    assert_eq!(a.live_view().unwrap().chip, 3);
    key(&mut a, KeyName::Enter);
    frames(&mut a, &mut st, 1280.0, 720.0, 5);
    assert_ne!(a.live_view().unwrap().model.group(), before);
}

#[test]
fn a_click_and_a_tap_on_a_chip_select_its_group() {
    for touch in [false, true] {
        let (mut a, mut st) = live(6);
        frames(&mut a, &mut st, 1280.0, 720.0, 90);
        let before = a.live_view().unwrap().model.group();
        let at = a.slot_center(0, 3).expect("chip 3 is on screen");
        if touch {
            tap_point(&mut a, at);
        } else {
            click_point(&mut a, at);
        }
        frames(&mut a, &mut st, 1280.0, 720.0, 5);
        assert_ne!(
            a.live_view().unwrap().model.group(),
            before,
            "touch={touch}"
        );
    }
}

#[test]
fn the_chip_row_scrolls_to_the_last_chip_by_key_at_phone_width() {
    let (mut a, mut st) = live(6);
    frames(&mut a, &mut st, 390.0, 844.0, 5);
    key(&mut a, KeyName::Up);
    let total = a.live_view().unwrap().chip_count();
    for _ in 0..total - 1 {
        key(&mut a, KeyName::Right);
        frames(&mut a, &mut st, 390.0, 844.0, 90);
    }
    let v = a.live_view().unwrap();
    assert_eq!(v.chip, total - 1);
    let (_, r, whole) = v.chip_draws[total - 1];
    assert!(whole, "{r:?}");
    assert!(r.right() <= v.chip_band.right());
}

#[test]
fn a_toast_shows_while_the_channel_list_scrolls_and_does_not_move_the_list() {
    let (mut a, mut st) = live(40);
    frames(&mut a, &mut st, 1280.0, 720.0, 5);
    a.show_toast("Saved");
    for _ in 0..8 {
        a.input(Event::Wheel {
            dx: 0.0,
            dy: -3.0,
            lines: true,
            mods: Mods::default(),
        });
        frames(&mut a, &mut st, 1280.0, 720.0, 3);
    }
    assert_eq!(a.toast_text(), Some("Saved"));
    frames(&mut a, &mut st, 1280.0, 720.0, 120);
    let off = a.live_view().unwrap().scroll_offset();
    assert!(off > 0.0, "the list scrolled: {off}");
    frames(&mut a, &mut st, 1280.0, 720.0, 5);
    assert_eq!(a.live_view().unwrap().scroll_offset(), off);
}

#[test]
fn the_focused_chip_label_meets_aa_contrast() {
    let theme = Theme::cinema();
    let t = &theme.segmented;
    let focus_fill = theme.focus.fill;
    let rest_bg = theme.ink;
    let lit = 1.0_f32;
    let fill = rest_bg.mix(theme.paper, focus_fill);
    let label = theme.paper.mix(theme.ink, lit);
    let size = t.text_size;
    let need = if size < 24.0 { 4.5 } else { 3.0 };
    let ratio = contrast_ratio(label, fill);
    assert!(
        ratio >= need,
        "focused label {ratio} needs {need} at {size}px"
    );
    let rest = contrast_ratio(rest_bg.mix(theme.paper, t.label_alpha), rest_bg);
    assert!(rest >= need, "resting label {rest} needs {need}");
}

#[test]
fn chips_and_toasts_keep_inside_the_window_at_five_sizes() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in SIZES {
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(model(6));
        a.settle(0.3);
        frames(&mut a, &mut st, w, h, 5);
        key(&mut a, KeyName::Up);
        let total = a.live_view().unwrap().chip_count();
        for _ in 0..total - 1 {
            key(&mut a, KeyName::Right);
            frames(&mut a, &mut st, w, h, 90);
        }
        let v = a.live_view().unwrap();
        let (_, r, whole) = v.chip_draws[v.chip];
        let band = v.chip_band;
        assert!(
            whole && r.x >= band.x && r.right() <= band.right(),
            "{w}x{h}: focused chip at {r:?} in {band:?}"
        );
        for (i, r, painted) in &v.chip_draws {
            if *painted {
                assert!(
                    r.x >= band.x && r.right() <= band.right(),
                    "{w}x{h}: chip {i} at {r:?}"
                );
            }
        }
        a.show_toast("Cannot play: the guide for this channel could not be read from the box, check the cable and try again later");
        a.settle(0.6);
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        let boxes: Vec<_> = st
            .r
            .measured_text_boxes(&p)
            .into_iter()
            .filter(|b| b.0.len() > 8 && "Cannot play: the guide for this channel could not be read from the box, check the cable and try again later".contains(b.0.as_str()))
            .collect();
        assert!(!boxes.is_empty(), "{w}x{h}: toast not painted");
        for b in boxes {
            assert!(
                b.1 >= 0.0 && b.1 + b.3 <= w && b.2 >= 0.0 && b.2 + b.4 <= h,
                "{w}x{h}: toast box {b:?}"
            );
        }
    }
}
