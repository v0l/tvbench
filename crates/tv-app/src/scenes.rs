use glass_bench_core::input::{Event, KeyName, Mods, Point};
use tv_core::media::MediaId;
use tv_core::provider::Ctx;

use crate::app::App;

pub const SIZES: [(f32, f32); 8] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
];

pub const LONG_MOVIE: &str = "The Extraordinarily Long and Winding Chronicle";
pub const NO_SPACES: &str = "Supercalifragilisticexpialidocious";
pub const CJK_MOVIE: &str = "千と千尋";
pub const ACCENT_MOVIE: &str = "Amélie à Zürich";
pub const ARABIC_MOVIE: &str = "الرجل الذي";
pub const HEBREW_MOVIE: &str = "הסיפור הארוך";
pub const THAI_MOVIE: &str = "ต้มยำกุ้ง";
pub const HINDI_MOVIE: &str = "दंगल और";
pub const KOREAN_MOVIE: &str = "기생충과";
pub const BARE_MOVIE: &str = "No artwork, no year";
pub const MANY_SEASONS: &str = "Thirty Seasons of Harbour Lights";
pub const LONG_SEARCH: &str =
    "the extraordinarily long and winding chronicle of a lighthouse keeper's daughter";

#[derive(Clone, Debug)]
pub enum Step {
    Home(usize),
    HomeNoNetwork,
    Tab(usize),
    Search(&'static str),
    Details(&'static str),
    Child {
        parent: &'static str,
        index: usize,
        grandchild: Option<usize>,
    },
    Player(PlayerState),
    SettingsSubtitles,
    SettingsUpdates,
    SourcesAdd,
    SourcesForm(&'static str),
    SourcesKeyboard(&'static str, &'static str),
    SourcesFolder,
    SourcesTested(&'static str),
    SourcesScan,
    KeyHintsHome,
    KeyHintsSearch(&'static str),
    HoverCard {
        row: usize,
        col: usize,
    },
    ScrollIndicator(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerState {
    BarHidden,
    Bar,
    BarMovie,
    Seek,
    Scrub,
    ScrubThumb,
    Chapters,
    Audio,
    Subtitles,
    Quality,
    Speed,
    Picture,
    Info,
    PlaybackInfo,
    Paused,
    SkipIntro,
    NextEpisode,
    Buffering,
    Stalled,
    Subtitle,
    SubtitleCjk,
    SubtitleArabic,
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub name: &'static str,
    pub step: Step,
    pub region_clipped: bool,
}

pub fn scenes() -> Vec<Scene> {
    let s = |name, step, region_clipped| Scene {
        name,
        step,
        region_clipped,
    };
    let all = vec![
        s("home", Step::Home(0), true),
        s("home_no_network", Step::HomeNoNetwork, true),
        s("home_row2", Step::Home(1), true),
        s("home_row4", Step::Home(3), true),
        s("home_apps", Step::Home(30), true),
        s("movies", Step::Tab(2), false),
        s("shows", Step::Tab(3), false),
        s("library", Step::Tab(4), false),
        s("live", Step::Tab(5), false),
        s("settings", Step::Tab(6), false),
        s("settings_subtitles", Step::SettingsSubtitles, false),
        s("settings_updates", Step::SettingsUpdates, false),
        s("sources_add", Step::SourcesAdd, false),
        s(
            "sources_form_jellyfin",
            Step::SourcesForm("jellyfin"),
            false,
        ),
        s("sources_form_emby", Step::SourcesForm("emby"), false),
        s(
            "sources_form_folder",
            Step::SourcesForm("local_folder"),
            false,
        ),
        s("sources_form_radio", Step::SourcesForm("radio"), false),
        s("sources_form_dlna", Step::SourcesForm("dlna"), false),
        s("sources_form_remote", Step::SourcesForm("remote"), false),
        s("sources_form_iptv", Step::SourcesForm("iptv"), false),
        s("sources_form_nostr", Step::SourcesForm("nostr_live"), false),
        s(
            "sources_form_tuner",
            Step::SourcesForm("tuner_satellite"),
            false,
        ),
        s(
            "sources_form_hdhomerun",
            Step::SourcesForm("tuner_hdhomerun"),
            false,
        ),
        s("sources_scan", Step::SourcesScan, false),
        s(
            "sources_keyboard",
            Step::SourcesKeyboard("jellyfin", "url"),
            false,
        ),
        s("sources_folder_picker", Step::SourcesFolder, false),
        s(
            "sources_test_failed",
            Step::SourcesTested("jellyfin"),
            false,
        ),
        s("search_empty", Step::Search(""), false),
        s("search_results", Step::Search("the"), false),
        s("search_long_query", Step::Search(LONG_SEARCH), false),
        s("hints_home", Step::KeyHintsHome, true),
        s("hints_search_cjk", Step::KeyHintsSearch(CJK_MOVIE), false),
        s("hover_card", Step::HoverCard { row: 2, col: 0 }, true),
        s("scroll_indicator_library", Step::ScrollIndicator(4), false),
        s("scroll_indicator_home", Step::ScrollIndicator(1), true),
        s("details_long_movie", Step::Details(LONG_MOVIE), false),
        s("details_no_spaces", Step::Details(NO_SPACES), false),
        s("details_cjk", Step::Details(CJK_MOVIE), false),
        s("details_accent", Step::Details(ACCENT_MOVIE), false),
        s("details_arabic", Step::Details(ARABIC_MOVIE), false),
        s("details_hebrew", Step::Details(HEBREW_MOVIE), false),
        s("details_thai", Step::Details(THAI_MOVIE), false),
        s("details_hindi", Step::Details(HINDI_MOVIE), false),
        s("details_korean", Step::Details(KOREAN_MOVIE), false),
        s("details_bare", Step::Details(BARE_MOVIE), false),
        s(
            "details_show_30_seasons",
            Step::Details(MANY_SEASONS),
            false,
        ),
        s(
            "details_season_100_episodes",
            Step::Child {
                parent: MANY_SEASONS,
                index: 0,
                grandchild: None,
            },
            false,
        ),
        s(
            "details_episode",
            Step::Child {
                parent: MANY_SEASONS,
                index: 0,
                grandchild: Some(0),
            },
            false,
        ),
    ];
    let mut all = all;
    for (name, state) in PLAYER_SCENES {
        all.push(s(name, Step::Player(*state), false));
    }
    all
}

pub const PLAYER_SCENES: &[(&str, PlayerState)] = &[
    ("player_bar_hidden", PlayerState::BarHidden),
    ("player_bar", PlayerState::Bar),
    ("player_bar_movie", PlayerState::BarMovie),
    ("player_seek", PlayerState::Seek),
    ("player_scrub", PlayerState::Scrub),
    ("player_scrub_thumb", PlayerState::ScrubThumb),
    ("player_chapters", PlayerState::Chapters),
    ("player_audio", PlayerState::Audio),
    ("player_subtitles", PlayerState::Subtitles),
    ("player_quality", PlayerState::Quality),
    ("player_speed", PlayerState::Speed),
    ("player_picture", PlayerState::Picture),
    ("player_info", PlayerState::Info),
    ("player_playback_info", PlayerState::PlaybackInfo),
    ("player_paused", PlayerState::Paused),
    ("player_skip_intro", PlayerState::SkipIntro),
    ("player_next_episode", PlayerState::NextEpisode),
    ("player_buffering", PlayerState::Buffering),
    ("player_stalled", PlayerState::Stalled),
    ("player_subtitle", PlayerState::Subtitle),
    ("player_subtitle_cjk", PlayerState::SubtitleCjk),
    ("player_subtitle_arabic", PlayerState::SubtitleArabic),
];

pub const ARABIC_TRACK: &str = "العربية، الدبلجة الكاملة للفيلم الطويل";
pub const CJK_TRACK: &str = "日本語 オリジナル音声 ステレオ 長い名前のテスト";
pub const LONG_TRACK: &str =
    "English, Director's Commentary with the Cast and Crew, Extended Edition Remaster";

pub fn awkward_tracks() -> Vec<lumina_video_core::player_api::Track> {
    use lumina_video_core::player_api::Track;
    let mut out = Vec::new();
    let names = [
        LONG_TRACK,
        CJK_TRACK,
        ARABIC_TRACK,
        "Deutsch",
        "Français",
        "Español, Latinoamérica",
        "Português",
        "Italiano",
        "Nederlands",
        "Svenska",
        "Norsk",
        "Dansk",
        "Suomi",
        "Polski",
        "Čeština",
    ];
    for (i, n) in names.iter().enumerate() {
        let mut t = Track::new(i as i64, "audio");
        t.lang = Some((*n).to_string());
        t.codec = Some("EAC3".into());
        t.channels = Some(if i % 2 == 0 { 6 } else { 2 });
        t.default = i == 0;
        t.selected = i == 0;
        out.push(t);
    }
    for (i, n) in names.iter().enumerate() {
        let mut t = Track::new(i as i64, "sub");
        t.lang = Some((*n).to_string());
        t.title = Some(LONG_TRACK.to_string());
        t.forced = i % 4 == 0;
        t.sdh = i % 3 == 0;
        out.push(t);
    }
    out
}

pub fn awkward_chapters(duration: f64) -> Vec<lumina_video_core::player_api::ChapterMark> {
    (0..30)
        .map(|i| lumina_video_core::player_api::ChapterMark {
            start_secs: duration * i as f64 / 30.0,
            title: Some(match i % 5 {
                0 => format!("Chapter {} {}", i + 1, LONG_TRACK),
                1 => CJK_TRACK.to_string(),
                2 => ARABIC_TRACK.to_string(),
                3 => "Short".to_string(),
                _ => format!(
                    "A chapter whose name has no end in sight {}",
                    "word ".repeat(12)
                ),
            }),
        })
        .collect()
}

pub fn awkward_variants() -> Vec<lumina_video_core::player_api::QualityVariant> {
    vec![]
}

pub fn enter_player(app: &mut App, state: PlayerState) -> Result<(), String> {
    use glass_bench_core::focus::Key;
    let episode = matches!(
        state,
        PlayerState::Bar | PlayerState::NextEpisode | PlayerState::Paused
    );
    let id = if episode {
        let p = find(app, MANY_SEASONS).ok_or("show not found")?;
        let season = child(app, &p, 1).ok_or("no season")?;
        child(app, &season, 0).ok_or("no episode")?
    } else {
        find(app, LONG_MOVIE).ok_or("movie not found")?
    };
    app.use_fake_player();
    app.start_playback_for_scene(id);
    app.wait_loaded();
    app.set_video_live(true);
    let duration = 44.0 * 60.0;
    app.fake_event(lumina_video_core::player_api::PlayerEvent::Duration(
        duration,
    ));
    app.fake_event(lumina_video_core::player_api::PlayerEvent::Position(120.0));
    app.fake_event(lumina_video_core::player_api::PlayerEvent::Tracks(
        awkward_tracks(),
    ));
    app.fake_event(lumina_video_core::player_api::PlayerEvent::Chapters(
        awkward_chapters(duration),
    ));
    app.settle(0.2);
    let go = |app: &mut App, keys: &[Key]| app.player_keys(keys);
    let chip = |app: &mut App, n: usize| {
        go(app, &[Key::Up]);
        for _ in 0..n {
            go(app, &[Key::Right]);
        }
    };
    let chips_to = |app: &App, target: crate::overlay::Chip| -> usize {
        let s = app.playback.session.as_ref();
        let chips = s.map(crate::controls::chips_for).unwrap_or_default();
        let at = chips.iter().position(|c| *c == target).unwrap_or(0);
        let start = chips
            .iter()
            .position(|c| *c == crate::overlay::Chip::PlayPause)
            .unwrap_or(0);
        (at + chips.len() - start) % chips.len().max(1)
    };
    match state {
        PlayerState::BarHidden => {}
        PlayerState::Bar | PlayerState::BarMovie => go(app, &[Key::Up]),
        PlayerState::Seek => go(app, &[Key::Up, Key::Up]),
        PlayerState::Scrub => {
            app.playback_clear_trickplay();
            go(app, &[Key::Right, Key::Right, Key::Right, Key::Right]);
        }
        PlayerState::ScrubThumb => {
            go(app, &[Key::Right, Key::Right, Key::Right, Key::Right]);
            for _ in 0..20 {
                app.settle(0.05);
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
        PlayerState::Chapters => {
            let n = chips_to(app, crate::overlay::Chip::Info);
            chip(app, n);
            go(app, &[Key::Select, Key::Down, Key::Down]);
        }
        PlayerState::Audio => {
            let n = chips_to(app, crate::overlay::Chip::Audio);
            chip(app, n);
            go(app, &[Key::Select, Key::Down]);
        }
        PlayerState::Subtitles => {
            let n = chips_to(app, crate::overlay::Chip::Subtitles);
            chip(app, n);
            go(app, &[Key::Select, Key::Down, Key::Down]);
        }
        PlayerState::Quality => {
            let n = chips_to(app, crate::overlay::Chip::Quality);
            chip(app, n);
            go(app, &[Key::Select, Key::Down]);
        }
        PlayerState::Speed => {
            let n = chips_to(app, crate::overlay::Chip::Speed);
            chip(app, n);
            go(app, &[Key::Select, Key::Down]);
        }
        PlayerState::Picture => {
            let n = chips_to(app, crate::overlay::Chip::Aspect);
            chip(app, n);
            go(app, &[Key::Select]);
        }
        PlayerState::Info => {
            app.playback_clear_chapters();
            let n = chips_to(app, crate::overlay::Chip::Info);
            chip(app, n);
            go(app, &[Key::Select]);
        }
        PlayerState::PlaybackInfo => {
            app.scene_playback_info();
            go(app, &[Key::Up]);
            let n = chips_to(app, crate::overlay::Chip::Info);
            for _ in 0..n {
                go(app, &[Key::Right]);
            }
            go(app, &[Key::Select, Key::Up, Key::Right, Key::Down]);
            app.scene_playback_info();
            app.settle(0.2);
        }
        PlayerState::Paused => {
            app.fake_event(lumina_video_core::player_api::PlayerEvent::Paused(true));
            app.settle(6.0);
        }
        PlayerState::SkipIntro => {
            app.playback_set_segments(vec![tv_core::playback::Segment {
                kind: tv_core::playback::SegmentKind::Intro,
                start_secs: 60.0,
                end_secs: 150.0,
            }]);
            go(app, &[Key::Up]);
        }
        PlayerState::NextEpisode => {
            app.fake_event(lumina_video_core::player_api::PlayerEvent::Position(duration - 12.0));
            app.settle(1.0);
        }
        PlayerState::Buffering => {
            app.fake_event(lumina_video_core::player_api::PlayerEvent::Buffering(37));
            go(app, &[Key::Up]);
        }
        PlayerState::Stalled => {
            app.fake_event(lumina_video_core::player_api::PlayerEvent::Buffering(12));
            app.settle(0.1);
            app.playback_force_stall();
        }
        PlayerState::SubtitleCjk => app.set_scene_subtitle(
            "夜明けの港で、灯台守の娘は失われたオーケストラを探していた。長い旅の途中、嵐が来た。",
        ),
        PlayerState::SubtitleArabic => app.set_scene_subtitle(
            "في الميناء عند الفجر، كانت ابنة حارس المنارة تبحث عن الأوركسترا المفقودة طوال الرحلة الطويلة.",
        ),
        PlayerState::Subtitle => {
            app.set_scene_subtitle(
                "Wait. Where did the lamp go? It was burning a minute ago and now the whole tower is dark, and nobody has come down the stairs since the boat left.",
            );
        }
    }
    app.settle(0.6);
    Ok(())
}

pub fn find(app: &App, title: &str) -> Option<MediaId> {
    let ctx = Ctx::default();
    let hits = pollster::block_on(app.env.data.registry.search(&ctx, title, 40));
    hits.into_iter()
        .find(|h| h.item.title.starts_with(title))
        .map(|h| h.item.id)
}

pub fn child(app: &App, parent: &MediaId, index: usize) -> Option<MediaId> {
    let d = app
        .env
        .data
        .details_blocking(&Ctx::default(), parent)
        .ok()?;
    d.children.get(index).map(|c| c.id.clone())
}

pub fn enter(app: &mut App, scene: &Scene) -> Result<(), String> {
    match &scene.step {
        Step::Home(downs) => {
            app.open_tab(1);
            app.wait_loaded();
            for _ in 0..*downs {
                app.press(glass_bench_core::focus::Key::Down);
                app.settle(0.3);
            }
        }
        Step::Tab(i) => {
            app.open_tab(*i);
        }
        Step::HomeNoNetwork => {
            app.open_tab(1);
            app.wait_loaded();
            app.set_network_probe(Box::new(tv_core::network::SharedProbe::new(
                tv_core::network::NetworkState::unplugged(),
            )));
            app.settle(2.0);
        }
        Step::KeyHintsHome => {
            app.open_tab(1);
            app.wait_loaded();
            app.input(Event::Key {
                key: KeyName::Down,
                down: true,
                mods: Mods::default(),
                repeat: false,
            });
            app.input(Event::Key {
                key: KeyName::Down,
                down: false,
                mods: Mods::default(),
                repeat: false,
            });
            app.hold_input_overlays();
        }
        Step::KeyHintsSearch(q) => {
            app.open_tab(0);
            app.input(Event::Text(q.to_string()));
            app.input(Event::Text(LONG_SEARCH.to_string()));
            app.hold_input_overlays();
        }
        Step::HoverCard { row, col } => {
            app.open_tab(1);
            app.wait_loaded();
            app.settle(0.5);
            for _ in 0..*row - 1 {
                app.press(glass_bench_core::focus::Key::Down);
            }
            for _ in 0..*col {
                app.press(glass_bench_core::focus::Key::Right);
            }
            app.input(Event::PointerMoved(Point { x: 5.0, y: 5.0 }));
        }
        Step::ScrollIndicator(tab) => {
            app.open_tab(*tab);
            app.wait_loaded();
            app.settle(0.5);
            app.input(Event::PointerMoved(Point { x: 600.0, y: 500.0 }));
            app.input(Event::Wheel {
                dx: 0.0,
                dy: -0.04,
                lines: true,
                mods: Mods::default(),
            });
            app.hold_input_overlays();
        }
        Step::Search(q) => {
            app.open_tab(0);
            if !q.is_empty() {
                app.type_text(q);
            }
        }
        Step::Details(t) => {
            let id = find(app, t).ok_or_else(|| format!("{t} not found"))?;
            app.open_tab(1);
            app.open_details(&id);
        }
        Step::Child {
            parent,
            index,
            grandchild,
        } => {
            let p = find(app, parent).ok_or_else(|| format!("{parent} not found"))?;
            let mut id = child(app, &p, *index).ok_or("no child")?;
            if let Some(g) = grandchild {
                id = child(app, &id, *g).ok_or("no grandchild")?;
            }
            app.open_tab(1);
            app.open_details(&id);
        }
        Step::Player(state) => return enter_player(app, *state),
        Step::SettingsUpdates => {
            app.env.updates = crate::updates::UpdateCheck::new(Some(
                "https://updates.example.org/tvbench/latest.json".into(),
            ));
            app.env.updates.status = crate::updates::Status::Failed(
                "Connection refused by the update address and a very long reason follows".into(),
            );
            app.open_tab(crate::nav::Destination::Settings.index());
            app.settle(0.4);
            #[cfg(feature = "os")]
            app.go_to_settings_row(crate::view_settings::Pref::OsInstall);
            app.go_to_settings_row(crate::view_settings::Pref::Updates);
        }
        Step::SourcesAdd => {
            app.open_tab(crate::nav::Destination::Settings.index());
            app.settle(0.3);
            app.press(glass_bench_core::focus::Key::Down);
            app.press(glass_bench_core::focus::Key::Select);
            app.settle(0.4);
        }
        Step::SourcesForm(kind) => open_source_form(app, kind),
        Step::SourcesScan => {
            let dir =
                std::env::temp_dir().join(format!("tvb-scene-addscan-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
            tv_providers::tuner::book::set_dir(Some(dir.join("books")));
            app.book = tv_core::sources::Book::on_disk(
                dir,
                std::sync::Arc::new(tv_core::registry::MemoryCredentials::default()),
            );
            open_source_form(app, "tuner_satellite");
            if let Some(ed) = app.sources_editor_mut() {
                let at = ed
                    .rows()
                    .iter()
                    .position(|r| r.row == tv_core::sources::editor::Row::Action("scan"))
                    .unwrap_or(0);
                ed.handle(tv_core::sources::editor::Event::Highlight(at));
            }
            app.press(glass_bench_core::focus::Key::Select);
            app.settle(0.4);
            if !app.panel_open() {
                return Err("the scan screen did not open from the Add form".into());
            }
        }
        Step::SourcesKeyboard(kind, field) => {
            open_source_form(app, kind);
            if let Some(ed) = app.sources_editor_mut() {
                let at = ed
                    .rows()
                    .iter()
                    .position(|r| r.row == tv_core::sources::editor::Row::Field(field))
                    .unwrap_or(0);
                ed.handle(tv_core::sources::editor::Event::Highlight(at));
            }
            app.press(glass_bench_core::focus::Key::Select);
            app.type_text("192.168.1.20");
            app.settle(0.4);
        }
        Step::SourcesFolder => {
            open_source_form(app, "local_folder");
            if let Some(ed) = app.sources_editor_mut() {
                let at = ed
                    .rows()
                    .iter()
                    .position(|r| r.row == tv_core::sources::editor::Row::Field("path"))
                    .unwrap_or(0);
                ed.handle(tv_core::sources::editor::Event::Highlight(at));
            }
            app.press(glass_bench_core::focus::Key::Select);
            app.settle(0.4);
        }
        Step::SourcesTested(kind) => {
            open_source_form(app, kind);
            if let Some(ed) = app.sources_editor_mut() {
                ed.values.insert("url".into(), "http://127.0.0.1:1".into());
            }
            app.press_test_in_sources();
            for _ in 0..200 {
                app.settle(0.05);
                std::thread::sleep(std::time::Duration::from_millis(5));
                let done = app.sources_editor().is_some_and(|e| {
                    !matches!(
                        e.test,
                        tv_core::sources::editor::TestState::Running
                            | tv_core::sources::editor::TestState::Idle
                    )
                });
                if done {
                    break;
                }
            }
        }
        Step::SettingsSubtitles => {
            app.open_tab(crate::nav::Destination::Settings.index());
            app.settle(0.4);
            app.go_to_settings_row(crate::view_settings::Pref::Subtitle(
                crate::subtitle_prefs::Row::Size,
            ));
        }
    }
    app.wait_loaded();
    Ok(())
}

pub type TextBox = (String, f32, f32, f32, f32);

fn open_source_form(app: &mut App, kind: &str) {
    let (kind, preset): (&str, &[(&str, &str)]) = match kind {
        "tuner_satellite" => (
            "tuner",
            &[("url", "http://127.0.0.1:1"), ("plan", "astra-28.2e")],
        ),
        "tuner_hdhomerun" => (
            "tuner",
            &[("backend", "hdhomerun"), ("url", "http://127.0.0.1:1")],
        ),
        k => (k, &[]),
    };
    app.open_tab(crate::nav::Destination::Settings.index());
    app.settle(0.3);
    app.press(glass_bench_core::focus::Key::Down);
    app.press(glass_bench_core::focus::Key::Select);
    app.settle(0.2);
    if let Some(ed) = app.sources_editor_mut() {
        let t = ed.types().iter().position(|t| t.kind == kind).unwrap_or(0);
        let at = ed
            .pick_items()
            .iter()
            .position(|i| *i == tv_core::sources::editor::PickItem::Type(t))
            .unwrap_or(0);
        ed.handle(tv_core::sources::editor::Event::Highlight(at));
    }
    app.press(glass_bench_core::focus::Key::Select);
    if let Some(ed) = app.sources_editor_mut() {
        for (k, v) in preset {
            ed.values.insert((*k).into(), (*v).into());
        }
    }
    app.settle(0.4);
}

fn overlaps(a: &TextBox, b: &TextBox) -> bool {
    let x = a.1 < b.1 + b.3 - 1.0 && b.1 < a.1 + a.3 - 1.0;
    let y = a.2 < b.2 + b.4 - 1.0 && b.2 < a.2 + a.4 - 1.0;
    x && y
}

pub fn chrome_bottom(boxes: &[TextBox]) -> f32 {
    boxes
        .iter()
        .filter(|b| crate::ui::TABS.contains(&b.0.as_str()) && b.2 < 200.0)
        .map(|b| b.2 + b.4)
        .fold(0.0, f32::max)
}

pub fn rows_from(scene: &Scene, boxes: &[TextBox], h: f32) -> f32 {
    if scene.name == "home_apps" {
        return 0.0;
    }
    if scene.region_clipped {
        return chrome_bottom(boxes);
    }
    boxes
        .iter()
        .filter(|b| matches!(b.0.as_str(), "Seasons" | "Episodes" | "Tracks" | "Contents"))
        .map(|b| b.2)
        .fold(h, f32::min)
}

pub fn rect_violations(
    boxes: &[TextBox],
    rects: &[glass_bench_core::geom::Rect],
    w: f32,
    h: f32,
    rows_from: f32,
) -> Vec<String> {
    let mut out = Vec::new();
    let live: Vec<&glass_bench_core::geom::Rect> = rects
        .iter()
        .filter(|r| r.y >= 0.0 && r.bottom() <= h && r.right() > 0.0 && r.x < w)
        .collect();
    for r in &live {
        if r.y < rows_from && (r.x < -1.0 || r.right() > w + 1.0) {
            out.push(format!(
                "button or panel at ({:.0},{:.0}) {:.0}x{:.0} leaves the window",
                r.x, r.y, r.w, r.h
            ));
        }
        for b in boxes {
            let tb = glass_bench_core::geom::Rect::new(b.1, b.2, b.3, b.4);
            let Some(i) = tb.intersect(r) else { continue };
            let covered = i.w * i.h;
            let own = tb.w * tb.h;
            let inside = covered >= own - 1.0;
            if !inside && i.w > 2.0 && i.h > 2.0 && covered > own * 0.02 {
                out.push(format!(
                    "button or panel at ({:.0},{:.0}) {:.0}x{:.0} covers part of {:?}",
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    short(&b.0)
                ));
            }
        }
    }
    for (i, a) in live.iter().enumerate() {
        for b in &live[i + 1..] {
            let Some(x) = a.intersect(b) else { continue };
            let inside = x.w * x.h >= (a.w * a.h).min(b.w * b.h) - 1.0;
            if !inside && x.w > 3.0 && x.h > 3.0 {
                out.push(format!(
                    "buttons or panels at ({:.0},{:.0}) and ({:.0},{:.0}) overlap",
                    a.x, a.y, b.x, b.y
                ));
            }
        }
    }
    out
}

pub fn violations(boxes: &[TextBox], w: f32, h: f32, rows_from: f32) -> Vec<String> {
    let mut out = Vec::new();
    for b in boxes {
        if b.1 < -1.0 || b.2 < -1.0 {
            out.push(format!("{:?} starts outside the window", short(&b.0)));
        }
        if b.2 < rows_from && b.1 + b.3 > w + 1.0 {
            out.push(format!(
                "{:?} runs past the right edge ({:.0} > {w})",
                short(&b.0),
                b.1 + b.3
            ));
        }
    }
    let shown: Vec<&TextBox> = boxes
        .iter()
        .filter(|b| b.1 + b.3 > 0.0 && b.1 < w && b.2 >= 0.0 && b.2 + b.4 <= h)
        .collect();
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[i + 1..] {
            if overlaps(a, b) {
                out.push(format!(
                    "{:?} at ({:.0},{:.0}) overlaps {:?} at ({:.0},{:.0})",
                    short(&a.0),
                    a.1,
                    a.2,
                    short(&b.0),
                    b.1,
                    b.2
                ));
            }
        }
    }
    out
}

fn short(s: &str) -> String {
    s.chars().take(32).collect()
}
