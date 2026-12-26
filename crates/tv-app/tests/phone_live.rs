#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::focus::Key;
use phone::{PHONES, Phone};
use tv_app::view_live::phone::{self as pl, Cell};
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;

fn channels(n: usize) -> Vec<EpgChannel> {
    (1..=n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("ch-{i}")),
                i as u32,
                &format!("Channel {i}{}", if i % 3 == 0 { " HD" } else { "" }),
            );
            c.encrypted = i % 5 == 0;
            c.guide_loaded = true;
            let mut t = T0 - 1800;
            let mut events = Vec::new();
            while t < T0 + 3 * 3600 {
                events.push(EpgEvent::new(
                    t,
                    t + 1800,
                    &format!("Programme {i} {}", (t / 1800) % 7),
                ));
                t += 1800;
            }
            c.events = events;
            c
        })
        .collect()
}

fn open(w: f32, h: f32, density: f32, safe: [f32; 4]) -> Phone {
    let mut p = Phone::new(w, h, density, safe);
    p.app.wait_loaded();
    let model = EpgModel::new(channels(60), T0 + 600, 3 * 3600);
    p.app.open_live_with_model(model);
    p.app
        .live_view_mut()
        .unwrap()
        .set_clock_offset(T0 + 600 - tv_app::view_details::now_secs());
    p.frames(6);
    p
}

fn targets(p: &Phone) -> Vec<(Cell, glass_bench_core::geom::Rect)> {
    p.app
        .live_view()
        .unwrap()
        .phone
        .as_ref()
        .map(|ph| ph.targets().to_vec())
        .unwrap_or_default()
}

fn rows(p: &Phone) -> Vec<(usize, glass_bench_core::geom::Rect)> {
    targets(p)
        .into_iter()
        .filter_map(|(c, r)| match c {
            Cell::Channel(i) => Some((i, r)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_phone_channel_row_is_full_width_and_finger_sized() {
    for (w, h, density, safe) in PHONES {
        let p = open(w, h, density, safe);
        let dw = w / density;
        let dh = h / density;
        let list = rows(&p);
        assert!(!list.is_empty(), "{w}x{h}: no channel rows");
        let (_, r) = list[0];
        assert!(
            r.h >= 56.0,
            "{w}x{h} dp: row is {} high, want 56+",
            r.h
        );
        assert!(
            r.w >= dw - safe[0] - safe[2] - 40.0,
            "{w}x{h}: row is {} wide of {} dp",
            r.w,
            dw
        );
        assert!(
            r.x >= safe[0] - 0.5 && r.right() <= dw - safe[2] + 0.5,
            "{w}x{h}: row {r:?} crosses a side inset"
        );
        assert!(r.h >= glass_bench_core::scale::MIN_TOUCH_DP, "{w}x{h}");
        assert!(dh > safe[1] + safe[3]);
    }
}

#[test]
fn the_tag_row_is_a_scrollable_chip_strip_not_a_clipped_line() {
    for (w, h, density, safe) in [PHONES[0], PHONES[1], PHONES[4]] {
        let p = open(w, h, density, safe);
        let view = p.app.live_view().unwrap();
        let phone = view.phone.as_ref().unwrap();
        assert!(
            phone.chip_draws().len() > 3,
            "{w}x{h}: {} chips",
            phone.chip_draws().len()
        );
        for (_, r, _) in phone.chip_draws() {
            assert!(r.w > 40.0, "{w}x{h}: chip only {} wide", r.w);
        }
        let some_cut = phone.chip_draws().iter().find(|(_, _, whole)| !*whole);
        assert!(some_cut.is_some() || phone.chip_draws().len() <= 4, "{w}x{h}: chips not scrolling");
    }
}

#[test]
fn the_live_screen_at_phone_size_has_a_finger_sized_guide_with_horizontal_fling() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    p.app.press(Key::Select);
    p.frames(4);
    let view = p.app.live_view().unwrap();
    assert!(
        view.phone.as_ref().unwrap().guide_row().is_some(),
        "Select did not open the guide"
    );
    let area = view.phone.as_ref().unwrap().guide_area();
    assert!(area.h >= 60.0, "guide area only {} high", area.h);
    let blocks: Vec<(Cell, _)> = targets(&p)
        .into_iter()
        .filter(|(c, _)| matches!(c, Cell::Block(..)))
        .collect();
    assert!(!blocks.is_empty(), "no guide blocks laid out");
    let (_, first) = blocks[0];
    assert!(first.h >= 48.0, "guide block {} high", first.h);
    for (_, b) in &blocks {
        assert!(b.w >= 48.0, "guide block only {} wide", b.w);
    }
    let before = view.phone.as_ref().unwrap().x_offset();
    p.drag((area.x + area.w * 0.8, area.y + area.h * 0.5), (area.x + area.w * 0.3, area.y + area.h * 0.5));
    p.frames(1);
    let at_release = p.app.live_view().unwrap().phone.as_ref().unwrap().x_offset();
    assert!(at_release > before, "a drag did not move the guide ({before} -> {at_release})");
    p.frames(40);
    let coasted = p.app.live_view().unwrap().phone.as_ref().unwrap().x_offset();
    assert!(
        coasted > at_release + 10.0,
        "the fling did not carry on: {at_release} -> {coasted}"
    );
}

#[test]
fn the_now_playing_card_is_readable_at_phone_size() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    p.app.press(Key::Select);
    p.frames(4);
    let view = p.app.live_view().unwrap();
    let card = view.phone.as_ref().unwrap().card_area();
    let dw = w / density;
    assert!(
        card.h >= 120.0,
        "card is {} high, want room for title, time and line",
        card.h
    );
    assert!(card.w >= dw - safe[0] - safe[2] - 40.0, "card is {} wide", card.w);
    p.st.begin_frame(1.0 / 60.0);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    let texts: Vec<(String, f32)> = painter
        .items
        .iter()
        .filter_map(|i| match i {
            glass_bench_paint::Item::Text(t) if t.inked() => {
                Some((t.text.clone(), t.style.size))
            }
            _ => None,
        })
        .collect();
    let big: Vec<String> = texts
        .iter()
        .filter(|(_, s)| *s >= 22.0)
        .map(|(t, _)| t.clone())
        .collect();
    assert!(
        big.iter().any(|t| t.contains("Channel 1")),
        "no readable channel name on the card: {big:?}"
    );
    assert!(
        big.iter().any(|t| t.contains("Programme")),
        "no readable programme title on the card: {big:?}"
    );
}

#[test]
fn a_tap_on_a_channel_opens_its_guide_and_back_returns() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    let list = rows(&p);
    let (_, r) = list[1];
    p.tap_rect(r);
    p.frames(4);
    let view = p.app.live_view().unwrap();
    assert_eq!(
        view.phone.as_ref().unwrap().guide_row(),
        Some(1),
        "a tap on row 1 did not open its guide"
    );
    p.app.press(Key::Back);
    p.frames(4);
    assert!(
        p.app.live_view().unwrap().phone.as_ref().unwrap().guide_row().is_none(),
        "Back did not close the guide"
    );
}

#[test]
fn the_channel_list_scrolls_by_finger_and_the_fling_carries_on() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    let first = rows(&p)[0].1;
    let (x, y) = (first.x + first.w * 0.5, first.y + first.h * 0.5);
    p.drag((x, y + 200.0), (x, y + 20.0));
    p.frames(1);
    let at_release = rows(&p)[0].1.y;
    p.frames(40);
    let coasted = rows(&p)[0].1.y;
    assert!(
        coasted < first.y - 40.0,
        "the list did not scroll: {} -> {coasted}",
        first.y
    );
    assert!(
        coasted < at_release - 10.0,
        "the fling carried on: {at_release} -> {coasted}"
    );
}

#[test]
fn the_guide_moves_its_focus_with_the_arrow_keys() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    p.app.press(Key::Select);
    p.frames(4);
    let before = focus_block(&p);
    p.app.press(Key::Right);
    p.frames(2);
    let after = focus_block(&p);
    assert!(
        after.unwrap_or(0) > before.unwrap_or(0),
        "Right did not move the guide focus: {before:?} -> {after:?}"
    );
    p.app.press(Key::Left);
    p.frames(2);
    assert_eq!(focus_block(&p), before);
    let _ = pl::PX_PER_MIN;
}

#[test]
fn write_stills_of_the_phone_live_screen_when_asked() {
    let Ok(dir) = std::env::var("TVBENCH_STILLS_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sizes: [(f32, f32, f32, [f32; 4], &str); 5] = [
        (390.0, 844.0, 1.0, [0.0, 47.0, 0.0, 34.0], "phone_390x844"),
        (412.0, 900.0, 1.0, [0.0, 24.0, 0.0, 48.0], "phone_412x900"),
        (844.0, 390.0, 1.0, [48.0, 0.0, 0.0, 21.0], "phone_844x390"),
        (1280.0, 800.0, 1.0, [0.0; 4], "desk_1280x800"),
        (1920.0, 1080.0, 1.0, [0.0; 4], "tv_1920x1080"),
    ];
    for (w, h, density, safe, name) in sizes {
        let mut p = open(w, h, density, safe);
        p.frames(10);
        shot(&mut p, &dir, &format!("{name}_list"));
        p.app.press(Key::Select);
        p.frames(10);
        shot(&mut p, &dir, &format!("{name}_guide"));
    }
}

fn shot(p: &mut Phone, dir: &std::path::Path, name: &str) {
    p.st.begin_frame(1.0 / 60.0);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    p.st.r.render(&painter).unwrap();
    let (fw, fh, rgba) = p.st.r.read_rgba().unwrap();
    let path = dir.join(format!("{name}.png"));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

fn focus_block(p: &Phone) -> Option<usize> {
    p.app
        .live_view()
        .unwrap()
        .phone
        .as_ref()
        .and_then(|ph| ph.focused_block())
}
