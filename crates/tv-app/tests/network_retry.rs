use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use async_trait::async_trait;
use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::Data;
use tv_core::demo::Demo;
use tv_core::network::{NetworkState, NetworkStatus, NoNetwork, SharedProbe};
use tv_core::provider::{
    AuthState, Browse, Capability, Ctx, Health, HomeRow, Page, PageRequest, Provider,
    ProviderError, ProviderResult, Section,
};
use tv_core::registry::{ProviderEntry, Registry};

struct Flaky {
    inner: Demo,
    up: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
    error: ProviderError,
}

impl Flaky {
    fn gate(&self) -> ProviderResult<()> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.up.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(self.error.clone())
        }
    }
}

#[async_trait]
impl Provider for Flaky {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn display_name(&self) -> &str {
        "Flaky"
    }
    fn capabilities(&self) -> Vec<Capability> {
        vec![Capability::Browse]
    }
    fn auth_state(&self) -> AuthState {
        AuthState::NotRequired
    }
    async fn health(&self, ctx: &Ctx) -> ProviderResult<Health> {
        self.gate()?;
        self.inner.health(ctx).await
    }
    fn browse(&self) -> Option<&dyn Browse> {
        Some(self)
    }
}

#[async_trait]
impl Browse for Flaky {
    async fn sections(&self, ctx: &Ctx) -> ProviderResult<Vec<Section>> {
        self.gate()?;
        self.inner.sections(ctx).await
    }
    async fn section_items(
        &self,
        ctx: &Ctx,
        section: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<tv_core::media::MediaItem>> {
        self.gate()?;
        self.inner.section_items(ctx, section, page).await
    }
    async fn home_rows(&self, ctx: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        self.gate()?;
        self.inner.home_rows(ctx).await
    }
    async fn row_items(
        &self,
        ctx: &Ctx,
        row: &str,
        page: PageRequest,
    ) -> ProviderResult<Page<tv_core::media::MediaItem>> {
        self.gate()?;
        self.inner.row_items(ctx, row, page).await
    }
}

struct Rig {
    app: App,
    probe: SharedProbe,
    server_up: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}

fn rig(net: NetworkState, server_up: bool, error: ProviderError) -> Rig {
    let up = Arc::new(AtomicBool::new(server_up));
    let calls = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::new();
    registry.add_instance(
        ProviderEntry {
            id: "jf".into(),
            kind: "demo".into(),
            enabled: true,
            name: Some("Jelly".into()),
            url: Some("http://jelly.lan:8096/".into()),
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(Flaky {
            inner: Demo::with_id("jf"),
            up: up.clone(),
            calls: calls.clone(),
            error,
        }),
    );
    let mut data = Data::new(registry);
    data.timeout = std::time::Duration::from_secs(15);
    let mut app = App::with_data(data);
    let probe = SharedProbe::new(net);
    app.set_network_probe(Box::new(probe.clone()));
    Rig {
        app,
        probe,
        server_up: up,
        calls,
    }
}

fn unplugged() -> NetworkState {
    let mut s = NetworkState::up();
    s.ifaces[0].carrier = false;
    s.ifaces[0].up = false;
    s.addresses.clear();
    s.default_via.clear();
    s
}

fn run(app: &mut App, secs: f32) {
    let mut t = 0.0;
    while t < secs {
        app.step(1.0 / 60.0);
        t += 1.0 / 60.0;
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn run_until(app: &mut App, what: &str, secs: f32, f: impl Fn(&App) -> bool) {
    let mut t = 0.0;
    while !f(app) {
        assert!(t < secs, "not within {secs}s: {what}");
        app.step(1.0 / 60.0);
        t += 1.0 / 60.0;
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn a_launcher_started_before_the_network_loads_home_by_itself_when_it_comes_up() {
    let mut r = rig(unplugged(), false, ProviderError::Timeout);
    run_until(&mut r.app, "empty home", 3.0, |a| a.home_is_empty());
    assert_eq!(
        r.app.network_status(),
        NetworkStatus::Down(NoNetwork::CableUnplugged)
    );
    let problems = r.app.home_problems();
    assert!(
        problems.iter().all(|p| p.contains("No network")),
        "{problems:?}"
    );
    assert!(!problems.is_empty());

    let before = r.calls.load(Ordering::SeqCst);
    run(&mut r.app, 60.0);
    assert_eq!(
        r.calls.load(Ordering::SeqCst),
        before,
        "no hammering while down"
    );

    r.probe.set(NetworkState::up());
    r.server_up.store(true, Ordering::SeqCst);
    let mut t = 0.0;
    while r.app.home_is_empty() || r.app.home_is_loading() {
        assert!(t < 3.0, "home did not load within one poll round plus load");
        r.app.step(1.0 / 60.0);
        t += 1.0 / 60.0;
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!r.app.home_is_empty());
    assert!(r.app.home_problems().is_empty());
}

#[test]
fn focus_is_kept_when_the_sources_reload_after_the_network_returns() {
    let mut r = rig(NetworkState::up(), true, ProviderError::Timeout);
    r.app.wait_loaded();
    r.app.settle(0.5);
    r.app.press(Key::Down);
    r.app.press(Key::Down);
    r.app.settle(0.5);
    let focus = r.app.focused();
    r.probe.set(unplugged());
    r.server_up.store(false, Ordering::SeqCst);
    run(&mut r.app, 2.0);
    r.probe.set(NetworkState::up());
    r.server_up.store(true, Ordering::SeqCst);
    run(&mut r.app, 3.0);
    assert!(!r.app.home_is_empty());
    assert_eq!(r.app.focused(), focus);
}

#[test]
fn a_server_that_is_really_down_is_retried_with_growing_waits_and_names_the_host() {
    let mut r = rig(NetworkState::up(), false, ProviderError::Refused);
    run_until(&mut r.app, "empty home", 3.0, |a| a.home_is_empty());
    let problems = r.app.home_problems();
    assert!(
        problems
            .iter()
            .any(|p| p.contains("Cannot reach jelly.lan:8096, connection refused")),
        "{problems:?}"
    );
    assert!(r.app.retry_waiting());
    let calls = r.calls.load(Ordering::SeqCst);
    run(&mut r.app, 10.0);
    assert_eq!(
        r.calls.load(Ordering::SeqCst),
        calls,
        "waits for the timeout first"
    );
    r.server_up.store(true, Ordering::SeqCst);
    run_until(&mut r.app, "retry loads home", 20.0, |a| {
        !a.home_is_empty() && !a.home_is_loading()
    });
}

#[test]
fn select_on_the_empty_home_retries_at_once() {
    let mut r = rig(NetworkState::up(), false, ProviderError::Refused);
    run_until(&mut r.app, "empty home", 3.0, |a| a.home_is_empty());
    r.server_up.store(true, Ordering::SeqCst);
    r.app.press(Key::Select);
    run_until(&mut r.app, "home", 3.0, |a| {
        !a.home_is_empty() && !a.home_is_loading()
    });
}

#[test]
fn the_monitor_reads_once_a_second_while_the_app_runs() {
    let mut r = rig(NetworkState::up(), true, ProviderError::Timeout);
    r.app.wait_loaded();
    let start = r.probe.reads();
    let mut t = 0.0;
    while t < 10.0 {
        r.app.step(1.0 / 60.0);
        t += 1.0 / 60.0;
    }
    let reads = r.probe.reads() - start;
    assert!((9..=11).contains(&reads), "{reads}");
}
