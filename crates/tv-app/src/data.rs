use std::sync::Arc;
use std::time::Duration;

use tv_core::demo::Demo;
use tv_core::media::{MediaId, MediaItem};
use tv_core::provider::{Ctx, Details, ProviderError, ProviderResult};
use tv_core::registry::{BadgedItem, Config, MemoryCredentials, MergedRow, Registry};

pub fn default_registry() -> Registry {
    let mut r = Registry::new();
    r.register_type(
        "demo",
        Arc::new(|c: &tv_core::registry::BuildContext<'_>| {
            Ok(Arc::new(Demo::with_id(&c.entry.id)) as Arc<dyn tv_core::provider::Provider>)
        }),
    );
    let cfg = Config::parse("[[provider]]\nid='demo'\ntype='demo'\nname='Demo library'\n").unwrap();
    r.build(&cfg, &MemoryCredentials::default());
    r
}

#[derive(Clone, Debug)]
pub enum RowState {
    Loading,
    Ready(Vec<BadgedItem>),
    Failed(ProviderError),
}

#[derive(Clone, Debug)]
pub struct HomeRow {
    pub merged: MergedRow,
    pub state: RowState,
}

pub struct Data {
    pub registry: Registry,
    pub timeout: Duration,
}

impl Data {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            timeout: Duration::from_secs(15),
        }
    }

    fn ctx(&self) -> Ctx {
        let mut c = Ctx::new(0);
        c.timeout = self.timeout;
        c
    }

    pub fn home_rows(&self) -> Vec<HomeRow> {
        let ctx = self.ctx();
        let merged = pollster::block_on(self.registry.merged_rows(&ctx));
        merged
            .into_iter()
            .map(|m| {
                let state = match pollster::block_on(self.registry.row_items(&ctx, &m, 40)) {
                    Ok(v) => RowState::Ready(v),
                    Err(e) => RowState::Failed(e),
                };
                HomeRow { merged: m, state }
            })
            .collect()
    }

    pub fn details(&self, id: &MediaId) -> ProviderResult<Details> {
        let p = self
            .registry
            .get(&id.provider)
            .ok_or(ProviderError::NotFound)?;
        let d = p.details().ok_or(ProviderError::Unsupported)?;
        pollster::block_on(d.details(&self.ctx(), id))
    }

    pub fn search(&self, q: &str) -> Vec<BadgedItem> {
        if q.trim().is_empty() {
            return Vec::new();
        }
        pollster::block_on(self.registry.search(&self.ctx(), q, 40))
    }

    pub fn first_stream_url(&self, id: &MediaId) -> ProviderResult<String> {
        let p = self
            .registry
            .get(&id.provider)
            .ok_or(ProviderError::NotFound)?;
        let pl = p.playable().ok_or(ProviderError::Unsupported)?;
        let s = pollster::block_on(pl.streams(&self.ctx(), id))?;
        s.into_iter()
            .next()
            .map(|s| s.url)
            .ok_or(ProviderError::NotFound)
    }
}

pub fn first_children_playable(children: &[MediaItem]) -> Option<&MediaItem> {
    children
        .iter()
        .find(|c| !c.watched && c.kind.is_playable())
        .or_else(|| children.iter().find(|c| c.kind.is_playable()))
}
