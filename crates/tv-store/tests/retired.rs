use tv_store::ConfigStore;

#[test]
fn a_retired_key_is_deleted_and_the_others_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::open(dir.path()).unwrap();
    store.set_setting_raw("quality", "\"high\"").unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(dir.path().join("config.db")).unwrap();
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES ('hdr_output', 'false', 0)",
        [],
    )
    .unwrap();
    drop(conn);
    let store = ConfigStore::open(dir.path()).unwrap();
    assert_eq!(store.setting_raw("hdr_output").unwrap().as_deref(), Some("false"));
    assert_eq!(store.forget_retired_settings(), vec!["hdr_output"]);
    assert_eq!(store.setting_raw("hdr_output").unwrap(), None);
    assert_eq!(store.setting_raw("quality").unwrap().as_deref(), Some("\"high\""));
    assert!(store.forget_retired_settings().is_empty());
}
