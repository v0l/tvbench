use tv_store::{BookRow, LibraryStore, ServiceRow, write_stats};

#[test]
fn saving_a_545_service_book_is_one_transaction() {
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
    let before = write_stats().writes;
    lib.save_book("sat", &book).unwrap();
    assert_eq!(write_stats().writes - before, 1);
    assert_eq!(lib.book("sat").services.len(), 545);
}
