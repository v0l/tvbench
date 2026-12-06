use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use tvbench_flash::writer::{FlashError, verify, write_image};

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 31 + i / 251) as u8).collect()
}

fn loop_file(dir: &tempfile::TempDir, len: u64) -> std::path::PathBuf {
    let path = dir.path().join("loop.img");
    let file = fs::File::create(&path).unwrap();
    file.set_len(len).unwrap();
    path
}

#[test]
fn write_then_verify_succeeds_on_loop_file() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    let data = pattern(9 * 1024 * 1024 + 123);
    fs::write(&image, &data).unwrap();
    let target = loop_file(&dir, 16 * 1024 * 1024);

    let mut ticks = 0;
    let written = write_image(&image, &target, |_| ticks += 1).unwrap();
    assert_eq!(written.length, data.len() as u64);
    assert!(ticks >= 3);
    verify(&target, &written, |_| {}).unwrap();
    assert_eq!(&fs::read(&target).unwrap()[..data.len()], &data[..]);
}

#[test]
fn verify_fails_after_one_byte_is_corrupted() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    fs::write(&image, pattern(5 * 1024 * 1024)).unwrap();
    let target = loop_file(&dir, 8 * 1024 * 1024);

    let written = write_image(&image, &target, |_| {}).unwrap();
    let mut file = OpenOptions::new().write(true).open(&target).unwrap();
    file.seek(SeekFrom::Start(4_000_000)).unwrap();
    file.write_all(&[0xff ^ pattern(4_000_001)[4_000_000]])
        .unwrap();
    file.sync_all().unwrap();

    assert!(matches!(
        verify(&target, &written, |_| {}),
        Err(FlashError::Mismatch { .. })
    ));
}

#[test]
fn bytes_past_the_image_are_not_part_of_the_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    fs::write(&image, pattern(1024 * 1024)).unwrap();
    let target = loop_file(&dir, 4 * 1024 * 1024);
    let written = write_image(&image, &target, |_| {}).unwrap();

    let mut file = OpenOptions::new().write(true).open(&target).unwrap();
    file.seek(SeekFrom::Start(2 * 1024 * 1024)).unwrap();
    file.write_all(&[7; 64]).unwrap();
    verify(&target, &written, |_| {}).unwrap();
}

#[test]
fn image_larger_than_target_is_refused_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    fs::write(&image, pattern(2 * 1024 * 1024)).unwrap();
    let target = loop_file(&dir, 1024 * 1024);

    let result = write_image(&image, &target, |_| {});
    assert!(matches!(result, Err(FlashError::ImageTooLarge { .. })));
    assert!(fs::read(&target).unwrap().iter().all(|b| *b == 0));
}

#[test]
fn empty_image_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("image.img");
    fs::write(&image, b"").unwrap();
    let target = loop_file(&dir, 1024 * 1024);
    assert!(matches!(
        write_image(&image, &target, |_| {}),
        Err(FlashError::EmptyImage)
    ));
}
