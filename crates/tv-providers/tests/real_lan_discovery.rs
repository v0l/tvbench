#![cfg(feature = "dlna")]

use std::time::Duration;

use tv_core::sources::Connector;
use tv_providers::jellyfin::Flavor;
use tv_providers::specs::{JellyfinConnector, jellyfin_spec};

#[test]
fn what_this_lan_offers() {
    if std::env::var("TVBENCH_LAN_PROOF").is_err() {
        eprintln!("skipped: TVBENCH_LAN_PROOF not set");
        return;
    }
    let s = tv_providers::dlna_scan::survey(tv_providers::dlna::SSDP_ADDR, Duration::from_secs(5));
    eprintln!("interfaces searched: {:?}", s.routes);
    eprintln!("answered: {}", s.answered);
    eprintln!("DLNA libraries: {:?}", s.libraries);
    eprintln!("Tuner (SAT>IP): {:?}", s.tuners);
    eprintln!("rejected: {:?}", s.rejected);
    assert!(s.libraries.iter().all(|d| d.name != "minisatip"));
    assert!(s.libraries.iter().all(|d| !d.name.contains("Marantz")));
    let c = JellyfinConnector {
        flavor: Flavor::Jellyfin,
        spec: jellyfin_spec(),
        device_id: "tvbench-lan-proof".into(),
    };
    let sweep = c.sweep().unwrap();
    for f in &sweep.found {
        eprintln!("Jellyfin: {} {}", f.label, f.detail);
    }
    eprintln!("Jellyfin routes tried: {:?}", sweep.routes);
    if let Ok(host) = std::env::var("TVBENCH_LAN_PROBE") {
        let p = c.probe(&host).unwrap();
        eprintln!(
            "probe {host}: {:?} {:?} {:?}",
            p.found, p.rejected, p.routes
        );
    }
    let t = tv_providers::tuner::connector::TunerConnector::default();
    let found = t.discover().unwrap();
    eprintln!(
        "Tuner card list: {:?}",
        found
            .iter()
            .map(|f| (&f.label, &f.detail))
            .collect::<Vec<_>>()
    );
}
