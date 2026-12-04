use crate::media::{MediaId, MediaItem, MediaKind};
use crate::provider::*;

pub struct Fixture {
    pub search_query: String,
    pub search_hit_title: String,
    pub details: Vec<(MediaId, MediaKind, bool)>,
    pub playable: MediaId,
    pub unplayable: Option<MediaId>,
    pub missing: MediaId,
    pub expect_kinds: Vec<MediaKind>,
}

pub fn run_blocking(p: &dyn Provider, fx: &Fixture) {
    pollster::block_on(run_all(p, fx));
}

pub async fn run_all(p: &dyn Provider, fx: &Fixture) {
    identity(p).await;
    browse_paging(p).await;
    search(p, fx).await;
    details(p, fx).await;
    streams(p, fx).await;
    progress_round_trip(p, fx).await;
    error_mapping(p, fx).await;
    cancellation(p).await;
    kinds_present(p, fx).await;
}

fn assert_namespaced(p: &dyn Provider, it: &MediaItem) {
    assert_eq!(it.id.provider, p.id(), "item {} not namespaced", it.title);
    assert!(!it.title.is_empty());
}

async fn identity(p: &dyn Provider) {
    assert!(!p.id().is_empty());
    assert!(!p.id().contains(':'));
    assert!(!p.display_name().is_empty());
    let caps = p.capabilities();
    for (cap, present) in [
        (Capability::Browse, p.browse().is_some()),
        (Capability::Search, p.search().is_some()),
        (Capability::Details, p.details().is_some()),
        (Capability::Playable, p.playable().is_some()),
        (Capability::Progress, p.progress().is_some()),
        (Capability::Live, p.live().is_some()),
    ] {
        assert_eq!(
            caps.contains(&cap),
            present,
            "capability {cap:?} disagrees with accessor"
        );
    }
    assert_eq!(p.health(&Ctx::default()).await, Ok(Health::Ok));
}

async fn browse_paging(p: &dyn Provider) {
    let Some(b) = p.browse() else { return };
    let ctx = Ctx::default();
    let rows = b.home_rows(&ctx).await.unwrap();
    assert!(!rows.is_empty());
    let sections = b.sections(&ctx).await.unwrap();
    assert!(!sections.is_empty());
    let mut checked_paging = false;
    for s in &sections {
        let all = b
            .section_items(&ctx, &s.id, PageRequest::first(1000))
            .await
            .unwrap();
        assert!(all.next.is_none());
        for it in &all.items {
            assert_namespaced(p, it);
        }
        if all.items.len() >= 2 {
            checked_paging = true;
            let mut got = Vec::new();
            let mut cursor = None;
            loop {
                let page = b
                    .section_items(
                        &ctx,
                        &s.id,
                        PageRequest {
                            cursor: cursor.clone(),
                            limit: 1,
                        },
                    )
                    .await
                    .unwrap();
                assert!(page.items.len() <= 1);
                got.extend(page.items);
                match page.next {
                    Some(n) => cursor = Some(n),
                    None => break,
                }
                assert!(got.len() <= all.items.len(), "paging does not terminate");
            }
            let ids: Vec<_> = got.iter().map(|i| i.id.clone()).collect();
            let want: Vec<_> = all.items.iter().map(|i| i.id.clone()).collect();
            assert_eq!(ids, want, "paged items differ from one big page");
        }
    }
    assert!(checked_paging, "no section had two items to page through");
    for r in &rows {
        let page = b
            .row_items(&ctx, &r.id, PageRequest::first(50))
            .await
            .unwrap();
        for it in &page.items {
            assert_namespaced(p, it);
        }
    }
}

async fn search(p: &dyn Provider, fx: &Fixture) {
    let Some(s) = p.search() else { return };
    let ctx = Ctx::default();
    let hits = s
        .search(&ctx, &fx.search_query, PageRequest::first(20))
        .await
        .unwrap();
    assert!(
        hits.items.iter().any(|i| i.title == fx.search_hit_title),
        "search for {:?} did not find {:?}",
        fx.search_query,
        fx.search_hit_title
    );
    let none = s
        .search(&ctx, "zzzzqqqqxxxx", PageRequest::first(20))
        .await
        .unwrap();
    assert!(none.items.is_empty());
}

async fn details(p: &dyn Provider, fx: &Fixture) {
    let Some(d) = p.details() else { return };
    let ctx = Ctx::default();
    for (id, kind, has_children) in &fx.details {
        let got = d.details(&ctx, id).await.unwrap();
        assert_eq!(&got.item.kind, kind, "kind of {id}");
        assert_eq!(&got.item.id, id);
        assert_eq!(!got.children.is_empty(), *has_children, "children of {id}");
        for c in &got.children {
            assert_namespaced(p, c);
            assert_eq!(c.parent.as_ref(), Some(id));
        }
    }
}

async fn streams(p: &dyn Provider, fx: &Fixture) {
    let Some(pl) = p.playable() else { return };
    let ctx = Ctx::default();
    let s = pl.streams(&ctx, &fx.playable).await.unwrap();
    assert!(!s.is_empty());
    assert!(!s[0].url.is_empty());
    if let Some(bad) = &fx.unplayable {
        assert_eq!(
            pl.streams(&ctx, bad).await.unwrap_err(),
            ProviderError::Unsupported
        );
    }
}

async fn progress_round_trip(p: &dyn Provider, fx: &Fixture) {
    let (Some(pr), Some(d)) = (p.progress(), p.details()) else {
        return;
    };
    let ctx = Ctx::default();
    pr.report(
        &ctx,
        &fx.playable,
        ProgressReport {
            position_secs: 777,
            finished: false,
        },
    )
    .await
    .unwrap();
    let got = d.details(&ctx, &fx.playable).await.unwrap();
    assert_eq!(got.item.resume_secs, Some(777));
    pr.report(
        &ctx,
        &fx.playable,
        ProgressReport {
            position_secs: 0,
            finished: true,
        },
    )
    .await
    .unwrap();
    let got = d.details(&ctx, &fx.playable).await.unwrap();
    assert!(got.item.watched);
    pr.set_favourite(&ctx, &fx.playable, true).await.unwrap();
    assert!(d.details(&ctx, &fx.playable).await.unwrap().item.favourite);
}

async fn error_mapping(p: &dyn Provider, fx: &Fixture) {
    let ctx = Ctx::default();
    if let Some(d) = p.details() {
        assert_eq!(
            d.details(&ctx, &fx.missing).await.unwrap_err(),
            ProviderError::NotFound
        );
    }
    if let Some(pl) = p.playable() {
        assert_eq!(
            pl.streams(&ctx, &fx.missing).await.unwrap_err(),
            ProviderError::NotFound
        );
    }
}

async fn cancellation(p: &dyn Provider) {
    let Some(b) = p.browse() else { return };
    let ctx = Ctx::default();
    ctx.cancel.cancel();
    assert_eq!(
        b.home_rows(&ctx).await.unwrap_err(),
        ProviderError::Cancelled
    );
}

async fn kinds_present(p: &dyn Provider, fx: &Fixture) {
    let Some(b) = p.browse() else { return };
    let ctx = Ctx::default();
    let mut kinds = Vec::new();
    for s in b.sections(&ctx).await.unwrap() {
        for it in b
            .section_items(&ctx, &s.id, PageRequest::first(1000))
            .await
            .unwrap()
            .items
        {
            if !kinds.contains(&it.kind) {
                kinds.push(it.kind);
            }
        }
    }
    for k in &fx.expect_kinds {
        assert!(kinds.contains(k), "no item of kind {k:?}");
    }
}
