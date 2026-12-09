#![cfg(feature = "dlna")]

mod common;

use common::{Response, serve};
use tv_providers::probe::sweep_for;

#[test]
fn an_address_with_a_port_says_what_answers_there() {
    let jelly = serve(|r| {
        if r.path == "/System/Info/Public" {
            Response::json(
                r#"{"ServerName":"Den","Version":"10.9.1","ProductName":"Jellyfin Server","Id":"a"}"#,
            )
        } else {
            Response::status(404)
        }
    });
    let address = jelly.base.trim_start_matches("http://").to_string();
    let as_jellyfin = sweep_for(&address, "jellyfin");
    assert_eq!(as_jellyfin.found.len(), 1);
    assert_eq!(as_jellyfin.found[0].label, "Den");
    assert_eq!(as_jellyfin.found[0].values["url"], jelly.base);

    let as_dlna = sweep_for(&address, "dlna");
    assert!(as_dlna.found.is_empty());
    assert!(
        as_dlna.rejected[0].contains("a Jellyfin server, add it as Jellyfin"),
        "{:?}",
        as_dlna.rejected
    );
}

#[test]
fn a_silent_address_finds_nothing_and_lists_the_ports_tried() {
    let s = sweep_for("127.0.0.1:1", "jellyfin");
    assert!(s.found.is_empty());
    assert_eq!(s.routes, ["ports 1"]);
}

#[test]
fn a_upnp_description_at_an_address_is_vetted_as_dlna() {
    let upnp = serve(|r| {
        if r.path == "/rootDesc.xml" {
            Response::xml(include_str!("fixtures/dlna/minisatip.xml"))
        } else {
            Response::status(404)
        }
    });
    let address = upnp.base.trim_start_matches("http://").to_string();
    let s = sweep_for(&address, "dlna");
    assert!(s.found.is_empty(), "a tuner is not a DLNA library");
}
