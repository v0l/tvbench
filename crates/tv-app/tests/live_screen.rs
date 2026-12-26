use std::sync::Arc;
use std::time::Instant;

use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::{Destination, Region};
use tv_app::scenes::violations;
use tv_app::stage::Stage;
use tv_app::view_live::LiveView;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel, Group};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;

fn channels(n: usize, days: i64) -> Vec<EpgChannel> {
    (1..=n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}{}", if i % 3 == 0 { " HD" } else { "" }),
            );
            c.encrypted = i % 5 == 0;
            c.radio = i % 11 == 0;
            c.transponder = "10847 MHz H 23000".into();
            let step = 1800 + (i as i64 % 4) * 900;
            let mut t = T0 - 3600;
            let mut events = Vec::new();
            while t < T0 + days * 86400 {
                events.push(EpgEvent::new(
                    t,
                    t + step,
                    &format!("Programme {} {}", i, t / step % 97),
                ));
                t += step;
            }
            c.events = events;
            c.guide_loaded = true;
            c
        })
        .collect()
}

fn app_with(n: usize, days: i64) -> App {
    let mut a = App::new();
    a.wait_loaded();
    let model = EpgModel::new(channels(n, days), T0 + 600, 3 * 3600);
    a.open_live_with_model(model);
    a.settle(0.3);
    a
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

fn digit(a: &mut App, c: char) {
    a.input(Event::Key {
        key: KeyName::Char(c),
        down: true,
        mods: Mods::default(),
        repeat: false,
    });
    a.input(Event::Text(c.to_string()));
    a.input(Event::Key {
        key: KeyName::Char(c),
        down: false,
        mods: Mods::default(),
        repeat: false,
    });
    a.settle(0.05);
}

fn frame(a: &mut App, st: &mut Stage, w: f32, h: f32) {
    st.begin_frame(1.0 / 60.0);
    let _ = a.paint(st, w, h);
    a.step(1.0 / 60.0);
}

fn focused_number(a: &App) -> u32 {
    a.live_view()
        .unwrap()
        .model
        .focused_channel()
        .unwrap()
        .number
}

#[test]
fn the_channel_list_holds_the_scroll_anchor_line() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [
        (1280.0, 720.0),
        (390.0, 844.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3840.0, 2160.0),
    ] {
        let mut a = app_with(545, 1);
        let lay = tv_app::layout::Layout::new(w, h, 0);
        let mut line = Vec::new();
        for n in 0..16 {
            for _ in 0..40 {
                frame(&mut a, &mut st, w, h);
            }
            let v = a.live_view().unwrap();
            let area = v.geo.area;
            let (r, c) = v.grid_cell();
            let rect = a.slot_rect(r, c).unwrap();
            let in_view = (rect.center().1 - area.y) / area.h;
            let on_screen = rect.center().1 / lay.h;
            line.push(format!("d{n}:{in_view:.2}/{on_screen:.2}"));
            if n >= 6 {
                assert!(
                    (on_screen - tv_core::scroll::ANCHOR).abs() < 0.03,
                    "{w}x{h} down {n}: focused channel at {on_screen:.2} of the screen"
                );
            }
            key(&mut a, KeyName::Down);
        }
        println!(
            "ANCHOR {w}x{h} (of list view / of screen) {}",
            line.join(" ")
        );
    }
}

fn still(a: &mut App, st: &mut Stage, w: f32, h: f32, name: &str) {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    for _ in 0..8 {
        frame(a, st, w, h);
    }
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

#[test]
fn write_stills_of_the_grid_the_phone_programmes_a_long_description_and_no_guide() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [
        (1280.0, 720.0),
        (3840.0, 2160.0),
        (1278.0, 1394.0),
        (1920.0, 1080.0),
        (1024.0, 768.0),
    ] {
        let mut a = app_with(217, 1);
        key(&mut a, KeyName::Down);
        key(&mut a, KeyName::Right);
        still(&mut a, &mut st, w, h, "grid");
    }
    let mut a = app_with(217, 1);
    let mut st0 = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..4 {
        frame(&mut a, &mut st0, 390.0, 844.0);
    }
    key(&mut a, KeyName::Enter);
    key(&mut a, KeyName::Down);
    assert!(a.live_view().unwrap().programmes_row.is_some());
    still(&mut a, &mut st, 390.0, 844.0, "phone_programmes");
    let mut chans = channels(20, 1);
    chans[0].events.clear();
    for (w, h) in [(390.0, 844.0), (412.0, 900.0)] {
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(EpgModel::new(chans.clone(), T0 + 600, 3 * 3600));
        a.settle(0.3);
        for _ in 0..4 {
            frame(&mut a, &mut st0, w, h);
        }
        still(&mut a, &mut st, w, h, "phone_list");
        key(&mut a, KeyName::Enter);
        still(&mut a, &mut st, w, h, "programmes_empty");
    }
    let mut loading = channels(20, 1);
    for c in loading.iter_mut().take(3) {
        c.events.clear();
        c.guide_loaded = false;
    }
    for (w, h) in [
        (1278.0, 1394.0),
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
    ] {
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(EpgModel::new(loading.clone(), T0 + 600, 3 * 3600));
        a.settle(0.3);
        still(&mut a, &mut st, w, h, "grid_loading");
    }

    let mut chans = channels(30, 1);
    chans[0].events[3].title =
        "A very long programme title that keeps going past any block width".into();
    chans[0].events[3].description = "A long description of the programme. ".repeat(14);
    chans[0].events[3].genre = "Entertainment".into();
    chans[0].events[3].rating = "16+".into();
    chans[1].events.clear();
    let m = EpgModel::new(chans, T0 + 600, 3 * 3600);
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0)] {
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(m.clone());
        a.settle(0.3);
        for _ in 0..40 {
            let on = a
                .live_view()
                .unwrap()
                .model
                .focused_event()
                .map(|e| e.title.clone());
            if on.is_some_and(|t| t.starts_with("A very long")) {
                break;
            }
            key(&mut a, KeyName::Right);
        }
        let long = a
            .live_view()
            .unwrap()
            .model
            .focused_event()
            .map(|e| e.title.clone());
        assert!(
            long.is_some_and(|t| t.starts_with("A very long")),
            "focus the long programme"
        );
        still(&mut a, &mut st, w, h, "long_description");
        key(&mut a, KeyName::Down);
        assert!(a.live_view().unwrap().model.focused_event().is_none());
        still(&mut a, &mut st, w, h, "no_guide");
    }
}

#[test]
fn page_keys_and_number_entry_move_the_channel_focus() {
    let mut a = app_with(217, 1);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..3 {
        frame(&mut a, &mut st, 1920.0, 1080.0);
    }
    assert_eq!(focused_number(&a), 1);
    key(&mut a, KeyName::PageDown);
    let n = focused_number(&a);
    assert!(n > 3 && n < 30, "{n}");
    key(&mut a, KeyName::PageUp);
    assert_eq!(focused_number(&a), 1);
    for c in ['1', '0', '1'] {
        digit(&mut a, c);
    }
    assert_eq!(focused_number(&a), 101);
    assert_eq!(a.live_view().unwrap().entry_text(), "101");
    a.settle(2.5);
    assert_eq!(a.live_view().unwrap().entry_text(), "");
    assert_eq!(focused_number(&a), 101);
}

#[test]
fn evdev_402_and_403_page_the_live_list_like_page_up_and_down() {
    let mut a = app_with(217, 1);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..3 {
        frame(&mut a, &mut st, 1920.0, 1080.0);
    }
    assert_eq!(focused_number(&a), 1);
    key(&mut a, tv_core::remote::evdev_key(403).unwrap());
    let n = focused_number(&a);
    assert!(n > 3 && n < 30, "{n}");
    key(&mut a, tv_core::remote::evdev_key(402).unwrap());
    assert_eq!(focused_number(&a), 1);
}

#[test]
fn the_group_chips_filter_with_left_and_right_and_select() {
    let mut a = app_with(60, 1);
    key(&mut a, KeyName::Up);
    assert!(a.live_view().unwrap().chips_focus);
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Enter);
    let v = a.live_view().unwrap();
    assert_eq!(v.model.group(), Group::Radio);
    assert_eq!(v.model.count(), 5);
    key(&mut a, KeyName::Left);
    key(&mut a, KeyName::Left);
    key(&mut a, KeyName::Enter);
    assert_eq!(a.live_view().unwrap().model.group(), Group::Favourites);
    assert_eq!(a.live_view().unwrap().model.count(), 0);
}

#[test]
fn up_from_the_first_channel_reaches_the_chips_then_the_menu_and_back_returns() {
    let mut a = app_with(20, 1);
    key(&mut a, KeyName::Up);
    assert!(a.live_view().unwrap().chips_focus);
    assert_eq!(a.region(), Region::Content);
    key(&mut a, KeyName::Up);
    assert!(a.menu_has_focus());
    key(&mut a, KeyName::Left);
    assert_eq!(a.menu_tab(), Destination::Library.index());
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Right);
    assert_eq!(a.menu_tab(), Destination::Settings.index());
    key(&mut a, KeyName::Left);
    key(&mut a, KeyName::Down);
    assert_eq!(a.region(), Region::Content);
}

#[test]
fn select_on_a_programme_tunes_and_back_returns_to_the_guide() {
    let mut a = app_with(20, 1);
    a.use_fake_player();
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Right);
    let id = a
        .live_view()
        .unwrap()
        .model
        .focused_channel()
        .unwrap()
        .id
        .clone();
    key(&mut a, KeyName::Enter);
    assert!(
        a.live_view().unwrap().panel.is_some(),
        "the fixture is in the future"
    );
    key(&mut a, KeyName::Enter);
    assert_eq!(a.playing.as_ref(), Some(&id));
    key(&mut a, KeyName::Escape);
    key(&mut a, KeyName::Escape);
    a.settle(0.3);
    assert!(a.playing.is_none());
    assert_eq!(a.screen_name(), "live");
}

#[test]
fn a_guide_refresh_is_stopped_when_a_stream_starts_and_not_started_while_watching() {
    let mut a = app_with(20, 1);
    a.use_fake_player();
    {
        let v = a.live_view_mut().unwrap();
        v.mark_refreshing_for_test();
        assert!(v.is_refreshing());
    }
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Enter);
    a.settle(0.2);
    let v = a.live_view().unwrap();
    assert!(
        !v.is_refreshing(),
        "the refresh must give the tuner to the stream"
    );
    assert!(v.status.contains("paused"), "{}", v.status);
    let started = v.refreshes_started;
    assert!(
        a.playing.is_some() || a.playback_phase().is_some(),
        "nothing is playing"
    );
    for _ in 0..60 {
        a.settle(1.0);
        if a.playing.is_none() {
            break;
        }
        assert_eq!(
            a.live_view().unwrap().refreshes_started,
            started,
            "no refresh while watching"
        );
    }
}

#[test]
fn a_1280_wide_desktop_window_shows_the_guide_grid_and_select_on_a_programme_plays() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [
        (1278.0, 1394.0),
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
    ] {
        let mut a = app_with(20, 1);
        a.use_fake_player();
        for _ in 0..4 {
            frame(&mut a, &mut st, w, h);
        }
        let lay = tv_app::layout::Layout::new(w, h, 0);
        println!("STACKED {w}x{h} {}", lay.stacked());
        assert!(
            !a.live_view().unwrap().list_mode(),
            "{w}x{h} must show the grid"
        );
        key(&mut a, KeyName::Down);
        key(&mut a, KeyName::Right);
        let id = a
            .live_view()
            .unwrap()
            .model
            .focused_channel()
            .unwrap()
            .id
            .clone();
        key(&mut a, KeyName::Enter);
        if a.live_view().unwrap().panel.is_some() {
            key(&mut a, KeyName::Enter);
        }
        a.start_playback_for_scene_wait();
        assert_eq!(a.playing.as_ref(), Some(&id), "{w}x{h}");
    }
}

#[test]
fn the_empty_programmes_page_reads_this_channel_without_the_whole_guide() {
    let mut a = App::new();
    a.wait_loaded();
    let mut chans = channels(20, 1);
    chans[0].events.clear();
    a.open_live_with_model(EpgModel::new(chans, T0 + 600, 3 * 3600));
    a.settle(0.3);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..4 {
        frame(&mut a, &mut st, 390.0, 844.0);
    }
    key(&mut a, KeyName::Enter);
    assert!(a.live_view().unwrap().phone.as_ref().unwrap().guide_row().is_some());
    let started = a.live_view().unwrap().refreshes_started;
    key(&mut a, KeyName::Enter);
    let v = a.live_view().unwrap();
    assert_eq!(v.reads_scoped, 1);
    assert_eq!(v.refreshes_started, started + 1);
}

#[test]
fn read_this_channel_does_nothing_while_the_user_watches_and_says_why() {
    let mut a = App::new();
    a.wait_loaded();
    let mut chans = channels(20, 1);
    chans[0].events.clear();
    a.open_live_with_model(EpgModel::new(chans, T0 + 600, 3 * 3600));
    a.settle(0.3);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..4 {
        frame(&mut a, &mut st, 390.0, 844.0);
    }
    key(&mut a, KeyName::Enter);
    assert!(a.live_view().unwrap().phone.as_ref().unwrap().guide_row().is_some());
    a.live_view_mut().unwrap().set_watching(true);
    a.input(Event::Key {
        key: KeyName::Enter,
        down: true,
        mods: Mods::default(),
        repeat: false,
    });
    a.input(Event::Key {
        key: KeyName::Enter,
        down: false,
        mods: Mods::default(),
        repeat: false,
    });
    let v = a.live_view().unwrap();
    assert_eq!(v.reads_scoped, 0);
    assert!(!v.is_refreshing());
    assert!(
        a.toast_text()
            .is_some_and(|t| t.contains("while you watch")),
        "{:?}",
        a.toast_text()
    );
}

#[test]
fn the_list_row_without_events_says_loading_while_the_worker_loads_and_no_data_after() {
    let c = &channels(1, 1)[0];
    let mut c = c.clone();
    c.events.clear();
    assert_eq!(
        tv_app::live_paint::missing_guide_text(&c, true),
        tv_app::view_live::NO_GUIDE_YET
    );
    assert_eq!(
        tv_app::live_paint::missing_guide_text(&c, false),
        "No guide data"
    );
}

#[test]
fn the_phone_width_list_opens_a_programme_list_and_select_tunes() {
    let mut a = app_with(20, 1);
    a.use_fake_player();
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for _ in 0..4 {
        frame(&mut a, &mut st, 390.0, 844.0);
    }
    assert!(a.live_view().unwrap().list_mode());
    key(&mut a, KeyName::Enter);
    for _ in 0..3 {
        frame(&mut a, &mut st, 390.0, 844.0);
    }
    assert!(a.live_view().unwrap().phone.as_ref().unwrap().guide_row().is_some());
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Escape);
    assert!(a.live_view().unwrap().phone.as_ref().unwrap().guide_row().is_none());
    key(&mut a, KeyName::Enter);
    let v = a.live_view().unwrap();
    assert!(
        v.phone.as_ref().unwrap().guide_row().is_some(),
        "second open"
    );
    key(&mut a, KeyName::Enter);
    a.start_playback_for_scene_wait();
    assert!(
        a.playing.is_some(),
        "{:?} {} {:?}",
        a.live_view().and_then(|v| v.phone.as_ref().and_then(|p| p.guide_row())),
        a.screen_name(),
        a.toast_text()
    );
}

#[test]
fn layouts_at_four_sizes_have_no_overlap_and_the_now_line_in_view() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let shots = std::env::var("TVBENCH_SHOTS").ok();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
    ] {
        let mut a = app_with(217, 1);
        key(&mut a, KeyName::Down);
        key(&mut a, KeyName::Right);
        for _ in 0..8 {
            frame(&mut a, &mut st, w, h);
        }
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        let bad = violations(&boxes, w, h, 0.0);
        assert!(bad.is_empty(), "{w}x{h}: {bad:?}");
        assert!(boxes.len() > 8, "{w}x{h}: {} texts", boxes.len());
        if w > 1000.0 {
            let v = a.live_view().unwrap();
            assert!(v.model.now_fraction().is_some());
            let now_line = p.panel_rects().len();
            let _ = now_line;
        }
        if let Some(dir) = &shots {
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(dir).join(format!("live_grid_{w}x{h}.png"));
            glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
    }
}

#[test]
fn two_thousand_channels_with_a_week_of_events_only_build_the_visible_rows() {
    let mut a = app_with(2000, 7);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1920.0, 1080.0), (390.0, 844.0)] {
        for _ in 0..5 {
            frame(&mut a, &mut st, w, h);
        }
        let mut times = Vec::new();
        for i in 0..90 {
            let k = if i % 9 == 8 {
                KeyName::PageDown
            } else {
                KeyName::Down
            };
            key(&mut a, k);
            let t = Instant::now();
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
            times.push(t.elapsed().as_secs_f32() * 1000.0);
            let v = a.live_view().unwrap();
            assert!(v.frame_rows <= 40, "{w}x{h}: {} rows built", v.frame_rows);
        }
        times.sort_by(|x, y| x.total_cmp(y));
        let median = times[times.len() / 2];
        let p95 = times[times.len() * 95 / 100];
        println!(
            "2000 channels {w}x{h}: median {median:.2} ms, p95 {p95:.2} ms, rows built {}",
            a.live_view().unwrap().frame_rows
        );
        assert!(a.live_view().unwrap().model.focus_row() > 50);
        let v = a.live_view_mut().unwrap();
        v.model.jump_to_row(0);
    }
    let m = EpgModel::new(channels(2000, 7), T0, 3 * 3600);
    let v = LiveView::with_model(m);
    assert!(v.model.count() == 2000);
}
