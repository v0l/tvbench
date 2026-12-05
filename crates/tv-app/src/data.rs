use std::sync::Arc;
use std::time::Duration;

use tv_core::demo::Demo;
use tv_core::media::{MediaId, MediaItem};
use tv_core::provider::{Ctx, Details, Provider, ProviderError, ProviderResult};
use tv_core::registry::{
    BadgedItem, Config, CredentialStore, MemoryCredentials, MergedRow, Registry,
};

use crate::config::{FileCredentials, config_dir};

pub fn base_registry() -> Registry {
    let mut r = Registry::new();
    r.register_type(
        "demo",
        Arc::new(|c: &tv_core::registry::BuildContext<'_>| {
            Ok(Arc::new(Demo::with_id(&c.entry.id)) as Arc<dyn Provider>)
        }),
    );
    tv_providers::register_all(&mut r);
    r
}

pub fn default_registry() -> Registry {
    let mut r = base_registry();
    let cfg = Config::parse("[[provider]]\nid='demo'\ntype='demo'\nname='Demo library'\n").unwrap();
    r.build(&cfg, &MemoryCredentials::default());
    r
}

pub fn registry_from_config_dir() -> (Registry, Vec<(String, ProviderError)>) {
    let dir = config_dir();
    let mut r = base_registry();
    let text = std::fs::read_to_string(dir.join("providers.toml")).unwrap_or_default();
    let cfg = match Config::parse(&text) {
        Ok(c) if !c.providers.is_empty() => c,
        Ok(_) | Err(_) => {
            return (default_registry(), Vec::new());
        }
    };
    let creds = FileCredentials::open(dir.join("credentials.json"));
    let failures = r.build(&cfg, &creds as &dyn CredentialStore);
    (r, failures)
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
    pub failures: Vec<(String, ProviderError)>,
}

impl Data {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            timeout: Duration::from_secs(15),
            failures: Vec::new(),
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

    pub fn diagnose(&self) -> Vec<(String, ProviderError)> {
        pollster::block_on(self.registry.diagnose(&self.ctx()))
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

    pub fn first_stream(&self, id: &MediaId) -> ProviderResult<tv_core::media::Stream> {
        let p = self
            .registry
            .get(&id.provider)
            .ok_or(ProviderError::NotFound)?;
        let pl = p.playable().ok_or(ProviderError::Unsupported)?;
        pollster::block_on(pl.streams(&self.ctx(), id))?
            .into_iter()
            .next()
            .ok_or(ProviderError::NotFound)
    }

    pub fn first_stream_url(&self, id: &MediaId) -> ProviderResult<String> {
        self.first_stream(id).map(|s| s.url)
    }

    pub fn report(&self, id: &MediaId, position_secs: u32, finished: bool) -> ProviderResult<()> {
        let p = self
            .registry
            .get(&id.provider)
            .ok_or(ProviderError::NotFound)?;
        let pr = p.progress().ok_or(ProviderError::Unsupported)?;
        pollster::block_on(pr.report(
            &self.ctx(),
            id,
            tv_core::provider::ProgressReport {
                position_secs,
                finished,
            },
        ))
    }
}

pub fn first_children_playable(children: &[MediaItem]) -> Option<&MediaItem> {
    children
        .iter()
        .find(|c| !c.watched && c.kind.is_playable())
        .or_else(|| children.iter().find(|c| c.kind.is_playable()))
}
