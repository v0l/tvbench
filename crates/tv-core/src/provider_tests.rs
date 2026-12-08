use crate::media::{MediaId, MediaItem, MediaKind, Programme};
use crate::provider::*;

pub struct Fixture {
    pub search_query: String,
    pub search_hit_title: String,
    pub details: Vec<(MediaId, MediaKind, bool)>,
    pub playable: MediaId,
    pub unplayable: Option<MediaId>,
    pub missing: MediaId,
    pub expect_kinds: Vec<MediaKind>,
    pub live_channel: Option<MediaId>,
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
    playback_capabilities(p, fx).await;
    live(p, fx).await;
}

async fn playback_capabilities(p: &dyn Provider, fx: &Fixture) {
    let ctx = Ctx::default();
    let caps = p.capabilities();
    for (cap, present) in [
        (Capability::Tracks, p.tracks().is_some()),
        (Capability::Chapters, p.chapters().is_some()),
        (Capability::Quality, p.quality().is_some()),
        (Capability::Segments, p.segments().is_some()),
        (Capability::Trickplay, p.trickplay().is_some()),
        (Capability::PlaySession, p.play_session().is_some()),
    ] {
        assert_eq!(
            caps.contains(&cap),
            present,
            "capability {cap:?} disagrees with accessor"
        );
    }
    if let Some(t) = p.tracks() {
        let list = t.tracks(&ctx, &fx.playable).await.unwrap();
        let mut ids: Vec<_> = list.audio.iter().map(|a| a.id.clone()).collect();
        ids.extend(list.subtitles.iter().map(|s| s.id.clone()));
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "track ids must be unique");
        assert!(list.audio.iter().filter(|a| a.default).count() <= 1);
        assert_eq!(
            t.tracks(&ctx, &fx.missing).await.unwrap_err(),
            ProviderError::NotFound
        );
    }
    if let Some(c) = p.chapters() {
        let list = c.chapters(&ctx, &fx.playable).await.unwrap();
        assert!(
            list.windows(2).all(|w| w[0].start_secs <= w[1].start_secs),
            "chapters must be ordered by start"
        );
        assert_eq!(
            c.chapters(&ctx, &fx.missing).await.unwrap_err(),
            ProviderError::NotFound
        );
    }
    if let Some(q) = p.quality() {
        let opts = q.quality(&ctx, &fx.playable).await.unwrap();
        assert!(!opts.options.is_empty());
        assert!(
            opts.options.iter().any(|o| o.id == opts.selected),
            "selected option must be listed"
        );
        let ids: std::collections::HashSet<_> = opts.options.iter().map(|o| &o.id).collect();
        assert_eq!(ids.len(), opts.options.len(), "option ids must be unique");
        for o in &opts.options {
            assert!(!o.label.is_empty());
        }
        let pick = opts.options.last().unwrap();
        let (stream, info) = q
            .stream_with(&ctx, &fx.playable, &pick.id, 30)
            .await
            .unwrap();
        assert!(!stream.url.is_empty());
        if let (Some(cap), Some(rate)) = (pick.max_bitrate, info.bitrate) {
            assert!(rate <= cap, "stream bitrate {rate} exceeds cap {cap}");
        }
        if info.method == crate::playback::PlayMethod::Transcode {
            assert!(info.reason.is_some(), "a transcode must say why");
        }
        assert!(
            q.stream_with(&ctx, &fx.playable, "no-such-option", 0)
                .await
                .is_err()
        );
        assert_eq!(
            q.quality(&ctx, &fx.missing).await.unwrap_err(),
            ProviderError::NotFound
        );
    }
    if let Some(s) = p.segments() {
        let list = s.segments(&ctx, &fx.playable).await.unwrap();
        for seg in &list {
            assert!(seg.end_secs > seg.start_secs, "segment must have length");
        }
    }
    if let Some(t) = p.trickplay()
        && let Some(tp) = t.trickplay(&ctx, &fx.playable).await.unwrap()
    {
        assert!(tp.interval_ms > 0 && tp.tile_columns > 0 && tp.tile_rows > 0);
        assert!(!tp.sheet_urls.is_empty());
        let per = (tp.tile_columns * tp.tile_rows) as usize;
        assert_eq!(
            tp.sheet_urls.len(),
            (tp.thumbnail_count as usize).div_ceil(per),
            "one sheet per tile grid"
        );
    }
    if let Some(s) = p.play_session() {
        use crate::playback::SessionState;
        let st = |position_secs: f64| SessionState {
            position_secs,
            paused: false,
        };
        s.started(&ctx, &fx.playable, st(0.0)).await.unwrap();
        s.progressed(&ctx, &fx.playable, st(12.0)).await.unwrap();
        s.stopped(&ctx, &fx.playable, st(12.0)).await.unwrap();
    }
    let report = p.play_report(&ctx, &fx.playable).await.unwrap();
    if report.method == Some(crate::playback::PlayMethod::Transcode) {
        assert!(
            !report.reasons.is_empty(),
            "a transcode report must say why"
        );
    }
    if report.method == Some(crate::playback::PlayMethod::DirectPlay) {
        assert!(report.reasons.is_empty(), "direct play has no reasons");
    }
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
    for stream in &s {
        if let Some(c) = &stream.colour {
            if let Some(m) = &c.mastering {
                assert!(c.range.is_hdr(), "mastering data on an SDR stream");
                assert!(m.max_nits > m.min_nits, "mastering max must exceed min");
            }
            if let Some(l) = &c.light {
                assert!(c.range.is_hdr(), "light level on an SDR stream");
                assert!(l.max_content_nits > 0.0);
            }
        }
    }
    if let (Some(d), Some(sc)) = (p.details(), s[0].colour)
        && let Some(ic) = d.details(&ctx, &fx.playable).await.unwrap().item.colour
    {
        assert_eq!(ic.range, sc.range, "details and stream disagree on range");
    }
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

async fn live(p: &dyn Provider, fx: &Fixture) {
    let Some(l) = p.live() else { return };
    let ctx = Ctx::default();
    let channels = l.channels(&ctx).await.unwrap();
    assert!(!channels.is_empty(), "a live provider lists no channels");
    for ch in &channels {
        assert_eq!(ch.item.kind, MediaKind::Channel);
        assert_eq!(ch.item.id.provider, p.id());
        assert!(!ch.item.title.is_empty());
    }
    let Some(channel) = &fx.live_channel else {
        return;
    };
    let guide: Vec<Programme> = l.guide(&ctx, channel).await.unwrap();
    assert!(!guide.is_empty(), "no guide data for {channel}");
    for p in &guide {
        assert_eq!(&p.channel, channel);
        assert!(!p.title.is_empty());
        assert!(
            p.end_secs > p.start_secs,
            "programme {p:?} ends before it starts"
        );
    }
    let mut ordered = guide.clone();
    ordered.sort_by_key(|p| p.start_secs);
    assert_eq!(ordered, guide, "guide is not in start order");
}
