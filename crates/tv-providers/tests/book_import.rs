use std::fs;
use std::path::Path;

use tv_providers::tuner::book::{self, ChannelBook};

#[test]
fn the_real_545_channel_book_imports_once_and_keeps_every_service() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/old_config/tuner-sat.json");
    let original: ChannelBook = serde_json::from_str(&fs::read_to_string(&src).unwrap()).unwrap();
    let dir = std::env::temp_dir().join(format!("tvb-book-import-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::copy(&src, dir.join("tuner-sat.json")).unwrap();
    book::set_dir(Some(dir.clone()));
    let loaded = ChannelBook::load(&book::path_for("sat"));
    assert!(loaded.services.len() >= 500, "{}", loaded.services.len());
    assert_eq!(loaded.services, original.services);
    assert_eq!(loaded.progress, original.progress);
    assert!(dir.join("tuner-sat.json.imported").exists());
    assert!(!dir.join("tuner-sat.json").exists());
    let again = ChannelBook::load(&book::path_for("sat"));
    assert_eq!(again, loaded);
    println!("book import: {} services", loaded.services.len());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn clearing_the_cache_drops_the_book_but_keeps_favourites_in_config() {
    let dir = std::env::temp_dir().join(format!("tvb-book-clear-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir.clone()));
    let mut b = ChannelBook::default();
    b.services.push(book::Service {
        key: "k1".into(),
        name: "One".into(),
        number: 1,
        kind: book::Kind::Tv,
        scrambled: false,
        service_id: 1,
        tune: None,
        pids: vec![],
        url: None,
        provider: String::new(),
        bouquets: Vec::new(),
        lcn: None,
        hd: false,
    });
    b.favourites.push("k1".into());
    b.save(&book::path_for("cc")).unwrap();
    tv_core::store::clear_cache(&dir).unwrap();
    let after = ChannelBook::load(&book::path_for("cc"));
    assert!(after.services.is_empty());
    assert_eq!(after.favourites, vec!["k1".to_string()]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_crash_between_transponders_keeps_every_finished_one() {
    let dir = std::env::temp_dir().join(format!("tvb-book-crash-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir.clone()));
    let mut b = ChannelBook::default();
    for t in 0..5u32 {
        b.progress.done.push((10_000_000 + t * 1000, "ok".into()));
        b.save(&book::path_for("cr")).unwrap();
        tv_core::store::forget_cached(&dir);
        let back = ChannelBook::load(&book::path_for("cr"));
        assert_eq!(back.progress.done.len() as u32, t + 1);
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn lcn_bouquets_provider_hd_and_event_crids_survive_a_save_and_load() {
    let dir = std::env::temp_dir().join(format!("tvb-book-meta-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    book::set_dir(Some(dir.clone()));
    let mut b = ChannelBook::default();
    b.services.push(book::Service {
        key: "k1".into(),
        name: "BBC One HD".into(),
        number: 101,
        kind: book::Kind::Tv,
        scrambled: false,
        service_id: 1,
        tune: None,
        pids: vec![],
        url: None,
        provider: "BSkyB".into(),
        bouquets: vec!["Sky Bouquet 4".into(), "Freesat".into()],
        lcn: Some(101),
        hd: true,
    });
    b.save(&book::path_for("meta")).unwrap();
    let back = ChannelBook::load(&book::path_for("meta"));
    assert_eq!(back.services, b.services);
    let guide = book::GuideCache {
        fetched_at: 5,
        entries: vec![book::GuideEntry {
            service_id: 1,
            start: 10,
            end: 20,
            title: "Show".into(),
            crid_series: "/S".into(),
            crid_episode: "/E".into(),
            image_url: "http://x/i.jpg".into(),
            ..Default::default()
        }],
    };
    guide.save(&book::guide_path_for("meta")).unwrap();
    assert_eq!(book::GuideCache::load(&book::guide_path_for("meta")), guide);
    let _ = fs::remove_dir_all(dir);
}
