use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use tvbench_flash::device::Policy;
use tvbench_usb::devices::candidates_from_json;
use tvbench_usb::job::{Handle, Phase, Plan, Target, latest_phase, run};
use tvbench_usb::source::{Source, resolve, sha256_file};

const LISTING: &str = r#"{"blockdevices":[
{"name":"sda","path":"/dev/sda","size":2000398934016,"type":"disk","rm":false,"ro":false,"tran":"sata","model":"Data Disk","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sda1","path":"/dev/sda1","size":2000000000000,"type":"part","rm":false,"ro":false,"tran":null,"model":null,"fstype":"ext4","label":null,"mountpoints":["/"]}]},
{"name":"sdh","path":"/dev/sdh","size":31914983424,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"SD Reader","fstype":null,"label":null,"mountpoints":[null]},
{"name":"sdb","path":"/dev/sdb","size":15376000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Cruzer","fstype":null,"label":null,"mountpoints":[null]}
]}"#;

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 7 + i / 13) as u8).collect()
}

#[test]
fn allowed_devices_sort_first_and_system_disk_is_refused() {
    let list = candidates_from_json(LISTING, &Policy::default()).unwrap();
    let order: Vec<&str> = list.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(order, ["/dev/sdb", "/dev/sdh", "/dev/sda"]);
    assert!(list[0].allowed() && list[1].allowed());
    assert!(!list[2].allowed());
    assert!(list[2].refused.iter().any(|r| r.contains("not removable")));
}

#[test]
fn writes_and_verifies_an_image_file_onto_a_loop_file() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("tvbench.img");
    let data = pattern(5 * 1024 * 1024 + 17);
    fs::write(&image, &data).unwrap();
    let target = dir.path().join("loop.img");
    fs::File::create(&target).unwrap().set_len(8 << 20).unwrap();

    let handle = Handle::default();
    let plan = Plan {
        source: Source::Local(image.clone()),
        target: Target::File(target.clone()),
    };
    let phase = run(&plan, &handle).unwrap();
    let Phase::Done { sha256, bytes } = phase else {
        panic!("not done");
    };
    assert_eq!(bytes, data.len() as u64);
    assert_eq!(sha256, sha256_file(&image).unwrap());
    assert_eq!(&fs::read(&target).unwrap()[..data.len()], &data[..]);
}

#[test]
fn image_larger_than_the_target_fails_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("tvbench.img");
    fs::write(&image, pattern(2 << 20)).unwrap();
    let target = dir.path().join("loop.img");
    fs::File::create(&target).unwrap().set_len(1 << 20).unwrap();
    let plan = Plan {
        source: Source::Local(image),
        target: Target::File(target.clone()),
    };
    let err = run(&plan, &Handle::default()).unwrap_err();
    assert!(err.contains("target holds"), "{err}");
    assert!(fs::read(&target).unwrap().iter().all(|b| *b == 0));
}

#[test]
fn a_stop_before_writing_leaves_the_target_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("tvbench.img");
    fs::write(&image, pattern(1 << 20)).unwrap();
    let target = dir.path().join("loop.img");
    fs::File::create(&target).unwrap().set_len(2 << 20).unwrap();
    let handle = Handle::default();
    handle.cancel();
    let plan = Plan {
        source: Source::Local(image),
        target: Target::File(target.clone()),
    };
    let result = tvbench_usb::job::start(plan, handle.clone());
    result.join().unwrap();
    assert!(matches!(handle.phase(), Phase::Failed(_)));
    assert!(fs::read(&target).unwrap().iter().all(|b| *b == 0));
}

#[test]
fn missing_and_empty_local_images_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let missing = Source::Local(dir.path().join("nope.img"));
    assert!(resolve(&missing, |_, _| {}).is_err());
    let empty = dir.path().join("empty.img");
    fs::write(&empty, b"").unwrap();
    assert!(resolve(&Source::Local(empty), |_, _| {}).is_err());
}

fn serve_once(body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 2048];
        let _ = stream.read(&mut request);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
    });
    format!("http://127.0.0.1:{port}/tvbench-test.img")
}

#[test]
fn download_saves_the_image_and_checks_the_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let body = pattern(700_000);
    let expected = {
        let probe = dir.path().join("probe");
        fs::write(&probe, &body).unwrap();
        sha256_file(&probe).unwrap()
    };
    let url = serve_once(body.clone());
    let source = Source::Download {
        url,
        sha256: Some(expected),
        into: dir.path().join("dl"),
    };
    let mut last = 0;
    let path = resolve(&source, |done, total| {
        assert_eq!(total, Some(700_000));
        last = done;
    })
    .unwrap();
    assert_eq!(last, 700_000);
    assert_eq!(path.file_name().unwrap(), "tvbench-test.img");
    assert_eq!(fs::read(path).unwrap(), body);
}

#[test]
fn download_with_a_wrong_checksum_is_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let url = serve_once(pattern(10_000));
    let source = Source::Download {
        url,
        sha256: Some("0".repeat(64)),
        into: dir.path().join("dl"),
    };
    let err = resolve(&source, |_, _| {}).unwrap_err();
    assert!(err.contains("checksum mismatch"), "{err}");
    assert_eq!(fs::read_dir(dir.path().join("dl")).unwrap().count(), 0);
}

#[test]
fn flash_cli_progress_lines_become_phases() {
    let text = "write   0%  0 B/0 B\rwrite  42%  100 MB/240 MB  20 MB/s   \r";
    assert_eq!(
        latest_phase(text, 1000),
        Some(Phase::Writing {
            done: 420,
            total: 1000
        })
    );
    let text = "write 100%\nverify  7%  1 MB/2 MB\r";
    assert_eq!(
        latest_phase(text, 1000),
        Some(Phase::Verifying {
            done: 70,
            total: 1000
        })
    );
    assert_eq!(latest_phase("password:", 1000), None);
}
