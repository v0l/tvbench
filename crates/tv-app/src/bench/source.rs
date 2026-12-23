use std::path::Path;
use std::sync::Arc;

use tv_core::media::{MediaId, fnv};
use tv_core::registry::ProviderEntry;

use crate::app::App;

pub const SOURCE_ID: &str = "bench";

pub fn resolve_item(app: &mut App, item: &str, state_dir: &Path) -> Result<MediaId, String> {
    if Path::new(item).is_absolute() || item.starts_with('/') || item.starts_with("./") {
        return add_file(app, Path::new(item), state_dir);
    }
    MediaId::parse(item).ok_or_else(|| format!("{item} is not a provider:id item or a file path"))
}

fn add_file(app: &mut App, file: &Path, state_dir: &Path) -> Result<MediaId, String> {
    if !file.is_file() {
        return Err(format!("{} is not a file", file.display()));
    }
    let root = file.parent().ok_or("the file has no folder")?;
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("the file has no name")?;
    let _ = std::fs::create_dir_all(state_dir);
    let lf = tv_providers::local_folder::LocalFolder::open(
        SOURCE_ID,
        "Benchmark file",
        root,
        state_dir.join(".bench-state.json"),
    );
    let entry = ProviderEntry {
        id: SOURCE_ID.into(),
        kind: "local_folder".into(),
        enabled: true,
        name: Some("Benchmark file".into()),
        url: None,
        path: Some(root.display().to_string()),
        credentials: None,
        options: Default::default(),
    };
    app.env.data.registry.add_instance(entry, Arc::new(lf));
    Ok(MediaId::new(SOURCE_ID, format!("movie-{:016x}", fnv(stem))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_ids_parse_and_junk_is_refused() {
        let mut app = App::stress();
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            resolve_item(&mut app, "demo:movie-1", dir.path()).unwrap(),
            MediaId::new("demo", "movie-1")
        );
        assert!(resolve_item(&mut app, "nothing", dir.path()).is_err());
        assert!(resolve_item(&mut app, "/no/such/file.mp4", dir.path()).is_err());
    }

    #[test]
    fn a_file_path_becomes_a_playable_local_item() {
        let mut app = App::stress();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Test Clip (2020).mp4");
        std::fs::write(&file, b"x").unwrap();
        let id = resolve_item(&mut app, file.to_str().unwrap(), dir.path()).unwrap();
        assert_eq!(id.provider, SOURCE_ID);
        let ctx = tv_core::provider::Ctx::default();
        let stream = app.env.data.first_stream_blocking(&ctx, &id).unwrap();
        assert!(
            stream.url.ends_with("Test Clip (2020).mp4"),
            "{}",
            stream.url
        );
    }
}
