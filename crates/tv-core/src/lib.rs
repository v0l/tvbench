pub use glass_bench_core::{focus, geom, idle, input, motion, text_field};

pub mod about;
pub mod apps;
pub mod audio;
pub use lumina_video_core::audio_desc;
pub mod badges;
#[cfg(feature = "os")]
pub mod cec;
#[cfg(feature = "os")]
pub mod cec_monitor;
pub mod channel_logo;
pub mod colour;
pub use lumina_video_core::deinterlace::policy as deinterlace;
pub mod demo;
pub mod dovi;
pub mod epg;
pub mod hdr;
pub mod media;
pub mod media_policy;
pub mod metadata;
#[cfg(feature = "os")]
pub mod netctl;
#[cfg(feature = "os")]
pub mod netengine;
#[cfg(feature = "os")]
pub mod netfake;
#[cfg(feature = "os")]
pub mod nethelper;
#[cfg(feature = "os")]
pub mod netstatus;
#[cfg(feature = "os")]
pub mod netsys;
pub mod network;
pub mod outlook;
pub mod playback;
pub mod power;
#[cfg(feature = "os")]
pub mod power_request;
pub mod provider;
pub mod provider_tests;
pub mod redact;
pub mod refresh;
pub mod registry;
pub mod remote;
pub mod retry;
pub use lumina_video_core::stream_scan as scan;
pub mod scroll;
pub mod setup;
pub mod sources;
pub mod store;
pub mod text_match;

#[cfg(test)]
#[cfg(feature = "os")]
mod cec_monitor_tests;
#[cfg(test)]
#[cfg(feature = "os")]
mod cec_tests;
#[cfg(test)]
mod remote_tests;
#[cfg(test)]
mod text_match_tests;

pub const APP_NAME: &str = "tvbench";

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::demo::*;
    use super::media::*;
    use super::provider::*;
    use super::provider_tests::*;
    use super::registry::*;

    pub fn demo_fixture(p: &str) -> Fixture {
        Fixture {
            search_query: "orchestra".into(),
            search_hit_title: "Evening Orchestra".into(),
            details: vec![
                (MediaId::new(p, "movie-1"), MediaKind::Movie, false),
                (MediaId::new(p, "show-1"), MediaKind::Show, true),
                (MediaId::new(p, "show-1-s1"), MediaKind::Season, true),
                (MediaId::new(p, "anime-1"), MediaKind::Anime, true),
                (MediaId::new(p, "album-1"), MediaKind::Album, true),
            ],
            playable: MediaId::new(p, "movie-2"),
            unplayable: Some(MediaId::new(p, "show-1")),
            missing: MediaId::new(p, "nope"),
            expect_kinds: vec![
                MediaKind::Movie,
                MediaKind::Show,
                MediaKind::Anime,
                MediaKind::Album,
            ],
            live_channel: Some(MediaId::new(p, "channel-1")),
        }
    }

    #[test]
    fn demo_passes_conformance() {
        run_blocking(&Demo::new(), &demo_fixture("demo"));
    }

    #[test]
    fn renamed_demo_passes_conformance() {
        run_blocking(&Demo::with_id("demo2"), &demo_fixture("demo2"));
    }

    #[test]
    fn anime_has_absolute_and_season_numbering() {
        let d = Demo::new();
        let p: &dyn Provider = &d;
        let got = pollster::block_on(
            p.details()
                .unwrap()
                .details(&Ctx::default(), &MediaId::new("demo", "anime-1")),
        )
        .unwrap();
        assert_eq!(got.children.len(), 24);
        let e14 = got
            .children
            .iter()
            .find(|c| c.absolute_number == Some(14))
            .unwrap();
        assert_eq!(e14.season_number, Some(2));
        assert_eq!(e14.episode_number, Some(2));
        assert!(got.item.audio.contains(&AudioLang::Dub));
    }

    #[test]
    fn config_rejects_inline_secrets_and_duplicates() {
        let bad = "[[provider]]\nid='a'\ntype='jellyfin'\npassword='x'\n";
        assert!(matches!(
            Config::parse(bad),
            Err(ConfigError::InlineSecret(_))
        ));
        let dup = "[[provider]]\nid='a'\ntype='demo'\n[[provider]]\nid='a'\ntype='demo'\n";
        assert_eq!(
            Config::parse(dup),
            Err(ConfigError::DuplicateId("a".into()))
        );
    }

    #[test]
    fn demo_lists_channels_and_a_guide_that_follows_the_channel() {
        let d = Demo::new();
        let p: &dyn Provider = &d;
        let live = p.live().unwrap();
        let channels = pollster::block_on(live.channels(&Ctx::default())).unwrap();
        assert_eq!(channels.len(), 3);
        assert!(channels.iter().all(|c| c.item.kind == MediaKind::Channel));
        let first = channels[0].item.id.clone();
        let guide = pollster::block_on(live.guide(&Ctx::default(), &first)).unwrap();
        assert!(!guide.is_empty());
        assert!(guide.iter().all(|g| g.channel == first));
        let other = MediaId::new("demo", "channel-3");
        let g3 = pollster::block_on(live.guide(&Ctx::default(), &other)).unwrap();
        assert!(!g3.is_empty());
        assert!(g3.iter().all(|g| g.channel == other));
        assert_ne!(guide[0].title, g3[0].title);
    }

    #[test]
    fn demo_home_has_a_live_tv_row_of_channels() {
        let d = Demo::new();
        let p: &dyn Provider = &d;
        let rows = pollster::block_on(p.browse().unwrap().home_rows(&Ctx::default())).unwrap();
        let live = rows.iter().find(|r| r.id == "live").expect("live row");
        assert_eq!(live.title, "Live TV");
        let items = pollster::block_on(p.browse().unwrap().row_items(
            &Ctx::default(),
            "live",
            PageRequest::first(10),
        ))
        .unwrap();
        assert_eq!(items.items.len(), 3);
        assert!(items.items.iter().all(|i| i.kind == MediaKind::Channel));
    }

    fn two_demo_registry() -> Registry {
        let mut r = Registry::new();
        r.register_type(
            crate::sources::built_in_spec("demo", "Demo"),
            Arc::new(|c: &BuildContext<'_>| {
                Ok(Arc::new(Demo::with_id(&c.entry.id)) as Arc<dyn Provider>)
            }),
        );
        let cfg = Config::parse(
            "[[provider]]\nid='one'\ntype='demo'\nname='Living room'\n[[provider]]\nid='two'\ntype='demo'\nname='Study'\n[[provider]]\nid='off'\ntype='demo'\nenabled=false\n",
        )
        .unwrap();
        let failures = r.build(&cfg, &MemoryCredentials::default());
        assert!(failures.is_empty());
        r
    }

    #[test]
    fn merged_search_ranks_across_providers_and_suggests() {
        let r = two_demo_registry();
        let ctx = Ctx::default();
        let hits = pollster::block_on(r.search(&ctx, "evening orchestr", 20));
        assert!(hits.len() >= 2);
        assert_eq!(hits[0].item.title, "Evening Orchestra");
        let scores: Vec<_> = hits
            .iter()
            .map(|h| crate::text_match::score("evening orchestr", &h.item.title).map(|s| s.tier))
            .collect();
        assert!(scores.windows(2).all(|w| w[0] >= w[1]));
        let typo = pollster::block_on(r.search(&ctx, "evenin orchestra", 20));
        assert_eq!(typo[0].item.title, "Evening Orchestra");
        assert_eq!(
            pollster::block_on(r.suggest(&ctx, "evning orchestr")),
            Some("Evening Orchestra".to_string())
        );
    }

    #[test]
    fn registry_runs_two_instances_of_one_type() {
        let r = two_demo_registry();
        assert_eq!(r.providers().len(), 2);
        assert!(r.get("off").is_none());
    }

    #[test]
    fn merged_home_shares_continue_row_and_badges_items() {
        let r = two_demo_registry();
        let ctx = Ctx::default();
        let rows = pollster::block_on(r.merged_rows(&ctx));
        let cont: Vec<_> = rows
            .iter()
            .filter(|m| m.role == RowRole::ContinueWatching)
            .collect();
        assert_eq!(cont.len(), 1);
        assert_eq!(cont[0].sources.len(), 2);
        assert_eq!(rows[0].role, RowRole::ContinueWatching);
        let items = pollster::block_on(r.row_items(&ctx, cont[0], 20)).unwrap();
        assert!(items.iter().any(|i| i.badge == "Living room"));
        assert!(items.iter().any(|i| i.badge == "Study"));
        let movies: Vec<_> = rows
            .iter()
            .filter(|m| m.title.starts_with("Movies"))
            .collect();
        assert_eq!(movies.len(), 2);
        assert!(movies[0].title.contains("on"));
    }

    #[test]
    fn registry_round_trips_through_toml_without_secrets() {
        let r = two_demo_registry();
        let text = r.to_config().to_toml();
        assert!(Config::parse(&text).is_ok());
        assert!(!text.to_lowercase().contains("password"));
    }

    #[test]
    fn unknown_type_is_reported_not_fatal() {
        let mut r = Registry::new();
        let cfg = Config::parse("[[provider]]\nid='x'\ntype='plex'\n").unwrap();
        let failures = r.build(&cfg, &MemoryCredentials::default());
        assert_eq!(
            failures,
            vec![("x".to_string(), ProviderError::Unsupported)]
        );
    }
}
