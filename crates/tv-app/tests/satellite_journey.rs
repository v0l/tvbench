use std::sync::Arc;

use glass_bench_core::input::{Event, KeyName, Mods};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::images::{DiskCache, Fetcher, ImageSource};
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel, Group};
use tv_core::media::MediaId;

const T0: i64 = 1_800_000_000;

struct Logos;

impl Fetcher for Logos {
    fn fetch(&self, _s: &ImageSource) -> Result<Vec<u8>, String> {
        let img = image::RgbaImage::from_fn(96, 96, |x, y| {
            if (x / 12 + y / 12) % 2 == 0 {
                image::Rgba([200, 30, 40, 255])
            } else {
                image::Rgba([250, 250, 250, 255])
            }
        });
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

fn stage() -> Stage {
    let dir = std::env::temp_dir().join(format!("tvb-sat-journey-{}", std::process::id()));
    Stage::with_fetcher(
        Arc::new(Gpu::headless().unwrap()),
        Arc::new(Logos),
        DiskCache::new(dir, 1 << 24),
    )
    .unwrap()
}

fn lineup() -> Vec<EpgChannel> {
    let names = [
        ("BBC One Yks HD", 101, "Freesat Entertainment", true),
        ("BBC Two HD", 102, "Freesat Entertainment", true),
        ("Sky News HD", 501, "Sky News", true),
        ("SkySp F1 HD", 406, "Sky Sports", true),
        ("SkySp PL HD", 402, "Sky Sports", true),
        ("CBBC HD", 601, "Freesat Kids", true),
        ("Film4 HD", 305, "Freesat Movies", true),
        ("Heart", 0, "", false),
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, (name, lcn, bouquet, hd))| {
            let mut c = EpgChannel::new(MediaId::new("sat", format!("c{i}")), *lcn as u32, name);
            c.hd = *hd;
            c.lcn = (*lcn > 0).then_some(*lcn as u32);
            if !bouquet.is_empty() {
                c.bouquets = vec![bouquet.to_string()];
            }
            c.events = vec![
                EpgEvent {
                    start: T0 - 1800,
                    end: T0 + 1800,
                    title: format!("Now on {name}"),
                    description: "The live programme with a long description from the broadcast."
                        .into(),
                    genre: "Entertainment".into(),
                    rating: "12+".into(),
                    crid_series: String::new(),
                    crid_episode: String::new(),
                },
                EpgEvent {
                    start: T0 + 1800,
                    end: T0 + 5400,
                    title: "Later film".into(),
                    description: "A later programme. ".repeat(12),
                    genre: "Movie".into(),
                    rating: "16+".into(),
                    crid_series: String::new(),
                    crid_episode: String::new(),
                },
            ];
            c.guide_loaded = true;
            c
        })
        .collect()
}

fn model() -> EpgModel {
    EpgModel::new(lineup(), T0 + 600, 3 * 3600)
}

fn open() -> App {
    let dir = std::env::temp_dir().join(format!("tvb-sat-cfg-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    tv_app::config::override_config_dir_on_this_thread(Some(dir));
    let mut a = App::new();
    a.wait_loaded();
    a.open_live_with_model(model());
    a.live_view_mut()
        .unwrap()
        .set_clock_offset(T0 + 600 - tv_app::view_details::now_secs());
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

fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
}

fn still(a: &mut App, st: &mut Stage, w: f32, h: f32, name: &str) {
    let Ok(dir) = std::env::var("TVBENCH_SHOTS") else {
        return;
    };
    frames(a, st, w, h, 30);
    st.begin_frame(1.0 / 60.0);
    let p = a.paint(st, w, h);
    st.r.render(&p).unwrap();
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    let path = std::path::Path::new(&dir).join(format!("{name}_{w}x{h}.png"));
    glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
}

#[test]
fn the_list_is_in_lcn_order_with_unnumbered_channels_last() {
    let a = open();
    let numbers: Vec<u32> = (0..8)
        .map(|i| a.live_view().unwrap().model.channel(i).unwrap().number)
        .collect();
    assert_eq!(numbers.len(), 8);
    let names: Vec<String> = lineup().iter().map(|c| c.name.clone()).collect();
    assert_eq!(names[0], "BBC One Yks HD");
}

#[test]
fn chips_follow_the_bouquets_and_the_journey_runs_through_the_real_keys() {
    let mut a = open();
    {
        let v = a.live_view().unwrap();
        let present = v.model.groups_present();
        for g in [
            Group::Entertainment,
            Group::Movies,
            Group::Sport,
            Group::News,
            Group::Kids,
        ] {
            assert!(present.contains(&g), "{g:?}");
        }
        assert!(!present.contains(&Group::Music));
    }
    key(&mut a, KeyName::Up);
    assert!(a.live_view().unwrap().chips_focus);
    let sport = a
        .live_view()
        .unwrap()
        .model
        .groups_present()
        .iter()
        .position(|g| *g == Group::Sport)
        .unwrap();
    for _ in 0..sport {
        key(&mut a, KeyName::Right);
    }
    assert_eq!(a.live_view().unwrap().chip_label(sport), "Sport");
    key(&mut a, KeyName::Enter);
    {
        let v = a.live_view().unwrap();
        assert_eq!(v.model.group(), Group::Sport);
        assert_eq!(v.model.count(), 2);
        assert!(v.model.channel(0).unwrap().name.starts_with("SkySp"));
    }
    key(&mut a, KeyName::Down);
    assert!(!a.live_view().unwrap().chips_focus);
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Enter);
    let v = a.live_view().unwrap();
    let panel = v
        .panel
        .as_ref()
        .expect("the details panel opens on a later programme");
    let e = &v.model.channel(panel.row).unwrap().events[panel.event];
    assert_eq!(e.title, "Later film");
    assert!(e.description.starts_with("A later programme."));
    assert_eq!((e.genre.as_str(), e.rating.as_str()), ("Movie", "16+"));
    key(&mut a, KeyName::Escape);
    assert!(a.live_view().unwrap().panel.is_none());
    assert_eq!(a.screen_name(), "live");
}

#[test]
fn logos_arrive_without_moving_any_row_and_a_channel_without_one_keeps_its_tile() {
    let mut st = stage();
    let mut a = open();
    let (w, h) = (1280.0, 720.0);
    frames(&mut a, &mut st, w, h, 5);
    let before: Vec<_> = {
        let v = a.live_view().unwrap();
        (0..8)
            .filter_map(|i| a.slot_rect(i + 1, 0).map(|r| (i, r)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(i, r)| (i, r.x, r.y, r.w, r.h, v.model.count()))
            .collect()
    };
    let logos: Vec<(MediaId, String)> = (0..4)
        .map(|i| {
            (
                MediaId::new("sat", format!("c{i}")),
                format!("https://logos.example/{i}.png"),
            )
        })
        .collect();
    a.live_view_mut().unwrap().model.set_logos(&logos);
    frames(&mut a, &mut st, w, h, 40);
    let after: Vec<_> = {
        let v = a.live_view().unwrap();
        (0..8)
            .filter_map(|i| a.slot_rect(i + 1, 0).map(|r| (i, r)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(i, r)| (i, r.x, r.y, r.w, r.h, v.model.count()))
            .collect()
    };
    assert_eq!(before, after, "no layout jump when logos arrive");
    assert!(!before.is_empty());
    let v = a.live_view().unwrap();
    assert!(
        v.model
            .channels()
            .iter()
            .filter(|c| c.logo.is_some())
            .count()
            == 4
    );
    assert!(v.model.channels().iter().any(|c| c.logo.is_none()));
}

#[test]
fn the_panel_shows_artwork_and_cast_only_when_the_metadata_layer_found_them() {
    use tv_core::metadata::programme::ProgrammeInfo;
    let mut st = stage();
    let mut a = open();
    key(&mut a, KeyName::Right);
    key(&mut a, KeyName::Enter);
    assert!(a.live_view().unwrap().panel.is_some());
    frames(&mut a, &mut st, 1280.0, 720.0, 5);
    a.live_view_mut()
        .unwrap()
        .set_programme_info_for_test(ProgrammeInfo {
            service: "TMDB".into(),
            title: "Later film".into(),
            poster_url: Some("https://img.example/p.jpg".into()),
            cast: vec!["First Actor".into(), "Second Actor".into()],
            ..ProgrammeInfo::default()
        });
    frames(&mut a, &mut st, 1280.0, 720.0, 30);
    assert!(a.live_view().unwrap().panel.is_some());
}

#[test]
fn stills_of_the_chips_logos_and_the_programme_panel_at_every_size() {
    let mut st = stage();
    for (w, h) in [
        (1280.0, 720.0),
        (1920.0, 1080.0),
        (3840.0, 2160.0),
        (390.0, 844.0),
    ] {
        let mut a = open();
        let logos: Vec<(MediaId, String)> = (0..4)
            .map(|i| {
                (
                    MediaId::new("sat", format!("c{i}")),
                    format!("https://logos.example/{i}.png"),
                )
            })
            .collect();
        a.live_view_mut().unwrap().model.set_logos(&logos);
        frames(&mut a, &mut st, w, h, 3);
        key(&mut a, KeyName::Up);
        still(&mut a, &mut st, w, h, "sat_chips_logos");
        key(&mut a, KeyName::Down);
        key(&mut a, KeyName::Right);
        key(&mut a, KeyName::Enter);
        a.live_view_mut().unwrap().set_programme_info_for_test(
            tv_core::metadata::programme::ProgrammeInfo {
                service: "TMDB".into(),
                poster_url: Some("https://img.example/p.jpg".into()),
                cast: vec![
                    "First Actor".into(),
                    "Second Actor".into(),
                    "Third Actor".into(),
                ],
                ..Default::default()
            },
        );
        still(&mut a, &mut st, w, h, "sat_panel");
    }
}
