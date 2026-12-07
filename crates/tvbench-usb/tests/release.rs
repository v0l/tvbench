use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use tvbench_flash::device::Policy;
use tvbench_usb::devices::candidates_from_json;
use tvbench_usb::job::Phase;
use tvbench_usb::source::{NO_RELEASE, Source, resolve};
use tvbench_usb::ui::Maker;

const LISTING: &str = r#"{"blockdevices":[
{"name":"sdb","path":"/dev/sdb","size":15376000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Cruzer","fstype":null,"label":null,"mountpoints":[null]}
]}"#;

fn serve_status(status: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 2048];
        let _ = stream.read(&mut request);
        let head = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
    });
    format!("http://127.0.0.1:{port}/tvbench-pi5.img")
}

#[test]
fn missing_release_says_none_published_and_leaves_no_image() {
    let dir = tempfile::tempdir().unwrap();
    let into = dir.path().join("dl");
    let source = Source::release_at(&serve_status("404 Not Found"), into.clone());
    assert_eq!(resolve(&source, |_, _| {}).unwrap_err(), NO_RELEASE);
    let names: Vec<String> = fs::read_dir(&into)
        .map(|d| {
            d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert!(names.iter().all(|n| !n.ends_with(".img")), "{names:?}");
}

#[test]
fn panel_shows_no_release_yet_for_a_404() {
    let dir = tempfile::tempdir().unwrap();
    let mut maker = Maker::new(dir.path().join("dl"));
    maker.release_url = serve_status("404 Not Found");
    maker.set_devices(candidates_from_json(LISTING, &Policy::default()).unwrap());
    maker.selected = Some(0);
    maker.confirm_text = "/dev/sdb".to_string();
    maker.begin().unwrap().join().unwrap();
    assert_eq!(maker.handle.phase(), Phase::Failed(NO_RELEASE.to_string()));
}
