use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::stage::Stage;
use tv_core::registry::MemoryCredentials;
use tv_core::sources::Book;

fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(120, 120, |x, y| {
        if (x / 20 + y / 20) % 2 == 0 {
            image::Rgba([220, 40, 40, 255])
        } else {
            image::Rgba([250, 220, 60, 255])
        }
    });
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn didl() -> String {
    "&lt;DIDL-Lite xmlns=&quot;urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/&quot; xmlns:dc=&quot;http://purl.org/dc/elements/1.1/&quot; xmlns:upnp=&quot;urn:schemas-upnp-org:metadata-1-0/upnp/&quot;&gt;&lt;container id=&quot;1&quot; parentID=&quot;0&quot; childCount=&quot;1&quot; restricted=&quot;1&quot;&gt;&lt;dc:title&gt;Movies&lt;/dc:title&gt;&lt;upnp:class&gt;object.container.storageFolder&lt;/upnp:class&gt;&lt;/container&gt;&lt;/DIDL-Lite&gt;".into()
}

fn server(with_icon: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let b2 = base.clone();
    thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(mut s) = s else { continue };
            let base = b2.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                let (ct, body): (&str, Vec<u8>) = if path == "/icon.png" && with_icon {
                    ("image/png", png())
                } else if path == "/desc.xml" {
                    let _ = &base;
                    (
                        "text/xml",
                        "<root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device><deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType><friendlyName>Attic Library</friendlyName><manufacturer>Acme</manufacturer><modelName>Vault 3</modelName><iconList><icon><mimetype>image/png</mimetype><width>120</width><height>120</height><url>/icon.png</url></icon></iconList><serviceList><service><serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType><controlURL>/ctl</controlURL></service></serviceList></device></root>".as_bytes().to_vec(),
                    )
                } else if path == "/ctl" {
                    (
                        "text/xml",
                        format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:BrowseResponse xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\"><Result>{}</Result><NumberReturned>1</NumberReturned><TotalMatches>1</TotalMatches><UpdateID>1</UpdateID></u:BrowseResponse></s:Body></s:Envelope>", didl()).into_bytes(),
                    )
                } else {
                    let _ = s.write_all(
                        b"HTTP/1.1 404 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    return;
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            });
        }
    });
    base
}

fn ssdp(location: String) -> String {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap().to_string();
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(60);
        let mut buf = [0u8; 1024];
        while Instant::now() < end {
            if let Ok((_, from)) = socket.recv_from(&mut buf) {
                let r = format!("HTTP/1.1 200 OK\r\nLOCATION: {location}\r\n\r\n");
                let _ = socket.send_to(r.as_bytes(), from);
            }
        }
    });
    addr
}

fn card_app(with_icon: bool, tag: &str) -> App {
    tv_providers::lan::isolate(true);
    let base = server(with_icon);
    let addr = ssdp(format!("{base}/desc.xml"));
    tv_providers::specs::set_ssdp_target(Some((addr, Duration::from_millis(1200))));
    let dir = std::env::temp_dir().join(format!("tvb-iconcard-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut a = App::stress();
    a.book = Book::on_disk(dir, Arc::new(MemoryCredentials::default()));
    a.wait_loaded();
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.settle(0.3);
    let add_row = a.settings_provider_rows() - 1;
    for _ in 0..100 {
        let now = a.focused().unwrap().0;
        if now == add_row {
            break;
        }
        a.press(if now < add_row { Key::Down } else { Key::Up });
    }
    a.press(Key::Select);
    tv_wait::until("the detection to finish", || {
        a.step(1.0 / 60.0);
        !a.sources_editor().unwrap().is_detecting()
    });
    assert_eq!(a.sources_editor().unwrap().detected().len(), 1);
    a
}

fn shot(a: &mut App, st: &mut Stage, w: f32, h: f32, path: &str) -> Vec<u8> {
    for _ in 0..90 {
        a.step(1.0 / 60.0);
        let p = a.paint(st, w, h);
        st.r.render(&p).unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    let (fw, fh, rgba) = st.r.read_rgba().unwrap();
    image::save_buffer(path, &rgba, fw, fh, image::ColorType::Rgba8).unwrap();
    rgba
}

#[test]
fn the_card_shows_the_devices_own_icon_and_keeps_the_type_icon_when_the_fetch_fails() {
    let mut st = Stage::new().unwrap();
    st.r.quality = glass_bench_render::Quality::High;
    let out = std::env::var("TVBENCH_STILLS").unwrap_or_else(|_| "/tmp".into());

    let mut with = card_app(true, "with");
    with.env.settings.reduced = true;
    let d = &with.sources_editor().unwrap().detected()[0];
    assert!(d.found.values["icon_url"].ends_with("/icon.png"));
    assert_eq!(d.found.label, "Attic Library");
    assert_eq!(d.found.detail, "Acme Vault 3, 127.0.0.1");
    let _ = shot(
        &mut with,
        &mut st,
        1280.0,
        720.0,
        &format!("{out}/discovery_card_1280x720.png"),
    );
    let _ = shot(
        &mut with,
        &mut st,
        390.0,
        844.0,
        &format!("{out}/discovery_card_390x844.png"),
    );
    let url = with.sources_editor().unwrap().detected()[0].found.values["icon_url"].clone();
    tv_wait::until("the icon to reach the texture cache", || {
        with.step(1.0 / 60.0);
        let p = with.paint(&mut st, 390.0, 844.0);
        st.r.render(&p).unwrap();
        st.icon_for(&url).is_some()
    });

    let mut without = card_app(false, "without");
    without.env.settings.reduced = true;
    let url = without.sources_editor().unwrap().detected()[0].found.values["icon_url"].clone();
    let mut st2 = Stage::new().unwrap();
    tv_wait::until("the icon fetch to fail", || {
        without.step(1.0 / 60.0);
        let p = without.paint(&mut st2, 1280.0, 720.0);
        st2.r.render(&p).unwrap();
        st2.icon_failed(&url)
    });
    assert!(st2.icon_for(&url).is_none());
    tv_providers::specs::set_ssdp_target(None);
    tv_providers::lan::isolate(false);
}
