#[path = "common/phone.rs"]
mod phone;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_core::input::TouchPhase;
use glass_bench_paint::Item;
use phone::{PHONES, Phone};
use tv_app::view_live::LiveView;
use tv_app::view_live::phone::PhoneLive;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;
const COUNT: usize = 60;

fn channels(n: usize) -> Vec<EpgChannel> {
    (1..=n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}{}", if i % 3 == 0 { " HD" } else { "" }),
            );
            c.encrypted = i % 5 == 0;
            c.guide_loaded = true;
            let mut t = T0 - 1800;
            let mut events = Vec::new();
            for k in 0..12 {
                events.push(EpgEvent::new(t, t + 1800, &format!("Programme {i}.{k}")));
                t += 1800;
            }
            c.events = events;
            c
        })
        .collect()
}

fn open(w: f32, h: f32, density: f32, safe: [f32; 4]) -> Phone {
    open_with(w, h, density, safe, channels(COUNT))
}

fn open_with(w: f32, h: f32, density: f32, safe: [f32; 4], chans: Vec<EpgChannel>) -> Phone {
    let mut p = Phone::new(w, h, density, safe);
    let model = EpgModel::new(chans, T0 + 600, 3 * 3600);
    p.app.open_live_with_model(model);
    p.app
        .live_view_mut()
        .unwrap()
        .set_clock_offset(T0 + 600 - tv_app::view_details::now_secs());
    p.frames(6);
    p
}

fn view(p: &Phone) -> &LiveView {
    p.app.live_view().unwrap()
}

fn live(p: &Phone) -> &PhoneLive {
    view(p).phone.as_deref().expect("phone live layout")
}

fn block(p: &Phone, row: usize, nth: usize) -> Rect {
    live(p)
        .blocks()
        .iter()
        .filter(|b| b.0 == row)
        .nth(nth)
        .unwrap_or_else(|| panic!("no block {nth} in row {row}"))
        .2
}

fn texts(p: &mut Phone) -> Vec<(String, f32)> {
    p.st.begin_frame(1.0 / 60.0);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    painter
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text(t) if t.inked() => Some((t.text.clone(), t.style.size)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_phone_channel_row_is_full_width_finger_sized_and_has_its_own_programme_strip() {
    for (w, h, density, safe) in PHONES {
        let p = open(w, h, density, safe);
        let (dw, dh) = (w / density, h / density);
        let area = live(&p).list_area();
        let heads = live(&p).channel_heads();
        assert!(!heads.is_empty(), "{w}x{h}: no channel rows");
        for (_, r) in &heads {
            assert!(r.h >= 56.0, "{w}x{h}: row is {} high", r.h);
            assert!((r.w - area.w).abs() < 0.5, "{w}x{h}: row {r:?} in {area:?}");
        }
        if dh > dw {
            assert!(
                area.w >= dw - safe[0] - safe[2] - 33.0,
                "{w}x{h}: list is {} wide of {dw}",
                area.w
            );
        }
        assert!(
            area.x >= safe[0] && area.right() <= dw - safe[2],
            "{area:?}"
        );
        let strip = block(&p, 0, 0);
        assert!(strip.h >= 48.0, "{w}x{h}: programme is {} high", strip.h);
        assert!(strip.y >= heads[0].1.bottom() - 0.5);
    }
}

#[test]
fn the_list_and_the_now_card_never_overlap_or_leave_the_screen() {
    for (w, h, density, safe) in PHONES {
        let p = open(w, h, density, safe);
        let (dw, dh) = (w / density, h / density);
        let (list, card) = (live(&p).list_area(), live(&p).card_area());
        assert!(
            list.bottom() <= card.y || list.right() <= card.x,
            "{w}x{h}: list {list:?} under card {card:?}"
        );
        assert!(card.right() <= dw - safe[2] && card.bottom() <= dh - safe[3]);
        assert!(card.h >= 120.0 && card.w >= 220.0, "{w}x{h}: card {card:?}");
        for b in live(&p).blocks() {
            assert!(b.2.x >= list.x - 0.5 && b.2.right() <= list.right() + 0.5);
            assert!(b.2.bottom() <= list.bottom() + 0.5, "{w}x{h}: {b:?}");
        }
    }
}

#[test]
fn the_tags_are_their_own_chip_row_and_a_finger_drag_scrolls_it() {
    for (w, h, density, safe) in [PHONES[0], PHONES[1], PHONES[2], PHONES[4]] {
        let mut p = open(w, h, density, safe);
        let draws = view(&p).chip_draws.clone();
        assert!(draws.iter().all(|d| d.1.h >= 44.0), "{draws:?}");
        assert!(draws[0].1.bottom() <= live(&p).list_area().y);
        assert!(draws.iter().any(|d| !d.2), "{w}x{h}: the chips all fit");
        let first = draws[0].1;
        let y = first.y + first.h * 0.5;
        p.drag((w / density * 0.8, y), (w / density * 0.2, y));
        p.frames(3);
        let after = view(&p).chip_draws[0].1.x;
        assert!(after < first.x - 40.0, "{w}x{h}: {} -> {after}", first.x);
    }
}

#[test]
fn a_sideways_fling_moves_the_guide_in_time_and_carries_on() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    let strip = block(&p, 1, 0);
    let y = strip.y + strip.h * 0.5;
    let before = live(&p).time_offset();
    p.drag((330.0, y), (130.0, y));
    let at_release = live(&p).time_offset();
    assert!(at_release > before + 100.0, "{before} -> {at_release}");
    p.frames(30);
    let coasted = live(&p).time_offset();
    assert!(coasted > at_release + 20.0, "{at_release} -> {coasted}");
    assert_eq!(live(&p).list_offset(), 0.0);
    p.frames(120);
    let rest = live(&p).time_offset();
    p.frames(30);
    assert_eq!(live(&p).time_offset(), rest, "the fling never settles");
}

#[test]
fn a_vertical_fling_scrolls_the_channels_and_reaches_the_last_one_above_the_card() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    let time = live(&p).time_offset();
    p.drag((200.0, 500.0), (200.0, 300.0));
    let at_release = live(&p).list_offset();
    assert!(at_release > 100.0, "{at_release}");
    p.frames(30);
    assert!(live(&p).list_offset() > at_release + 20.0);
    assert_eq!(live(&p).time_offset(), time);
    for _ in 0..40 {
        p.drag((200.0, 560.0), (200.0, 180.0));
        p.frames(6);
    }
    p.frames(60);
    let list = live(&p).list_area();
    let last = live(&p)
        .channel_heads()
        .into_iter()
        .find(|(i, _)| *i == COUNT - 1)
        .expect("last channel laid out");
    assert!(
        last.1.y >= list.y && last.1.bottom() <= list.bottom(),
        "{last:?}"
    );
}

fn programme(p: &Phone, row: usize, index: usize) -> Rect {
    live(p)
        .blocks()
        .iter()
        .find(|b| b.0 == row && b.1 == index)
        .unwrap_or_else(|| panic!("programme {index} of row {row} is not on screen"))
        .2
}

fn dp(p: &Phone, r: Rect) -> Rect {
    let k = tv_app::layout::Layout::new(p.w, p.h, 0).scale / p.density;
    Rect::new(r.x * k, r.y * k, r.w * k, r.h * k)
}

#[test]
fn a_tap_on_a_later_programme_opens_its_panel_with_a_finger_sized_play_button() {
    for (w, h, density, safe) in PHONES {
        let mut p = open(w, h, density, safe);
        p.app.use_fake_player();
        let later = programme(&p, 0, 2);
        p.tap_rect(later);
        let panel = view(&p).panel.clone().expect("the programme panel");
        assert_eq!((panel.row, panel.event), (0, 2), "{w}x{h}");
        assert!(p.app.playing.is_none());
        let drawn = texts(&mut p);
        for want in ["Programme 1.2", "No description in the guide"] {
            assert!(
                drawn
                    .iter()
                    .any(|(t, _)| t.replace('\n', " ").contains(want)),
                "{w}x{h}: {want} is not on the panel {drawn:?}"
            );
        }
        let play = dp(&p, p.app.slot_rect(0, 98).expect("play button"));
        let sheet = dp(&p, p.app.slot_rect(0, 99).expect("panel"));
        assert!(
            play.x >= sheet.x && play.right() <= sheet.right(),
            "{w}x{h}: play {play:?} leaves the panel {sheet:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|(t, _)| t.replace('\n', " ").contains("30 min")),
            "{w}x{h}: the duration is cut off {drawn:?}"
        );
        assert!(
            p.app.slot_rect(1, 0).is_none(),
            "{w}x{h}: a channel row behind the panel still takes taps"
        );
        assert!(play.h >= 48.0, "{w}x{h}: play is {} high", play.h);
        assert!(
            play.x >= safe[0] && play.bottom() <= h / density - safe[3],
            "{w}x{h}: play {play:?} is off screen"
        );
        p.tap_rect(play);
        p.app.start_playback_for_scene_wait();
        assert!(p.app.playing.is_some(), "{w}x{h} {:?}", p.app.toast_text());
    }
}

#[test]
fn select_on_an_empty_programme_strip_reads_the_channel_with_keys_too() {
    let (w, h, density, safe) = PHONES[0];
    let mut chans = channels(COUNT);
    chans[0].events.clear();
    let mut p = open_with(w, h, density, safe, chans);
    p.app.press(Key::Right);
    p.app.press(Key::Select);
    p.frames(3);
    assert_eq!(view(&p).reads_scoped, 1);
    assert!(p.app.playing.is_none());
}

#[test]
fn the_panel_keeps_its_cast_and_text_apart_at_every_phone_size() {
    for (w, h, density, safe) in PHONES {
        let mut p = open(w, h, density, safe);
        let later = programme(&p, 0, 2);
        p.tap_rect(later);
        p.app.live_view_mut().unwrap().set_programme_info_for_test(
            tv_core::metadata::programme::ProgrammeInfo {
                cast: vec!["Ann Actor".into(), "Bo Player".into()],
                poster_url: Some("http://127.0.0.1:1/poster.png".into()),
                ..Default::default()
            },
        );
        p.frames(3);
        let drawn = texts(&mut p);
        assert!(
            drawn.iter().any(|(t, _)| t.starts_with("With Ann")),
            "{w}x{h}: {drawn:?}"
        );
        p.st.begin_frame(1.0 / 60.0);
        let boxes = p.app.paint(&mut p.st, p.w, p.h).text_boxes();
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                let apart = a.1 + a.3 <= b.1 + 1.0
                    || b.1 + b.3 <= a.1 + 1.0
                    || a.2 + a.4 <= b.2 + 1.0
                    || b.2 + b.4 <= a.2 + 1.0;
                assert!(apart, "{w}x{h}: {a:?} overlaps {b:?}");
            }
        }
    }
}

#[test]
fn back_closes_the_programme_panel_on_a_phone() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    let later = block(&p, 1, 2);
    p.tap_rect(later);
    assert!(view(&p).panel.is_some());
    let back = p.app.back_control_rect().expect("a Back button");
    let back = dp(&p, back);
    p.tap_rect(back);
    assert!(view(&p).panel.is_none(), "tapping Back");
    let later = programme(&p, 1, 2);
    p.tap_rect(later);
    p.app.press(Key::Back);
    p.frames(3);
    assert!(view(&p).panel.is_none());
    assert!(!live(&p).blocks().is_empty());
}

#[test]
fn a_channel_with_no_guide_is_read_from_the_now_card() {
    for (w, h, density, safe) in PHONES {
        let mut chans = channels(COUNT);
        chans[0].events.clear();
        let mut p = open_with(w, h, density, safe, chans);
        let drawn = texts(&mut p);
        assert!(
            drawn.iter().any(|(t, _)| t == "Read this channel now"),
            "{w}x{h}: {drawn:?}"
        );
        let button = live(&p).read_button().expect("read button");
        assert!(button.h >= 48.0, "{w}x{h}: {button:?}");
        assert!(button.bottom() <= live(&p).card_area().bottom() + 0.5);
        p.tap_rect(button);
        assert_eq!(view(&p).reads_scoped, 1, "{w}x{h}");
        assert!(p.app.playing.is_none());
    }
}

#[test]
fn a_tap_on_a_channel_or_its_current_programme_tunes_it() {
    let (w, h, density, safe) = PHONES[0];
    for head in [true, false] {
        let mut p = open(w, h, density, safe);
        p.app.use_fake_player();
        let at = if head {
            live(&p).channel_heads()[1].1
        } else {
            block(&p, 1, 1)
        };
        p.tap_rect(at);
        assert_eq!(view(&p).model.focus_row(), 1, "head={head}");
        p.app.start_playback_for_scene_wait();
        assert!(
            p.app.playing.is_some(),
            "head={head} {:?}",
            p.app.toast_text()
        );
    }
}

#[test]
fn the_now_card_is_readable_at_every_phone_size() {
    for (w, h, density, safe) in PHONES {
        let mut p = open(w, h, density, safe);
        let drawn = texts(&mut p);
        for want in ["Channel 1", "Programme 1.1"] {
            assert!(
                drawn.iter().any(|(t, s)| *s >= 18.0 && t.contains(want)),
                "{w}x{h}: {want} not readable"
            );
        }
        assert!(drawn.iter().all(|(_, s)| *s >= 12.0), "{w}x{h}: {drawn:?}");
    }
}

#[test]
fn pulling_the_list_down_at_the_top_reads_the_guide_again() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    let started = view(&p).refreshes_started;

    p.drag((200.0, 300.0), (200.0, 330.0));
    p.frames(10);
    assert_eq!(view(&p).refreshes_started, started, "a short pull");

    p.touch(TouchPhase::Started, 200.0, 300.0);
    p.touch(TouchPhase::Moved, 200.0, 450.0);
    p.touch(TouchPhase::Moved, 200.0, 560.0);
    assert!(live(&p).page.pull_armed());
    assert!(
        texts(&mut p)
            .iter()
            .any(|(t, _)| t.starts_with("Release to")),
        "no release hint"
    );
    p.touch(TouchPhase::Ended, 200.0, 560.0);
    p.frames(3);
    assert_eq!(view(&p).refreshes_started, started + 1);
    p.frames(60);
    assert_eq!(live(&p).page.pulled(), 0.0);
}

#[test]
fn a_pull_reads_the_channels_at_the_top_even_when_the_focus_is_far_down() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    for _ in 0..30 {
        p.app.press(Key::Down);
    }
    p.frames(30);
    for _ in 0..30 {
        p.drag((200.0, 200.0), (200.0, 560.0));
        p.frames(6);
        if live(&p).list_offset() == 0.0 {
            break;
        }
    }
    p.frames(60);
    assert_eq!(view(&p).model.focus_row(), 30);
    let started = view(&p).refreshes_started;
    p.touch(TouchPhase::Started, 200.0, 300.0);
    p.touch(TouchPhase::Moved, 200.0, 450.0);
    p.touch(TouchPhase::Moved, 200.0, 560.0);
    p.touch(TouchPhase::Ended, 200.0, 560.0);
    p.frames(1);
    assert_eq!(view(&p).refreshes_started, started + 1);
    let top = view(&p).model.channel(0).unwrap().id.clone();
    assert_eq!(view(&p).refresh_asked.first(), Some(&top));
}

#[test]
fn dragging_down_from_further_down_the_list_scrolls_and_does_not_refresh() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    p.drag((200.0, 560.0), (200.0, 200.0));
    p.frames(60);
    let (offset, started) = (live(&p).list_offset(), view(&p).refreshes_started);
    p.drag((200.0, 300.0), (200.0, 420.0));
    p.frames(10);
    assert!(live(&p).list_offset() < offset);
    assert_eq!(view(&p).refreshes_started, started);
}

#[test]
fn arrow_keys_keep_the_focused_channel_and_programme_on_screen() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    for _ in 0..12 {
        p.app.press(Key::Down);
        p.frames(2);
    }
    p.frames(30);
    assert_eq!(view(&p).model.focus_row(), 12);
    let list = live(&p).list_area();
    let head = live(&p)
        .channel_heads()
        .into_iter()
        .find(|(i, _)| *i == 12)
        .unwrap()
        .1;
    assert!(
        head.y >= list.y && head.bottom() <= list.bottom(),
        "{head:?}"
    );

    let time = live(&p).time_offset();
    for _ in 0..5 {
        p.app.press(Key::Right);
        p.frames(2);
    }
    p.frames(30);
    assert!(live(&p).time_offset() > time + 100.0);
}

#[test]
fn guides_are_loaded_for_the_channels_scrolled_to_on_a_phone() {
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    for _ in 0..6 {
        p.drag((200.0, 560.0), (200.0, 180.0));
        p.frames(6);
    }
    p.frames(60);
    let top = live(&p).top_row();
    assert!(top > 10, "{top}");
    let seen = view(&p).visible_range();
    assert!(
        seen.contains(&(top + 1)),
        "{seen:?} does not cover row {top}"
    );
}

#[test]
fn a_tv_or_desktop_window_keeps_the_grid() {
    for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0)] {
        let p = open(w, h, 1.0, [0.0; 4]);
        assert!(view(&p).phone.is_none(), "{w}x{h}");
        assert!(!view(&p).list_mode(), "{w}x{h}");
    }
}

#[test]
fn write_stills_of_the_phone_live_screen_when_asked() {
    let Ok(dir) = std::env::var("TVBENCH_STILLS_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sizes: [(f32, f32, f32, [f32; 4], &str); 6] = [
        (390.0, 844.0, 1.0, PHONES[0].3, "390x844"),
        (412.0, 900.0, 1.0, PHONES[1].3, "412x900"),
        (1008.0, 2244.0, 2.25, PHONES[2].3, "1008x2244"),
        (844.0, 390.0, 1.0, PHONES[3].3, "844x390"),
        (1280.0, 800.0, 1.0, [0.0; 4], "1280x800"),
        (1920.0, 1080.0, 1.0, [0.0; 4], "1920x1080"),
    ];
    for (w, h, density, safe, name) in sizes {
        let mut p = open(w, h, density, safe);
        p.frames(10);
        shot(&mut p, &dir, name);
    }
    let (w, h, density, safe) = PHONES[0];
    let mut p = open(w, h, density, safe);
    let later = block(&p, 1, 2);
    p.tap_rect(later);
    p.frames(30);
    shot(&mut p, &dir, "390x844_panel");
    let mut chans = channels(COUNT);
    chans[0].events.clear();
    let mut p = open_with(w, h, density, safe, chans);
    p.frames(30);
    shot(&mut p, &dir, "390x844_no_guide");
}

fn shot(p: &mut Phone, dir: &std::path::Path, name: &str) {
    p.st.begin_frame(1.0 / 60.0);
    let painter = p.app.paint(&mut p.st, p.w, p.h);
    p.st.r.render(&painter).unwrap();
    let (fw, fh, rgba) = p.st.r.read_rgba().unwrap();
    let path = dir.join(format!("{name}.png"));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}
