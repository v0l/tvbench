use std::path::PathBuf;
use std::sync::Arc;

use tv_core::setup::fakes::FakeNetwork;
use tv_core::setup::machine::EditorFactory;
use tv_core::setup::runner::Connectors;
use tv_core::setup::{Network, Runner, store};
use tv_core::sources::{Book, ConfigSpec, Editor};

use crate::config::config_dir;
use crate::view_sources::{connectors_of, specs_of};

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

pub fn mark_to(dir: PathBuf) -> tv_core::setup::runner::MarkFn {
    Arc::new(move || store::mark_done(&dir))
}

pub fn runner(net: Arc<dyn Network>, connectors: Connectors, dir: PathBuf) -> Runner {
    Runner::new(net, connectors, mark_to(dir))
}

pub fn book_at(dir: PathBuf) -> Book {
    let creds = tv_core::store::credentials_at(&dir);
    Book::on_disk(dir, creds)
}

pub fn factory(specs: Vec<ConfigSpec>, connectors: Connectors, dir: PathBuf) -> EditorFactory {
    Arc::new(move || Editor::add(specs.clone(), connectors.clone(), book_at(dir.clone())))
}

#[cfg(feature = "os")]
struct LateWired {
    up_at: std::time::Instant,
    wifi: FakeNetwork,
}

#[cfg(feature = "os")]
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

#[cfg(feature = "os")]
fn late_wired(var: &str) -> Option<Arc<dyn Network>> {
    let secs: u64 = var.strip_prefix("fake-late-wired:")?.parse().ok()?;
    Some(Arc::new(LateWired {
        up_at: std::time::Instant::now() + std::time::Duration::from_secs(secs),
        wifi: FakeNetwork::wireless("hunter2"),
    }))
}

pub fn system_network() -> Arc<dyn Network> {
    #[cfg(feature = "os")]
    return Arc::new(crate::setup_net::NmcliNetwork::system());
    #[cfg(all(not(feature = "os"), any(feature = "ios", feature = "android")))]
    return Arc::new(FakeNetwork::wired());
    #[cfg(all(not(feature = "os"), not(any(feature = "ios", feature = "android"))))]
    Arc::new(crate::sys_link::SysLinkNetwork::new())
}

pub fn production_parts() -> (Runner, EditorFactory) {
    let registry = crate::data::base_registry();
    let specs = specs_of(&registry);
    let connectors = connectors_of(&registry);
    let setup_net = std::env::var("TVBENCH_SETUP_NETWORK").unwrap_or_default();
    let net: Arc<dyn Network> = match setup_net.as_str() {
        #[cfg(feature = "os")]
        "fake-wifi" => Arc::new(FakeNetwork::wireless("hunter2")),
        "fake-wired" => Arc::new(FakeNetwork::wired()),
        #[cfg(feature = "os")]
        other => late_wired(other).unwrap_or_else(system_network),
        #[cfg(not(feature = "os"))]
        _ => system_network(),
    };
    let dir = config_dir();
    (
        runner(net, connectors.clone(), dir.clone()),
        factory(specs, connectors, dir),
    )
}

pub fn needed() -> bool {
    std::env::var("TVBENCH_SKIP_SETUP").is_err() && !store::is_configured(&config_dir())
}
