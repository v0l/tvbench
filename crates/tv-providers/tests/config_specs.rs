use tv_core::registry::Registry;
#[cfg(unix)]
use tv_core::sources::spec::problems;
use tv_core::sources::{FieldKind, Store};

fn registry() -> Registry {
    let mut r = Registry::new();
    tv_providers::register_all(&mut r);
    r
}

#[cfg(unix)]
#[test]
fn every_registered_type_has_a_complete_config_spec() {
    let r = registry();
    let kinds: Vec<&str> = r.types().iter().map(|s| s.kind).collect();
    for k in [
        "jellyfin",
        "emby",
        "local_folder",
        "radio",
        "dlna",
        "remote",
    ] {
        assert!(kinds.contains(&k), "{k} missing from {kinds:?}");
    }
    for spec in r.types() {
        let p = problems(spec);
        assert!(p.is_empty(), "{p:?}");
        assert_eq!(r.config_spec(spec.kind), Some(spec));
    }
}

#[test]
fn no_secret_field_is_stored_in_the_toml_and_plain_fields_stay_out_of_the_credential_store() {
    for spec in registry().types() {
        for f in &spec.fields {
            if f.kind == FieldKind::Secret {
                assert!(
                    matches!(f.store, Store::Credential | Store::Transient),
                    "{}.{}",
                    spec.kind,
                    f.key
                );
            }
            if f.store == Store::Credential {
                assert_eq!(f.kind, FieldKind::Secret, "{}.{}", spec.kind, f.key);
            }
        }
    }
}

#[test]
fn every_listed_type_has_a_connector_for_test_connection() {
    let r = registry();
    for spec in r.listed_types() {
        assert!(r.connector(spec.kind).is_some(), "{}", spec.kind);
    }
}

#[test]
fn media_servers_declare_sign_in_styles_discovery_and_icons() {
    let r = registry();
    let jf = r.config_spec("jellyfin").unwrap();
    assert!(jf.has_style(tv_core::sources::SignIn::QuickConnect));
    assert!(jf.has_style(tv_core::sources::SignIn::UserPassword));
    assert!(jf.discovery.is_some());
    assert_eq!(jf.icon, "jellyfin");
    let emby = r.config_spec("emby").unwrap();
    assert!(!emby.has_style(tv_core::sources::SignIn::QuickConnect));
    assert!(r.config_spec("dlna").unwrap().discovery.is_some());
    assert!(r.config_spec("local_folder").unwrap().discovery.is_none());
    for s in r.listed_types() {
        assert!(!s.icon.is_empty() && !s.description.is_empty());
    }
}

#[test]
fn type_specific_validation_refuses_bad_values() {
    let r = registry();
    let radio = r.config_spec("radio").unwrap();
    let mut v = radio.defaults();
    assert!(!radio.validate(&v, &[], false).is_empty());
    v.insert("url".into(), "radio.example:70000".into());
    assert!(
        radio
            .validate(&v, &[], false)
            .iter()
            .any(|(k, _)| k == "url")
    );
    v.insert("url".into(), "http://radio.example".into());
    assert!(radio.validate(&v, &[], false).is_empty());
    let folder = r.config_spec("local_folder").unwrap();
    let mut v = folder.defaults();
    v.insert("path".into(), "/no/such/folder".into());
    assert!(
        folder
            .validate(&v, &[], false)
            .iter()
            .any(|(k, _)| k == "path")
    );
    let jf = r.config_spec("jellyfin").unwrap();
    let mut v = jf.defaults();
    assert!(jf.validate(&v, &[], false).iter().any(|(k, _)| k == "url"));
    v.insert("url".into(), "http://".into());
    assert!(!jf.validate(&v, &[], false).is_empty());
}

#[test]
fn the_audio_options_of_a_jellyfin_entry_reach_the_provider() {
    use tv_core::registry::{Config, MemoryCredentials};
    let mut r = registry();
    let cfg = Config::parse(
        "[[provider]]\nid='jf'\ntype='jellyfin'\nurl='http://127.0.0.1:1'\n[provider.options]\nquality_cap='8'\ndirect_play='false'\n",
    )
    .unwrap();
    assert!(r.build(&cfg, &MemoryCredentials::default()).is_empty());
    assert_eq!(r.configured()[0].options["quality_cap"], "8");
}
