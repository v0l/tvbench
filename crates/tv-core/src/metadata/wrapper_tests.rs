use std::sync::Arc;

use async_trait::async_trait;
use tv_store::{ConfigStore, LibraryStore};

use super::enricher::*;
use super::service::*;
use super::wrapper::Enriched;
use crate::media::{ImageKind, MediaId, MediaItem, MediaKind};
use crate::provider::*;

struct Bare {
    id: &'static str,
}

fn bare_item(id: &str) -> MediaItem {
    MediaItem::new(
        MediaId::new(id, "m1"),
        MediaKind::Movie,
        "Evening Orchestra (2023)",
    )
}

#[async_trait]
impl Provider for Bare {
    fn id(&self) -> &str {
        self.id
    }
    fn display_name(&self) -> &str {
        "Bare"
    }
    fn capabilities(&self) -> Vec<Capability> {
        vec![Capability::Browse, Capability::Details]
    }
    async fn health(&self, _: &Ctx) -> ProviderResult<Health> {
        Ok(Health::Ok)
    }
    fn browse(&self) -> Option<&dyn Browse> {
        Some(self)
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        Some(self)
    }
}

#[async_trait]
impl Browse for Bare {
    async fn sections(&self, _: &Ctx) -> ProviderResult<Vec<Section>> {
        Ok(Vec::new())
    }
    async fn section_items(
        &self,
        _: &Ctx,
        _: &str,
        _: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        Ok(Page {
            items: vec![bare_item(self.id)],
            total: Some(1),
            next: None,
        })
    }
    async fn home_rows(&self, _: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        Ok(Vec::new())
    }
    async fn row_items(&self, _: &Ctx, _: &str, _: PageRequest) -> ProviderResult<Page<MediaItem>> {
        Ok(Page {
            items: vec![bare_item(self.id)],
            total: Some(1),
            next: None,
        })
    }
}

#[async_trait]
impl DetailsCap for Bare {
    async fn details(&self, _: &Ctx, _: &MediaId) -> ProviderResult<Details> {
        Ok(Details {
            item: bare_item(self.id),
            children: Vec::new(),
            similar: Vec::new(),
        })
    }
}

struct One;

impl MetadataService for One {
    fn id(&self) -> &'static str {
        TMDB
    }
    fn name(&self) -> &'static str {
        "TMDB"
    }
    fn attribution(&self) -> &'static str {
        TMDB_NOTICE
    }
    fn search(&self, k: SearchKind, _: &str, _: Option<u16>) -> MetadataResult<Vec<Candidate>> {
        Ok(vec![Candidate {
            service: TMDB.into(),
            id: "1".into(),
            kind: k,
            title: "Evening Orchestra".into(),
            year: Some(2023),
            overview: None,
            poster_url: None,
        }])
    }
    fn fetch(&self, _: SearchKind, id: &str) -> MetadataResult<Metadata> {
        Ok(Metadata {
            service: TMDB.into(),
            id: id.into(),
            title: "Evening Orchestra".into(),
            overview: Some("A conductor returns.".into()),
            poster_url: Some("http://img/p.jpg".into()),
            ..Metadata::default()
        })
    }
    fn episode(&self, _: &str, _: u32, _: u32) -> MetadataResult<EpisodeMeta> {
        Err(MetadataError::NotFound)
    }
    fn image(&self, _: &str, _: ImageKind) -> MetadataResult<Vec<u8>> {
        Ok(Vec::new())
    }
    fn test(&self) -> MetadataResult<String> {
        Ok(String::new())
    }
}

fn wrapped(dir: &std::path::Path, id: &'static str) -> (Arc<dyn Provider>, Enricher) {
    let e = Enricher::new(
        ConfigStore::open(dir).unwrap(),
        LibraryStore::open(dir).unwrap(),
        Arc::new(|_| Some(Arc::new(One) as Arc<dyn MetadataService>)),
        system_clock(),
    );
    (Enriched::wrap(Arc::new(Bare { id }), e.clone()), e)
}

fn first(p: &dyn Provider) -> MediaItem {
    let ctx = Ctx::default();
    let b = p.browse().unwrap();
    pollster::block_on(b.section_items(&ctx, "x", PageRequest::first(10)))
        .unwrap()
        .items
        .remove(0)
}

fn detail(p: &dyn Provider) -> MediaItem {
    let ctx = Ctx::default();
    pollster::block_on(p.details().unwrap().details(&ctx, &MediaId::new("f", "m1")))
        .unwrap()
        .item
}

#[test]
fn a_source_with_the_setting_off_passes_items_through_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let (p, _) = wrapped(dir.path(), "jelly");
    assert_eq!(detail(&*p), bare_item("jelly"));
    assert_eq!(first(&*p), bare_item("jelly"));
}

#[test]
fn only_the_switched_on_source_is_enriched_and_lists_never_call_out() {
    let dir = tempfile::tempdir().unwrap();
    let (p, e) = wrapped(dir.path(), "folder");
    set_mode(e.config(), "folder", Mode::Tmdb).unwrap();
    let listed = first(&*p);
    assert!(listed.overview.is_none());
    assert_eq!(e.library().queue_len(), 1);
    let d = detail(&*p);
    assert_eq!(d.overview.as_deref(), Some("A conductor returns."));
    assert_eq!(d.metadata_from.as_deref(), Some("TMDB"));
    let listed_again = first(&*p);
    assert_eq!(
        listed_again.overview.as_deref(),
        Some("A conductor returns.")
    );
    let (j, _) = wrapped(dir.path(), "jelly");
    assert!(detail(&*j).overview.is_none());
}
