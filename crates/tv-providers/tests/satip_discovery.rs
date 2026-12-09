#![cfg(feature = "tuner")]

use std::net::UdpSocket;
use std::time::Duration;

use tv_providers::tuner::satip;

#[test]
fn ssdp_discovery_finds_a_server_from_a_recorded_reply() {
    let reply = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\nLOCATION: http://192.168.1.50:8000/desc.xml\r\nSERVER: Linux/1.0 UPnP/1.1 minisatip/1.3\r\nST: urn:ses-com:device:SatIPServer:1\r\nUSN: uuid:1122::urn:ses-com:device:SatIPServer:1\r\n\r\n";
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    let target = server.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let mut buf = [0u8; 1024];
        if let Ok((n, from)) = server.recv_from(&mut buf) {
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(text.starts_with("M-SEARCH * HTTP/1.1"));
            assert!(text.contains("ST: urn:ses-com:device:SatIPServer:1"));
            let _ = server.send_to(
                b"HTTP/1.1 200 OK\r\nST: upnp:rootdevice\r\nLOCATION: http://x/y\r\n\r\n",
                from,
            );
            let _ = server.send_to(reply.as_bytes(), from);
            let _ = server.send_to(reply.as_bytes(), from);
        }
    });
    let found = satip::discover(&target, Duration::from_secs(1));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].location, "http://192.168.1.50:8000/desc.xml");
}
