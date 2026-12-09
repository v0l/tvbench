use std::time::Instant;
use tv_store::{BookRow, LibraryStore, ServiceRow};

#[test]
fn saving_a_545_service_book_is_fast() {
    let dir = tempfile::tempdir().unwrap();
    let lib = LibraryStore::open(dir.path()).unwrap();
    let book = BookRow {
        services: (0..545)
            .map(|i| ServiceRow {
                key: format!("k{i}"),
                name: format!("Channel {i}"),
                number: i,
                kind: "Tv".into(),
                pids: "[0,17,18,256]".into(),
                tune: Some("{\"freq_khz\":10773000}".into()),
                ..ServiceRow::default()
            })
            .collect(),
        ..BookRow::default()
    };
    lib.save_book("sat", &book).unwrap();
    let t = Instant::now();
    for _ in 0..20 {
        lib.save_book("sat", &book).unwrap();
    }
    let each = t.elapsed() / 20;
    let r = Instant::now();
    for _ in 0..20 {
        assert_eq!(lib.book("sat").services.len(), 545);
    }
    println!("save {:?} read {:?}", each, r.elapsed() / 20);
    assert!(each.as_millis() < 100, "{each:?}");
}
