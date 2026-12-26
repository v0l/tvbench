use std::path::{Path, PathBuf};
use std::time::Instant;

use tv_app::app::App;
use tv_app::config::override_config_dir_on_this_thread;

fn copy_dir() -> Option<PathBuf> {
    let src = PathBuf::from(std::env::var("TVBENCH_PROOF_COPY").ok()?);
    let dst = std::env::temp_dir().join(format!("tvb-proof-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(&dst).unwrap();
    copy_flat(&src, &dst);
    Some(dst)
}

fn copy_flat(src: &Path, dst: &Path) {
    for e in std::fs::read_dir(src).unwrap().flatten() {
        if e.path().is_file() {
            std::fs::copy(e.path(), dst.join(e.file_name())).unwrap();
        }
    }
}

fn start(dir: &Path) -> (App, std::time::Duration) {
    override_config_dir_on_this_thread(Some(dir.to_path_buf()));
    tv_providers::tuner::book::set_dir(Some(dir.to_path_buf()));
    let t = Instant::now();
    let mut app = App::from_config();
    app.wait_loaded();
    (app, t.elapsed())
}

#[test]
#[ignore]
fn a_copy_of_the_real_config_imports_once_and_keeps_its_settings() {
    let Some(dir) = copy_dir() else {
        eprintln!("set TVBENCH_PROOF_COPY to a copy of a config dir");
        return;
    };
    let (app, first) = start(&dir);
    let ids: Vec<String> = app
        .env
        .data
        .registry
        .configured()
        .iter()
        .map(|e| e.id.clone())
        .collect();
    println!("first start {first:?}, providers {ids:?}");
    assert!(!ids.is_empty());
    let book =
        tv_providers::tuner::book::ChannelBook::load(&tv_providers::tuner::book::path_for("sat"));
    println!("channel book: {} services", book.services.len());
    assert!(book.services.len() >= 500);
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    println!("files after first start: {names:?}");
    assert!(names.contains(&"config.db".to_string()) && names.contains(&"library.db".to_string()));
    assert!(names.iter().any(|n| n == "providers.toml.imported"));
    tv_core::store::save_setting(&dir, "scroll_anchor", &0.5f32).unwrap();
    drop(app);

    tv_core::store::forget_cached(&dir);
    let (app, second) = start(&dir);
    let again = app.env.data.registry.configured().len();
    println!("second start {second:?}, providers {again}");
    assert_eq!(again, ids.len());
    assert_eq!(app.env.settings.scroll_anchor, 0.5);
    let book =
        tv_providers::tuner::book::ChannelBook::load(&tv_providers::tuner::book::path_for("sat"));
    assert!(book.services.len() >= 500);
    assert!(tv_core::store::take_import_reports(&dir).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
