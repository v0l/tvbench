use tv_core::sources::Connector;
use tv_providers::jellyfin::Flavor;
use tv_providers::specs::{JellyfinConnector, jellyfin_spec};

#[test]
fn a_real_jellyfin_on_the_lan_answers_the_broadcast() {
    let Some(expect) = std::env::var("TVBENCH_LAN_JELLYFIN")
        .ok()
        .filter(|v| !v.is_empty())
    else {
        eprintln!("skipped: TVBENCH_LAN_JELLYFIN not set");
        return;
    };
    let c = JellyfinConnector {
        flavor: Flavor::Jellyfin,
        spec: jellyfin_spec(),
        device_id: "tvbench-lan-test".into(),
    };
    let found = c.discover().unwrap();
    eprintln!("found: {found:?}");
    assert!(
        found.iter().any(|f| f.detail.contains(&expect)),
        "{found:?}"
    );
}
