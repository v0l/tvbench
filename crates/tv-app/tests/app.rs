use tv_app::app::App;
use tv_app::view_details::POSTER;
use tv_core::focus::Key;

fn app() -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    a
}

fn loaded(a: &mut App) {
    a.wait_loaded();
    a.settle(0.3);
}

fn to_tabs(a: &mut App) {
    a.press(Key::Up);
    a.settle(0.3);
}

#[test]
fn rows_that_loaded_empty_are_dropped_from_home() {
    use tv_app::data::{HomeRow, RowState};
    use tv_app::view_home::HomeView;
    use tv_core::provider::RowRole;
    use tv_core::registry::MergedRow;
    let row = |key: &str, title: &str| HomeRow {
        merged: MergedRow {
            key: key.into(),
            title: title.into(),
            role: RowRole::Collection,
            sources: vec!["jf".into()],
        },
        state: RowState::Ready(Vec::new()),
    };
    let v = HomeView::build(
        vec![row("continue", "Continue watching"), row("next", "Next up")],
        Vec::new(),
        false,
    );
    assert!(v.rows.is_empty());
}

#[test]
fn select_on_a_card_opens_details_and_back_closes_it() {
    let mut a = app();
    a.press(Key::Down);
    a.press(Key::Down);
    assert_eq!(a.details_open(), 0);
    a.press(Key::Select);
    assert_eq!(a.details_open(), 1);
    loaded(&mut a);
    a.settle(1.0);
    a.press(Key::Back);
    a.settle(1.0);
    assert_eq!(a.details_open(), 0);
}

#[test]
fn poster_travels_from_the_card_to_the_details_slot_and_back() {
    let mut a = app();
    a.press(Key::Down);
    a.press(Key::Down);
    a.settle(0.6);
    a.press(Key::Select);
    let start = a.details_poster_rect().unwrap();
    let mut prev_x = start.x;
    let mut monotonic = true;
    for _ in 0..40 {
        a.step(1.0 / 60.0);
        let r = a.details_poster_rect().unwrap();
        if (r.x - prev_x) * (POSTER.x - start.x).signum() < -0.01 {
            monotonic = false;
        }
        prev_x = r.x;
    }
    assert!(monotonic);
    a.settle(1.0);
    let end = a.details_poster_rect().unwrap();
    assert_eq!(end, POSTER);
    assert_ne!(start, end);
    a.press(Key::Back);
    a.settle(1.0);
    assert!(a.details_poster_rect().is_none());
}

#[test]
fn reduced_motion_opens_details_instantly() {
    let mut a = app();
    a.env.settings.reduced = true;
    a.press(Key::Down);
    a.press(Key::Down);
    a.press(Key::Select);
    a.step(1.0 / 60.0);
    loaded(&mut a);
    assert_eq!(a.details_poster_rect().unwrap(), POSTER);
}

#[test]
fn tabs_reach_search_and_back_returns_home() {
    let mut a = app();
    to_tabs(&mut a);
    assert_eq!(a.screen_name(), "home");
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "home");
    a.press(Key::Left);
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "search");
    loaded(&mut a);
    a.press(Key::Back);
    assert_eq!(a.screen_name(), "home");
}

#[test]
fn search_finds_a_title_and_reports_no_match() {
    let mut a = app();
    to_tabs(&mut a);
    a.press(Key::Left);
    a.press(Key::Select);
    a.type_text("quiet");
    loaded(&mut a);
    assert_eq!(a.search_results(), vec!["Quiet Machines".to_string()]);
    a.type_text("zzz");
    loaded(&mut a);
    assert!(a.search_results().is_empty());
}

#[test]
fn settings_toggle_reduced_motion_and_quality() {
    let mut a = app();
    to_tabs(&mut a);
    for _ in 0..5 {
        a.press(Key::Right);
    }
    a.press(Key::Select);
    assert_eq!(a.screen_name(), "settings");
    a.go_to_settings_row(tv_app::view_settings::Pref::Quality);
    a.press(Key::Select);
    assert_eq!(a.env.settings.quality, Some(glass_bench_render::Quality::Low));
    a.go_to_settings_row(tv_app::view_settings::Pref::ReducedMotion);
    a.press(Key::Select);
    assert!(a.env.settings.reduced);
}

fn frames(a: &mut App, n: u32, ms: f32) {
    for _ in 0..n {
        a.step(ms.max(1000.0 / 60.0) / 1000.0);
        a.note_frame(ms);
    }
}

#[test]
fn quality_ladder_steps_down_when_frames_are_late_and_stays_when_pinned() {
    let mut a = app();
    frames(&mut a, 200, 8.0);
    assert_eq!(a.quality(), glass_bench_render::Quality::High);
    frames(&mut a, 30, 25.0);
    assert_eq!(a.quality(), glass_bench_render::Quality::Medium);
    assert_eq!(
        a.quality().msaa_samples(),
        glass_bench_render::Quality::High.msaa_samples()
    );
    let mut b = app();
    b.env.settings.quality = Some(glass_bench_render::Quality::High);
    frames(&mut b, 400, 80.0);
    assert_eq!(b.quality(), glass_bench_render::Quality::High);
}

#[test]
fn a_resize_or_screen_change_holds_the_ladder_and_good_frames_step_back_up() {
    let mut a = app();
    frames(&mut a, 200, 8.0);
    a.open_tab(tv_app::nav::Destination::Settings.index());
    frames(&mut a, 10, 80.0);
    assert_eq!(a.quality(), glass_bench_render::Quality::High);
    frames(&mut a, 25, 25.0);
    assert_eq!(a.quality(), glass_bench_render::Quality::Medium);
    frames(&mut a, 4000, 8.0);
    assert_eq!(a.quality(), glass_bench_render::Quality::High);
    assert_eq!(a.env.ladder.stepped_up, 1);
}

#[test]
fn moving_focus_springs_the_new_card_up_and_the_old_one_down() {
    let mut a = app();
    assert!(a.focus_amount(1, 0) > 0.99);
    assert!(a.focus_amount(2, 0) < 0.01);
    a.press(Key::Down);
    a.settle(0.05);
    let mid = a.focus_amount(2, 0);
    assert!(mid > 0.01 && mid < 0.99, "{mid}");
    a.settle(1.0);
    assert_eq!(a.focus_amount(2, 0), 1.0);
    assert_eq!(a.focus_amount(1, 0), 0.0);
    a.press(Key::Right);
    a.settle(1.0);
    assert_eq!(a.focus_amount(2, 0), 0.0);
    assert_eq!(a.focus_amount(2, 1), 1.0);
}

fn open_tab(a: &mut App, steps_right_of_home: usize) {
    to_tabs(a);
    for _ in 0..steps_right_of_home {
        a.press(Key::Right);
    }
    a.press(Key::Select);
}

#[test]
fn movies_shows_and_library_tabs_are_real_screens() {
    let mut a = app();
    for (steps, name) in [(1, "movies"), (2, "shows"), (3, "library")] {
        open_tab(&mut a, steps);
        assert_eq!(a.screen_name(), name);
        loaded(&mut a);
        a.settle(0.5);
        a.press(Key::Back);
        assert_eq!(a.screen_name(), "home");
        a.wait_loaded();
        a.settle(0.3);
    }
}

#[test]
fn shows_has_an_anime_filter_that_narrows_the_grid() {
    let mut a = app();
    open_tab(&mut a, 2);
    assert_eq!(a.screen_name(), "shows");
    loaded(&mut a);
    let all = a.library_titles();
    assert!(all.contains(&"Lighthouse Row".to_string()));
    assert!(all.contains(&"Cloud Cartographers".to_string()));
    assert!(!all.contains(&"Evening Orchestra".to_string()));
    a.press(Key::Down);
    a.press(Key::Up);
    a.press(Key::Right);
    a.press(Key::Right);
    a.press(Key::Select);
    assert_eq!(a.library_titles(), vec!["Cloud Cartographers".to_string()]);
    a.press(Key::Left);
    a.press(Key::Select);
    assert_eq!(a.library_titles(), vec!["Lighthouse Row".to_string()]);
}

#[test]
fn library_card_opens_details_with_the_shared_transition() {
    let mut a = app();
    open_tab(&mut a, 1);
    assert_eq!(a.screen_name(), "movies");
    loaded(&mut a);
    a.press(Key::Down);
    a.press(Key::Select);
    assert_eq!(a.details_open(), 1);
    loaded(&mut a);
    a.settle(1.0);
    a.press(Key::Back);
    a.settle(1.0);
    assert_eq!(a.details_open(), 0);
    assert_eq!(a.screen_name(), "movies");
}

#[test]
fn play_starts_the_player_at_the_resume_point_and_back_stops_it() {
    use tv_app::playback::Phase;
    use tv_app::player::PlayerEvent;
    let mut a = app();
    a.use_fake_player();
    a.press(Key::Select);
    assert!(a.playing.is_some());
    assert_eq!(a.playback_phase(), Some(Phase::Starting));
    loaded(&mut a);
    a.fake_event(PlayerEvent::Duration(7080.0));
    a.fake_event(PlayerEvent::Position(2460.0));
    a.step(1.0 / 60.0);
    assert_eq!(a.playback_phase(), Some(Phase::Playing));
    assert_eq!(a.playback_position(), Some(2460.0));
    a.fake_event(PlayerEvent::Paused(true));
    a.step(1.0 / 60.0);
    assert_eq!(a.playback_phase(), Some(Phase::Paused));
    a.press(Key::Back);
    assert!(a.playback_phase().is_none());
    assert!(a.playing.is_none());
}

#[test]
fn a_live_channel_plays_without_a_scrub_bar_and_ignores_seek() {
    use tv_app::player::PlayerEvent;
    let mut a = app();
    a.use_fake_player();
    to_tabs(&mut a);
    a.press(Key::Left);
    a.press(Key::Select);
    a.type_text("harbour weather");
    loaded(&mut a);
    assert_eq!(a.search_results(), vec!["Harbour Weather".to_string()]);
    for _ in 0..5 {
        a.press(Key::Down);
    }
    a.settle(0.3);
    a.press(Key::Select);
    loaded(&mut a);
    a.settle(1.0);
    a.press(Key::Select);
    loaded(&mut a);
    a.settle(1.0);
    assert!(a.playback.is_active(), "details did not reach playback");
    assert!(a.playback_is_live());
    let fake = a.playback.fake.clone().unwrap();
    a.fake_event(PlayerEvent::Position(90.0));
    a.step(1.0 / 60.0);
    let started = fake.lock().unwrap().started.clone();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].1, 0);
    a.press(Key::Right);
    a.step(1.0 / 60.0);
    assert!(
        !fake
            .lock()
            .unwrap()
            .actions
            .iter()
            .any(|x| x.contains("seek"))
    );
    a.press(Key::Back);
    a.press(Key::Back);
    assert!(a.playback_phase().is_none());
}

#[test]
fn the_home_screen_offers_a_live_tv_row() {
    let a = app();
    let titles = a.home_row_titles();
    assert!(
        titles.iter().any(|t| t == "Live TV"),
        "{titles:?} has no Live TV row"
    );
}

#[test]
fn a_channel_opens_details_that_load_its_guide_and_play_from_there() {
    let mut a = app();
    a.use_fake_player();
    to_tabs(&mut a);
    a.press(Key::Left);
    a.press(Key::Select);
    a.type_text("coastal nature");
    loaded(&mut a);
    assert_eq!(a.search_results(), vec!["Coastal Nature".to_string()]);
    for _ in 0..5 {
        a.press(Key::Down);
    }
    a.settle(0.3);
    a.press(Key::Select);
    assert_eq!(a.details_open(), 1);
    loaded(&mut a);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !a.details_have_guide() && std::time::Instant::now() < deadline {
        a.settle(0.1);
    }
    assert!(
        a.details_have_guide(),
        "channel details did not load a guide"
    );
    a.press(Key::Select);
    loaded(&mut a);
    assert!(a.playback.is_active());
    assert!(a.playback_is_live());
    a.press(Key::Back);
    assert!(a.playback_phase().is_none());
}

#[test]
fn a_player_that_cannot_start_is_reported_without_a_stuck_screen() {
    let mut a = app();
    a.playback = tv_app::playback::Playback::new(Box::new({
        struct Broken;
        impl tv_app::player::Player for Broken {
            fn start(&mut self, _: &str, _: u32) -> Result<(), String> {
                Err("mpv is not installed".into())
            }
            fn toggle_pause(&mut self) {}
            fn seek(&mut self, _: f64) {}
            fn set_audio(&mut self, _: i64) {}
            fn set_subtitle(&mut self, _: Option<i64>) {}
            fn stop(&mut self) {}
            fn poll(&mut self) -> Vec<tv_app::player::PlayerEvent> {
                Vec::new()
            }
            fn is_running(&self) -> bool {
                false
            }
        }
        Broken
    }));
    a.press(Key::Select);
    loaded(&mut a);
    assert!(a.playback_phase().is_none());
    a.press(Key::Right);
    assert_eq!(a.screen_name(), "home");
}

#[test]
fn a_slow_source_never_blocks_a_frame() {
    use std::time::{Duration, Instant};
    use tv_core::demo::Demo;
    use tv_core::registry::BuildContext;
    const SOURCE_WAIT_MS: f32 = 800.0;

    struct Slow(Demo);
    #[async_trait::async_trait]
    impl tv_core::provider::Provider for Slow {
        fn id(&self) -> &str {
            self.0.id()
        }
        fn display_name(&self) -> &str {
            self.0.display_name()
        }
        fn capabilities(&self) -> Vec<tv_core::provider::Capability> {
            self.0.capabilities()
        }
        async fn health(
            &self,
            ctx: &tv_core::provider::Ctx,
        ) -> tv_core::provider::ProviderResult<tv_core::provider::Health> {
            self.0.health(ctx).await
        }
        fn browse(&self) -> Option<&dyn tv_core::provider::Browse> {
            Some(self)
        }
        fn details(&self) -> Option<&dyn tv_core::provider::DetailsCap> {
            Some(self)
        }
    }
    #[async_trait::async_trait]
    impl tv_core::provider::Browse for Slow {
        async fn sections(
            &self,
            ctx: &tv_core::provider::Ctx,
        ) -> tv_core::provider::ProviderResult<Vec<tv_core::provider::Section>> {
            tv_core::provider::Provider::browse(&self.0)
                .unwrap()
                .sections(ctx)
                .await
        }
        async fn section_items(
            &self,
            ctx: &tv_core::provider::Ctx,
            s: &str,
            p: tv_core::provider::PageRequest,
        ) -> tv_core::provider::ProviderResult<tv_core::provider::Page<tv_core::media::MediaItem>>
        {
            tv_core::provider::Provider::browse(&self.0)
                .unwrap()
                .section_items(ctx, s, p)
                .await
        }
        async fn home_rows(
            &self,
            ctx: &tv_core::provider::Ctx,
        ) -> tv_core::provider::ProviderResult<Vec<tv_core::provider::HomeRow>> {
            std::thread::sleep(Duration::from_millis(600));
            tv_core::provider::Provider::browse(&self.0)
                .unwrap()
                .home_rows(ctx)
                .await
        }
        async fn row_items(
            &self,
            ctx: &tv_core::provider::Ctx,
            r: &str,
            p: tv_core::provider::PageRequest,
        ) -> tv_core::provider::ProviderResult<tv_core::provider::Page<tv_core::media::MediaItem>>
        {
            std::thread::sleep(Duration::from_millis(SOURCE_WAIT_MS as u64));
            tv_core::provider::Provider::browse(&self.0)
                .unwrap()
                .row_items(ctx, r, p)
                .await
        }
    }
    #[async_trait::async_trait]
    impl tv_core::provider::DetailsCap for Slow {
        async fn details(
            &self,
            ctx: &tv_core::provider::Ctx,
            id: &tv_core::media::MediaId,
        ) -> tv_core::provider::ProviderResult<tv_core::provider::Details> {
            std::thread::sleep(Duration::from_millis(SOURCE_WAIT_MS as u64));
            tv_core::provider::Provider::details(&self.0)
                .unwrap()
                .details(ctx, id)
                .await
        }
    }

    let mut r = tv_app::data::base_registry();
    r.register_type(
        tv_core::sources::built_in_spec("slow", "Slow"),
        std::sync::Arc::new(|c: &BuildContext<'_>| {
            Ok(std::sync::Arc::new(Slow(Demo::with_id(&c.entry.id)))
                as std::sync::Arc<dyn tv_core::provider::Provider>)
        }),
    );
    let cfg = tv_core::registry::Config::parse("[[provider]]\nid='s'\ntype='slow'\nname='Slow'\n")
        .unwrap();
    r.build(&cfg, &tv_core::registry::MemoryCredentials::default());
    let mut a = App::with_data(tv_app::data::Data::new(r));

    let mut worst = 0.0f32;
    let mut frames = 0;
    let started = Instant::now();
    while a.home_is_loading() && started.elapsed() < Duration::from_secs(20) {
        let t = Instant::now();
        a.step(1.0 / 60.0);
        worst = worst.max(t.elapsed().as_secs_f32() * 1000.0);
        frames += 1;
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(!a.home_is_loading(), "home finished loading");
    assert!(
        frames > 2,
        "the UI kept stepping while the source was slow: {frames}"
    );
    assert!(worst < SOURCE_WAIT_MS / 2.0, "a step took {worst} ms while loading");

    a.press(Key::Down);
    a.press(Key::Down);
    let t = Instant::now();
    a.press(Key::Select);
    assert!(
        t.elapsed() < Duration::from_millis(SOURCE_WAIT_MS as u64 / 2),
        "opening details did not wait for the source"
    );
    assert_eq!(a.details_open(), 1);
    let mut worst = 0.0f32;
    let started = Instant::now();
    while a.is_busy() && started.elapsed() < Duration::from_secs(10) {
        let t = Instant::now();
        a.step(1.0 / 60.0);
        worst = worst.max(t.elapsed().as_secs_f32() * 1000.0);
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(worst < SOURCE_WAIT_MS / 2.0, "a step took {worst} ms while details loaded");
    assert!(!a.is_busy());
}
