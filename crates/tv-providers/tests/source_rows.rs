use std::sync::Arc;

use tv_core::registry::{Config, MemoryCredentials, Registry};
use tv_core::sources::editor::{Editor, Event, PickItem, Row};
use tv_core::sources::{Book, Library};

const TAIL: &[&str] = &[
    "Reset to defaults",
    "Test connection",
    "Add source",
    "Cancel",
];
const COMMON: &[&str] = &["Id", "Display name"];
const ENABLED: &str = "Enabled";
const MEDIA_OPTIONS: &[&str] = &[
    "Default quality cap",
    "Preferred audio language",
    "Preferred subtitle language",
    "Direct play",
    "Allow transcoded playback",
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Nothing,
    Typed,
    Picked,
    SignedIn,
}

struct Case {
    kind: &'static str,
    preset: &'static [(&'static str, &'static str)],
    state: State,
    rows: Vec<&'static str>,
}

fn registry() -> Registry {
    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    r
}

fn editor(r: &Registry) -> Editor {
    let specs = r.types().into_iter().cloned().collect();
    let connectors = r
        .types()
        .into_iter()
        .filter_map(|s| r.connector(s.kind).map(|c| (s.kind, c)))
        .collect();
    let book = Book::in_memory(Config::default(), Arc::new(MemoryCredentials::default()));
    Editor::add(specs, connectors, book)
}

fn form(r: &Registry, kind: &str, preset: &[(&str, &str)], state: State) -> Vec<String> {
    let mut ed = editor(r);
    let at = ed.types().iter().position(|t| t.kind == kind).unwrap();
    let card = ed
        .pick_items()
        .iter()
        .position(|i| *i == PickItem::Type(at))
        .unwrap();
    ed.handle(Event::Highlight(card));
    ed.handle(Event::Key(glass_bench_core::focus::Key::Select));
    for (k, v) in preset {
        ed.values.insert((*k).into(), (*v).into());
    }
    let address = match kind {
        "local_folder" => ("path", "/srv/media"),
        "remote" => ("path", "/usr/bin/true"),
        "dlna" => ("url", "http://10.0.0.5:8200/desc.xml"),
        "tuner" if preset.contains(&("backend", "dvb")) => ("adapter", "0"),
        _ => ("url", "http://10.0.0.5:8096"),
    };
    match state {
        State::Nothing => {}
        State::Typed | State::Picked => {
            ed.values.insert(address.0.into(), address.1.into());
        }
        State::SignedIn => {
            ed.values.insert(address.0.into(), address.1.into());
            ed.values.insert("credential".into(), "u1:tok".into());
            ed.signed_in = Some("ada".into());
            ed.libraries = vec![Library {
                id: "1".into(),
                name: "Movies".into(),
            }];
        }
    }
    ed.rows().into_iter().map(|r| r.label).collect()
}

fn with(parts: &[&[&'static str]]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = COMMON.to_vec();
    for p in parts {
        v.extend_from_slice(p);
    }
    v
}

fn table() -> Vec<Case> {
    let mut out = Vec::new();
    let all = [State::Nothing, State::Typed, State::Picked];
    let media = |addr: &'static str, signs: &'static [&'static str], state: State| {
        let mut rows = with(&[&[addr], MEDIA_OPTIONS, &[ENABLED]]);
        if state == State::SignedIn {
            rows.extend(["Account", "Sign out", "Show Movies on Home"]);
        } else {
            rows.extend_from_slice(signs);
        }
        rows
    };
    for state in [State::Nothing, State::Typed, State::Picked, State::SignedIn] {
        out.push(Case {
            kind: "jellyfin",
            preset: &[],
            state,
            rows: media(
                "Server address",
                &["Sign in with Quick Connect", "Sign in with a password"],
                state,
            ),
        });
        out.push(Case {
            kind: "emby",
            preset: &[],
            state,
            rows: media("Server address", &["Sign in with a password"], state),
        });
    }
    for state in all {
        out.push(Case {
            kind: "dlna",
            preset: &[],
            state,
            rows: with(&[&["Device description address", "Start container", ENABLED]]),
        });
        out.push(Case {
            kind: "local_folder",
            preset: &[],
            state,
            rows: with(&[&[
                "Folder",
                "Include sub folders",
                "Sidecar files",
                ENABLED,
                "Scan now",
            ]]),
        });
        out.push(Case {
            kind: "radio",
            preset: &[],
            state,
            rows: with(&[&[
                "Station list file",
                "Radio-browser server",
                "Country filter",
                "Language filter",
                "New station name",
                "New station stream address",
                ENABLED,
                "Add the station to the list",
            ]]),
        });
        out.push(Case {
            kind: "iptv",
            preset: &[],
            state,
            rows: with(&[&["Playlist", "Guide", ENABLED]]),
        });
        out.push(Case {
            kind: "nostr_live",
            preset: &[],
            state,
            rows: with(&[&["Relays", "Show sensitive streams", ENABLED]]),
        });
        #[cfg(unix)]
        out.push(Case {
            kind: "remote",
            preset: &[],
            state,
            rows: with(&[&["Program", "Arguments", ENABLED, "Restart the program"]]),
        });
        out.push(Case {
            kind: "tuner",
            preset: &[],
            state,
            rows: with(&[&[
                "Tuner type",
                "Tuner address",
                "Network to scan",
                "Guide override",
                ENABLED,
                "Scan for channels",
            ]]),
        });
        out.push(Case {
            kind: "tuner",
            preset: &[("plan", "astra-28.2e")],
            state,
            rows: with(&[&[
                "Tuner type",
                "Tuner address",
                "Network to scan",
                "LNB type",
                "DiSEqC input",
                "Guide override",
                ENABLED,
                "Scan for channels",
            ]]),
        });
        out.push(Case {
            kind: "tuner",
            preset: &[("backend", "hdhomerun")],
            state,
            rows: with(&[&[
                "Tuner type",
                "Tuner address",
                "Guide override",
                ENABLED,
                "Rescan on the device",
            ]]),
        });
        out.push(Case {
            kind: "tuner",
            preset: &[("backend", "dvb"), ("plan", "hotbird-13e")],
            state,
            rows: with(&[&[
                "Tuner type",
                "Network to scan",
                "LNB type",
                "DVB adapter",
                "Guide override",
                ENABLED,
                "Scan for channels",
            ]]),
        });
    }
    out
}

#[test]
fn every_kind_shows_the_rows_of_the_decision_table() {
    let r = registry();
    let mut checked = Vec::new();
    for c in table() {
        let mut want = c.rows.clone();
        want.extend_from_slice(TAIL);
        let got = form(&r, c.kind, c.preset, c.state);
        assert_eq!(got, want, "{} {:?} {:?}", c.kind, c.preset, c.state);
        checked.push(c.kind);
    }
    for t in r.listed_types() {
        assert!(
            checked.contains(&t.kind),
            "{} has no row in the table",
            t.kind
        );
    }
}

#[test]
fn no_form_offers_a_search_or_an_address_row() {
    let r = registry();
    let banned = [
        "Find on the network",
        "Find devices",
        "Find tuners",
        "Add by address",
        "Full scan",
        "Read the guide from the air",
    ];
    for c in table() {
        let got = form(&r, c.kind, c.preset, c.state);
        for b in banned {
            assert!(
                !got.iter().any(|l| l == b),
                "{} {:?}: the form offers {b}: {got:?}",
                c.kind,
                c.state
            );
        }
        assert_eq!(
            got.iter()
                .filter(|l| l.as_str() == "Scan for channels")
                .count(),
            usize::from(got.iter().any(|l| l == "Scan for channels")),
        );
    }
    let ed = editor(&r);
    let addresses = ed
        .pick_items()
        .iter()
        .filter(|i| **i == PickItem::Address)
        .count();
    assert_eq!(
        addresses, 1,
        "Add by address is one card on the Pick screen"
    );
}

#[test]
fn a_scan_row_without_an_address_or_plan_says_what_is_missing_and_saves_nothing() {
    let r = registry();
    let mut ed = editor(&r);
    let at = ed.types().iter().position(|t| t.kind == "tuner").unwrap();
    let card = ed
        .pick_items()
        .iter()
        .position(|i| *i == PickItem::Type(at))
        .unwrap();
    ed.handle(Event::Highlight(card));
    ed.handle(Event::Key(glass_bench_core::focus::Key::Select));
    let row = ed
        .rows()
        .iter()
        .position(|r| r.row == Row::Action("scan"))
        .unwrap();
    ed.handle(Event::Highlight(row));
    let fx = ed.handle(Event::Key(glass_bench_core::focus::Key::Select));
    assert!(fx.is_empty());
    assert!(ed.outcome.is_none());
    assert_eq!(ed.notice.as_deref(), Some("Tuner address is needed first"));
}
