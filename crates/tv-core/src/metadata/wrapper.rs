use std::sync::Arc;

use async_trait::async_trait;

use super::enricher::{Enricher, ShowRef};
use super::service::Mode;
use crate::media::{MediaId, MediaItem, MediaKind};
use crate::provider::*;

pub struct Enriched {
    inner: Arc<dyn Provider>,
    enricher: Enricher,
}

impl Enriched {
    pub fn wrap(inner: Arc<dyn Provider>, enricher: Enricher) -> Arc<dyn Provider> {
        Arc::new(Enriched { inner, enricher })
    }

    fn mode(&self) -> Mode {
        self.enricher.mode(self.inner.id())
    }

    fn cache_only(&self, page: &mut Page<MediaItem>) {
        if self.mode() == Mode::Off {
            return;
        }
        for item in &mut page.items {
            self.enricher.enrich(self.inner.id(), item, None, false);
        }
    }

    async fn show_of(&self, ctx: &Ctx, item: &MediaItem) -> Option<ShowRef> {
        let show: MediaItem = match item.kind {
            MediaKind::Show | MediaKind::Anime => item.clone(),
            _ => {
                let mut cur = item.parent.clone()?;
                let d = self.inner.details()?;
                for _ in 0..3 {
                    let parent = d.details(ctx, &cur).await.ok()?.item;
                    if matches!(parent.kind, MediaKind::Show | MediaKind::Anime) {
                        return Some(ShowRef {
                            key: parent.id.to_string(),
                            title: parent.title.clone(),
                            year: parent.year,
                        });
                    }
                    cur = parent.parent?;
                }
                return None;
            }
        };
        Some(ShowRef {
            key: show.id.to_string(),
            title: show.title.clone(),
            year: show.year,
        })
    }

    pub fn enricher(&self) -> &Enricher {
        &self.enricher
    }
}

#[async_trait]
impl Browse for Enriched {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        self.inner
            .browse()
            .ok_or(ProviderError::Unsupported)?
            .sections(ctx)
            .await
    }

    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let b = self.inner.browse().ok_or(ProviderError::Unsupported)?;
        let mut p = b.section_items(ctx, section, page).await?;
        self.cache_only(&mut p);
        Ok(p)
    }

    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        self.inner
            .browse()
            .ok_or(ProviderError::Unsupported)?
            .home_rows(ctx)
            .await
    }

    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let b = self.inner.browse().ok_or(ProviderError::Unsupported)?;
        let mut p = b.row_items(ctx, row, page).await?;
        self.cache_only(&mut p);
        Ok(p)
    }
}

#[async_trait]
impl Search for Enriched {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let s = self.inner.search().ok_or(ProviderError::Unsupported)?;
        let mut p = s.search(ctx, query, page).await?;
        self.cache_only(&mut p);
        Ok(p)
    }

    async fn names(&self, ctx: &Ctx) -> Vec<String> {
        match self.inner.search() {
            Some(s) => s.names(ctx).await,
            None => Vec::new(),
        }
    }
}

#[async_trait]
impl DetailsCap for Enriched {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let mut d = self
            .inner
            .details()
            .ok_or(ProviderError::Unsupported)?
            .details(ctx, id)
            .await?;
        if self.mode() == Mode::Off {
            return Ok(d);
        }
        let source = self.inner.id().to_string();
        let show = self.show_of(ctx, &d.item).await;
        self.enricher
            .enrich(&source, &mut d.item, show.as_ref(), true);
        for c in &mut d.children {
            self.enricher.enrich(&source, c, show.as_ref(), false);
        }
        Ok(d)
    }
}

#[async_trait]
impl Provider for Enriched {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn display_name(&self) -> &str {
        self.inner.display_name()
    }
    fn icon(&self) -> &str {
        self.inner.icon()
    }
    fn capabilities(&self) -> Vec<Capability> {
        self.inner.capabilities()
    }
    fn auth_state(&self) -> AuthState {
        self.inner.auth_state()
    }
    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        self.inner.health(ctx).await
    }
    async fn play_report(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<crate::playback::PlayReport> {
        self.inner.play_report(ctx, id).await
    }
    async fn signal(
        &self,
        ctx: &Ctx,
        id: &MediaId,
    ) -> ProviderResult<Option<crate::media::SignalReading>> {
        self.inner.signal(ctx, id).await
    }
    async fn frontends(&self, ctx: &Ctx) -> ProviderResult<Vec<crate::media::FrontendRow>> {
        self.inner.frontends(ctx).await
    }
    fn browse(&self) -> Option<&dyn Browse> {
        self.inner.browse().map(|_| self as &dyn Browse)
    }
    fn search(&self) -> Option<&dyn Search> {
        self.inner.search().map(|_| self as &dyn Search)
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        self.inner.details().map(|_| self as &dyn DetailsCap)
    }
    fn playable(&self) -> Option<&dyn Playable> {
        self.inner.playable()
    }
    fn progress(&self) -> Option<&dyn Progress> {
        self.inner.progress()
    }
    fn live(&self) -> Option<&dyn Live> {
        self.inner.live()
    }
    fn tracks(&self) -> Option<&dyn crate::playback::Tracks> {
        self.inner.tracks()
    }
    fn chapters(&self) -> Option<&dyn crate::playback::Chapters> {
        self.inner.chapters()
    }
    fn quality(&self) -> Option<&dyn crate::playback::Quality> {
        self.inner.quality()
    }
    fn segments(&self) -> Option<&dyn crate::playback::Segments> {
        self.inner.segments()
    }
    fn trickplay(&self) -> Option<&dyn crate::playback::TrickplayCap> {
        self.inner.trickplay()
    }
    fn play_session(&self) -> Option<&dyn crate::playback::PlaySession> {
        self.inner.play_session()
    }
}
