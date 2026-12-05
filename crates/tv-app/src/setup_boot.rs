use std::path::PathBuf;
use std::sync::Arc;

use tv_core::registry::CredentialStore;
use tv_core::setup::fakes::FakeNetwork;
use tv_core::setup::runner::SaveFn;
use tv_core::setup::{Network, Runner, ServerApi, store};
use tv_providers::jellyfin_setup::JellyfinSetup;

use crate::config::{FileCredentials, config_dir};

pub fn device_id() -> String {
    let id = std::fs::read_to_string("/etc/machine-id")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if id.is_empty() {
        "tvbench-box".into()
    } else {
        format!("tvbench-{}", &id[..id.len().min(12)])
    }
}

pub fn save_to(dir: PathBuf) -> SaveFn {
    Arc::new(move |server, session| {
        let creds = FileCredentials::open(dir.join("credentials.json"));
        store::remember(&dir, server, session, &creds as &dyn CredentialStore)
    })
}

pub fn runner(net: Arc<dyn Network>, api: Arc<dyn ServerApi>, dir: PathBuf) -> Runner {
    Runner::new(net, api, save_to(dir))
}

pub fn production_runner() -> Runner {
    let device = device_id();
    let api = match std::env::var("TVBENCH_DISCOVERY_TARGET")
        .ok()
        .and_then(|t| t.parse().ok())
    {
        Some(target) => JellyfinSetup::with_broadcast(&device, target),
        None => JellyfinSetup::new(&device),
    };
    let net: Arc<dyn Network> = match std::env::var("TVBENCH_SETUP_NETWORK").as_deref() {
        Ok("fake-wifi") => Arc::new(FakeNetwork::wireless("hunter2")),
        Ok("fake-wired") => Arc::new(FakeNetwork::wired()),
        _ => Arc::new(crate::setup_net::NmcliNetwork),
    };
    runner(net, Arc::new(api), config_dir())
}

pub fn needed() -> bool {
    std::env::var("TVBENCH_SKIP_SETUP").is_err() && !store::is_configured(&config_dir())
}
