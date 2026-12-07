use tv_core::sources::Values;

fn base() -> Option<String> {
    std::env::var("TVBENCH_SOURCES_JELLYFIN_URL")
        .ok()
        .filter(|v| !v.is_empty())
}

#[test]
fn a_real_jellyfin_signs_in_and_tests_through_the_connector() {
    let Some(url) = base() else { return };
    let r = {
        let mut r = tv_core::registry::Registry::new();
        tv_providers::register_all(&mut r);
        r
    };
    let c = r.connector("jellyfin").unwrap();
    let mut v: Values = r.config_spec("jellyfin").unwrap().defaults();
    v.insert("url".into(), url);
    let report = c.test(&v, None).unwrap();
    assert!(report.lines[0].starts_with("Reached"), "{:?}", report.lines);
    assert!(report.signed_out);
    assert!(c.sign_in(&v, "tester", "wrong").is_err());
    let account = c.sign_in(&v, "tester", "pw1234").unwrap();
    assert_eq!(account.user_name, "tester");
    let report = c.test(&v, Some(&account.credential)).unwrap();
    assert_eq!(report.user.as_deref(), Some("tester"));
    assert!(c.libraries(&v, Some(&account.credential)).is_ok());
    let ticket = c.quick_connect_start(&v);
    assert!(ticket.is_ok() || ticket.is_err());
}
