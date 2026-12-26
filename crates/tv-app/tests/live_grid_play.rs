use std::sync::Arc;

use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::scenes::violations;
use tv_app::stage::Stage;
use tv_app::view_live::PAST_REASON;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::MediaId;

fn now() -> i64 {
    tv_app::view_details::now_secs()
}

fn channels(n: usize) -> Vec<EpgChannel> {
    let t = now();
    (1..=n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("demo", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            c.transponder = "10847 MHz V 23000".into();
            let mut e = vec![
                EpgEvent::new(t - 7200, t - 3600, &format!("Earlier {i}")),
                EpgEvent::new(t - 600, t + 1800, &format!("On now {i}")),
                EpgEvent::new(t + 1800, t + 5400, &format!("Later {i}")),
            ];
            e[2].description = "A longer description of the later programme".into();
            c.events = e;
            c.guide_loaded = true;
            c
        })
        .collect()
}

fn app_with(n: usize) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(EpgModel::new(channels(n), now(), 3 * 3600));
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

fn focused_title(a: &App) -> String {
    a.live_view()
        .unwrap()
        .model
        .focused_event()
        .map(|e| e.title.clone())
        .unwrap_or_default()
}

#[test]
fn select_on_the_programme_on_now_plays_and_back_returns_to_the_same_grid_cell() {
    let mut a = app_with(12);
    a.use_fake_player();
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Down);
    assert_eq!(focused_title(&a), "On now 3");
    let cell = a.live_view().unwrap().grid_cell();
    let scroll = a.live_view().unwrap().scroll_offset();
    key(&mut a, KeyName::Enter);
    assert_eq!(a.playing.as_ref().map(|i| i.id.as_str()), Some("channel-3"));
    key(&mut a, KeyName::Escape);
    key(&mut a, KeyName::Escape);
    a.settle(0.3);
    assert!(a.playing.is_none());
    assert_eq!(a.screen_name(), "live");
    let v = a.live_view().unwrap();
    assert_eq!(v.grid_cell(), cell);
    assert_eq!(v.scroll_offset(), scroll);
    assert_eq!(v.model.focused_channel().unwrap().number, 3);
    assert!(!v.list_mode());
}

#[test]
fn select_on_a_future_programme_opens_the_panel_and_play_channel_now_plays() {
    let mut a = app_with(6);
    a.use_fake_player();
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Right);
    assert_eq!(focused_title(&a), "Later 2");
    key(&mut a, KeyName::Enter);
    assert!(a.playing.is_none(), "a future programme does not tune");
    let panel = a.live_view().unwrap().panel.clone().expect("panel");
    assert_eq!(panel.row, 1);
    key(&mut a, KeyName::Escape);
    assert!(a.live_view().unwrap().panel.is_none());
    assert!(a.playing.is_none());
    key(&mut a, KeyName::Enter);
    assert!(a.live_view().unwrap().panel.is_some());
    key(&mut a, KeyName::Enter);
    assert_eq!(a.playing.as_ref().map(|i| i.id.as_str()), Some("channel-2"));
}

#[test]
fn select_on_a_past_programme_says_it_is_over_and_the_channel_name_plays() {
    let mut a = app_with(6);
    a.use_fake_player();
    key(&mut a, KeyName::Left);
    assert_eq!(focused_title(&a), "Earlier 1");
    key(&mut a, KeyName::Enter);
    assert!(a.playing.is_none());
    assert_eq!(a.toast_text(), Some(PAST_REASON));
    key(&mut a, KeyName::Left);
    key(&mut a, KeyName::Left);
    key(&mut a, KeyName::Enter);
    assert_eq!(a.playing.as_ref().map(|i| i.id.as_str()), Some("channel-1"));
}

#[test]
fn tab_switches_between_the_grid_and_the_list_keeps_the_channel_and_is_remembered() {
    let dir = std::env::temp_dir().join(format!("tvb-live-view-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut a = app_with(12);
    a.persist_to(&dir);
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Down);
    assert!(!a.live_view().unwrap().list_mode());
    key(&mut a, KeyName::Tab);
    let v = a.live_view().unwrap();
    assert!(v.list_mode());
    assert_eq!(v.model.focused_channel().unwrap().number, 3);
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Tab);
    let v = a.live_view().unwrap();
    assert!(!v.list_mode());
    assert_eq!(v.model.focused_channel().unwrap().number, 4);
    assert_eq!(focused_title(&a), "On now 4");
    key(&mut a, KeyName::Tab);
    assert!(a.live_view().unwrap().list_mode());

    let mut b = App::new();
    b.wait_loaded();
    b.persist_to(&dir);
    b.open_tab(tv_app::nav::Destination::Live.index());
    assert!(
        b.live_view().unwrap().list_mode(),
        "the chosen view is remembered across restarts"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_channel_without_events_says_no_guide_yet_loading_instead_of_a_blank_row() {
    let mut chans = channels(3);
    chans[1].events.clear();
    chans[1].guide_loaded = false;
    let c = chans[1].clone();
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(EpgModel::new(chans, now(), 3 * 3600));
    a.settle(0.3);
    assert_eq!(
        tv_app::live_paint::missing_guide_text(&c, true),
        tv_app::view_live::NO_GUIDE_YET
    );
    assert_eq!(
        tv_app::live_paint::missing_guide_text(&c, false),
        tv_app::view_live::NO_GUIDE_YET
    );
    let mut loaded = c.clone();
    loaded.guide_loaded = true;
    assert_eq!(
        tv_app::live_paint::missing_guide_text(&loaded, false),
        "No guide data"
    );
    assert_eq!(
        tv_app::live_paint::missing_guide_text(&loaded, true),
        tv_app::view_live::NO_GUIDE_YET
    );
}

fn skip_clock(a: &mut App, secs: i64) {
    let now = tv_app::view_details::now_secs() + secs;
    a.live_view_mut().unwrap().set_clock(now);
    a.settle(1.3);
}

fn play_and_come_back(a: &mut App, past: i64) {
    key(a, KeyName::Enter);
    assert!(a.playing.is_some());
    skip_clock(a, past);
    key(a, KeyName::Escape);
    a.settle(0.3);
    assert!(a.playing.is_none());
    assert_eq!(a.screen_name(), "live");
}

#[test]
fn back_after_the_programme_ended_focuses_what_is_on_now_and_select_plays() {
    let mut a = app_with(6);
    a.use_fake_player();
    key(&mut a, KeyName::Down);
    assert_eq!(focused_title(&a), "On now 2");
    play_and_come_back(&mut a, 2000);
    assert_eq!(focused_title(&a), "Later 2");
    key(&mut a, KeyName::Enter);
    assert_eq!(a.playing.as_ref().map(|i| i.id.as_str()), Some("channel-2"));
}

#[test]
fn idle_across_a_programme_boundary_the_focus_stays_on_the_cell_on_now() {
    let mut a = app_with(4);
    a.use_fake_player();
    assert_eq!(focused_title(&a), "On now 1");
    skip_clock(&mut a, 2000);
    assert_eq!(focused_title(&a), "Later 1");
    key(&mut a, KeyName::Enter);
    assert!(a.live_view().unwrap().panel.is_none());
    assert_eq!(a.playing.as_ref().map(|i| i.id.as_str()), Some("channel-1"));
}

#[test]
fn a_cell_the_user_moved_to_in_time_stays_past_when_the_clock_moves() {
    let mut a = app_with(4);
    a.use_fake_player();
    key(&mut a, KeyName::Left);
    assert_eq!(focused_title(&a), "Earlier 1");
    skip_clock(&mut a, 2000);
    assert_eq!(focused_title(&a), "Earlier 1");
    key(&mut a, KeyName::Enter);
    assert!(a.playing.is_none());
    assert_eq!(a.toast_text(), Some(PAST_REASON));
}

#[test]
fn back_after_a_zap_in_the_player_focuses_the_channel_now_playing() {
    let mut a = app_with(8);
    a.use_fake_player();
    key(&mut a, KeyName::Down);
    key(&mut a, KeyName::Enter);
    a.playing = Some(MediaId::new("demo", "channel-6"));
    a.settle(0.2);
    key(&mut a, KeyName::Escape);
    key(&mut a, KeyName::Escape);
    a.settle(0.3);
    assert_eq!(a.screen_name(), "live");
    let v = a.live_view().unwrap();
    assert_eq!(v.model.focused_channel().unwrap().number, 6);
    assert_eq!(focused_title(&a), "On now 6");
}

#[test]
fn selecting_a_past_cell_of_the_playing_channel_moves_to_its_on_now_cell() {
    let mut a = app_with(4);
    a.use_fake_player();
    play_and_come_back(&mut a, 0);
    key(&mut a, KeyName::Left);
    assert_eq!(focused_title(&a), "Earlier 1");
    key(&mut a, KeyName::Enter);
    assert_eq!(a.toast_text(), Some(PAST_REASON));
    assert_eq!(focused_title(&a), "On now 1");
}

fn shot(a: &mut App, st: &mut Stage, w: f32, h: f32, name: &str) {
    for _ in 0..8 {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    let boxes = st.r.measured_text_boxes(&p);
    let bad = violations(&boxes, w, h, 0.0);
    assert!(bad.is_empty(), "{name} {w}x{h}: {bad:?}");
    if let Ok(dir) = std::env::var("TVBENCH_SHOTS") {
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn the_grid_right_after_back_from_a_long_play_fits_at_three_sizes() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (390.0, 844.0)] {
        let mut a = app_with(30);
        a.use_fake_player();
        key(&mut a, KeyName::Down);
        play_and_come_back(&mut a, 2000);
        shot(&mut a, &mut st, w, h, "live_after_back");
    }
}

#[test]
fn the_panel_the_no_guide_yet_rows_and_the_grid_fit_at_four_sizes() {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
    ] {
        let mut chans = channels(30);
        chans[1].events.clear();
        chans[1].guide_loaded = false;
        let mut a = App::new();
        a.wait_loaded();
        a.open_live_with_model(EpgModel::new(chans, now(), 3 * 3600));
        a.settle(0.3);
        shot(&mut a, &mut st, w, h, "live_play_grid");
        if w > 1000.0 {
            key(&mut a, KeyName::Right);
            key(&mut a, KeyName::Enter);
            assert!(a.live_view().unwrap().panel.is_some());
            shot(&mut a, &mut st, w, h, "live_play_panel");
        } else {
            key(&mut a, KeyName::Down);
            shot(&mut a, &mut st, w, h, "live_play_phone_list");
        }
    }
}
