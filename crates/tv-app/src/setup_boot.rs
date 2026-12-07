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

struct LateWired {
    up_at: std::time::Instant,
    wifi: FakeNetwork,
}

impl Network for LateWired {
    fn has_ethernet(&self) -> bool {
        std::time::Instant::now() >= self.up_at
    }

    fn scan(&self) -> Result<Vec<tv_core::setup::WifiNetwork>, String> {
        self.wifi.scan()
    }

    fn connect(&self, ssid: &str, password: Option<&str>) -> Result<(), String> {
        self.wifi.connect(ssid, password)
    }
}

fn late_wired(var: &str) -> Option<Arc<dyn Network>> {
    let secs: u64 = var.strip_prefix("fake-late-wired:")?.parse().ok()?;
    Some(Arc::new(LateWired {
        up_at: std::time::Instant::now() + std::time::Duration::from_secs(secs),
        wifi: FakeNetwork::wireless("hunter2"),
    }))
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
    let setup_net = std::env::var("TVBENCH_SETUP_NETWORK").unwrap_or_default();
    let net: Arc<dyn Network> = match setup_net.as_str() {
        "fake-wifi" => Arc::new(FakeNetwork::wireless("hunter2")),
        "fake-wired" => Arc::new(FakeNetwork::wired()),
        other => late_wired(other).unwrap_or_else(|| Arc::new(crate::setup_net::NmcliNetwork)),
    };
    runner(net, Arc::new(api), config_dir())
}

pub fn needed() -> bool {
    std::env::var("TVBENCH_SKIP_SETUP").is_err() && !store::is_configured(&config_dir())
}
