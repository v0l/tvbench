use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::media::{Channel, MediaId, MediaItem, MediaKind, Programme, Stream};

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum ProviderError {
    #[error("sign in required")]
    Unauthorised,
    #[error("server unreachable")]
    Offline,
    #[error("not found")]
    NotFound,
    #[error("too many requests")]
    RateLimited { retry_after_secs: Option<u32> },
    #[error("not supported by this provider")]
    Unsupported,
    #[error("cancelled")]
    Cancelled,
    #[error("timed out")]
    Timeout,
    #[error("name not found")]
    NameNotFound,
    #[error("connection refused")]
    Refused,
    #[error("{0}")]
    Other(String),
}

pub type ProviderResult<T> = Result<T, ProviderError>;

#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub fn check(&self) -> ProviderResult<()> {
        if self.is_cancelled() {
            Err(ProviderError::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ctx {
    pub request_id: u64,
    pub cancel: CancelToken,
    pub timeout: Duration,
}

impl Ctx {
    pub fn new(request_id: u64) -> Self {
        Self {
            request_id,
            cancel: CancelToken::new(),
            timeout: Duration::from_secs(15),
        }
    }
}

impl Default for Ctx {
    fn default() -> Self {
        Self::new(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Browse,
    Search,
    Details,
    Playable,
    Progress,
    Live,
    Tracks,
    Chapters,
    Quality,
    Segments,
    Trickplay,
    PlaySession,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    SignedIn,
    SignedOut,
    NotRequired,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Ok,
    Degraded,
    Down,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub title: String,
    pub kind: MediaKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowRole {
    ContinueWatching,
    NextUp,
    Latest,
    Collection,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeRow {
    pub id: String,
    pub title: String,
    pub role: RowRole,
    pub kind: MediaKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageRequest {
    pub cursor: Option<String>,
    pub limit: usize,
}

impl PageRequest {
    pub fn first(limit: usize) -> Self {
        Self {
            cursor: None,
            limit,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: Option<usize>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub item: MediaItem,
    pub children: Vec<MediaItem>,
    pub similar: Vec<MediaItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgressReport {
    pub position_secs: u32,
    pub finished: bool,
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &str;
    fn display_name(&self) -> &str;
    fn icon(&self) -> &str {
        "source"
    }
    fn capabilities(&self) -> Vec<Capability>;
    fn auth_state(&self) -> AuthState {
        AuthState::NotRequired
    }
    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health>;

    async fn play_report(
        &self,
        _ctx: &Ctx,
        _id: &MediaId,
    ) -> ProviderResult<crate::playback::PlayReport> {
        Ok(crate::playback::PlayReport::unknown())
    }

    async fn signal(
        &self,
        _ctx: &Ctx,
        _id: &MediaId,
    ) -> ProviderResult<Option<crate::media::SignalReading>> {
        Ok(None)
    }

    async fn frontends(&self, _ctx: &Ctx) -> ProviderResult<Vec<crate::media::FrontendRow>> {
        Ok(Vec::new())
    }
    fn browse(&self) -> Option<&dyn Browse> {
        None
    }
    fn search(&self) -> Option<&dyn Search> {
        None
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        None
    }
    fn playable(&self) -> Option<&dyn Playable> {
        None
    }
    fn progress(&self) -> Option<&dyn Progress> {
        None
    }
    fn live(&self) -> Option<&dyn Live> {
        None
    }
    fn tracks(&self) -> Option<&dyn crate::playback::Tracks> {
        None
    }
    fn chapters(&self) -> Option<&dyn crate::playback::Chapters> {
        None
    }
    fn quality(&self) -> Option<&dyn crate::playback::Quality> {
        None
    }
    fn segments(&self) -> Option<&dyn crate::playback::Segments> {
        None
    }
    fn trickplay(&self) -> Option<&dyn crate::playback::TrickplayCap> {
        None
    }
    fn play_session(&self) -> Option<&dyn crate::playback::PlaySession> {
        None
    }
}

#[async_trait]
pub trait Browse: Send + Sync {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>>;
    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>>;
    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>>;
    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>>;
}

#[async_trait]
pub trait Search: Send + Sync {
    async fn search(
        &self,
        ctx: &Ctx,
        query: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<MediaItem>>;

    async fn names(&self, _ctx: &Ctx) -> Vec<String> {
        Vec::new()
    }
}

#[async_trait]
pub trait DetailsCap: Send + Sync {
    async fn details(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Details>;
}

#[async_trait]
pub trait Playable: Send + Sync {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>>;
}

#[async_trait]
pub trait Progress: Send + Sync {
    async fn report(&self, ctx: &Ctx, id: &MediaId, report: ProgressReport) -> ProviderResult<()>;
    async fn set_watched(&self, ctx: &Ctx, id: &MediaId, watched: bool) -> ProviderResult<()>;
    async fn set_favourite(&self, ctx: &Ctx, id: &MediaId, favourite: bool) -> ProviderResult<()>;
}

#[async_trait]
pub trait Live: Send + Sync {
    async fn channels(&self, ctx: &Ctx) -> ProviderResult<Vec<Channel>>;
    async fn guide(&self, ctx: &Ctx, channel: &MediaId) -> ProviderResult<Vec<Programme>>;

    async fn guides(
        &self,
        ctx: &Ctx,
        channels: &[MediaId],
    ) -> ProviderResult<Vec<(MediaId, Vec<Programme>)>> {
        let mut out = Vec::with_capacity(channels.len());
        for c in channels {
            ctx.cancel.check()?;
            out.push((c.clone(), self.guide(ctx, c).await.unwrap_or_default()));
        }
        Ok(out)
    }

    async fn refresh_guide(&self, _ctx: &Ctx, _first: &[MediaId]) -> ProviderResult<String> {
        Err(ProviderError::Unsupported)
    }

    async fn set_channel_favourite(
        &self,
        _ctx: &Ctx,
        _id: &MediaId,
        _favourite: bool,
    ) -> ProviderResult<()> {
        Err(ProviderError::Unsupported)
    }

    async fn background_guide_step(
        &self,
        _ctx: &Ctx,
        _first: &[MediaId],
    ) -> ProviderResult<GuideProgress> {
        Err(ProviderError::Unsupported)
    }

    async fn now_next_here(&self, _ctx: &Ctx, _id: &MediaId) -> ProviderResult<usize> {
        Err(ProviderError::Unsupported)
    }

    fn clock_offset_minutes(&self) -> Option<i32> {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuideProgress {
    #[serde(default)]
    pub done: usize,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub complete: bool,
    #[serde(default)]
    pub last_complete: Option<i64>,
    #[serde(default)]
    pub events_read: usize,
    #[serde(default)]
    pub next_services: Vec<String>,
}
