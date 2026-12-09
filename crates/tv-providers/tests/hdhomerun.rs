#![cfg(feature = "tuner")]

mod common;

use std::net::UdpSocket;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use common::{Response, serve};
use tv_core::media::MediaId;
use tv_core::provider::*;
use tv_providers::tuner::book;
use tv_providers::tuner::hdhomerun::{self, HdHomeRun};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::{System, TunerBackend};

const LINEUP: &str = r#"[
{"GuideNumber":"1.1","GuideName":"RTE One","VideoCodec":"MPEG2","URL":"http://box:5004/auto/v1.1"},
{"GuideNumber":"2.1","GuideName":"Pay","DRM":1,"URL":"http://box:5004/auto/v2.1"}]"#;

fn device(scans: Arc<AtomicU32>) -> common::FakeServer {
    serve(move |req| match req.path.as_str() {
        "/discover.json" => Response::json(r#"{"ModelNumber":"HDHR5-4K","TunerCount":4}"#),
        "/lineup.json" => Response::json(LINEUP),
        "/lineup_status.json" => {
            Response::json(r#"{"ScanInProgress":0,"ScanPossible":1,"Source":"Antenna","Found":2}"#)
        }
        "/lineup.post?scan=start" => {
            scans.fetch_add(1, Ordering::SeqCst);
            Response::status(200)
        }
        _ => Response::status(404),
    })
}

#[test]
fn the_published_discover_json_sample_is_understood() {
    let sample = r#"{"FriendlyName":"HDHomeRun FLEX 4K","ModelNumber":"HDFX-4K","FirmwareName":"hdhomerun_dvr_atsc3","FirmwareVersion":"20260326","DeviceID":"10AFFFFF","DeviceAuth":"sfqnCjyZhgyqkBr2oFvclmWF","BaseURL":"http://hdhr-10afffff.local","LineupURL":"http://hdhr-10afffff.local/lineup.json","TunerCount":4}"#;
    assert_eq!(
        hdhomerun::parse_discover_json(sample),
        Some(("HDFX-4K".to_string(), 4))
    );
}

#[test]
fn the_provider_lists_the_device_lineup_and_hands_out_its_stream_urls() {
    let scans = Arc::new(AtomicU32::new(0));
    let server = device(scans.clone());
    book::set_dir(Some(
        std::env::temp_dir().join(format!("tvb-hd-{}", std::process::id())),
    ));
    let hd = HdHomeRun::new(&server.base);
    let caps = hd.describe().unwrap();
    assert_eq!(caps.count(System::DvbT), 4);
    let provider = Tuner::new("hd", "HDHomeRun", Arc::new(hd));
    let chans = pollster::block_on(provider.live().unwrap().channels(&Ctx::new(1))).unwrap();
    assert_eq!(chans.len(), 2);
    assert_eq!(chans[0].item.title, "RTE One");
    let id = MediaId::new("hd", &chans[0].item.id.id);
    let s = pollster::block_on(
        Provider::playable(&provider)
            .unwrap()
            .streams(&Ctx::new(1), &id),
    )
    .unwrap();
    assert_eq!(s[0].url, "http://box:5004/auto/v1.1");
    let pay = chans[1].item.id.clone();
    assert!(
        pollster::block_on(
            Provider::playable(&provider)
                .unwrap()
                .streams(&Ctx::new(1), &pay)
        )
        .is_err()
    );
}

#[test]
fn a_device_rescan_posts_to_the_lineup_scan_endpoint() {
    let scans = Arc::new(AtomicU32::new(0));
    let server = device(scans.clone());
    let hd = HdHomeRun::new(&server.base);
    assert!(hd.rescan().unwrap().contains("started"));
    assert_eq!(scans.load(Ordering::SeqCst), 1);
}

#[test]
fn discovery_over_udp_finds_a_device_and_ignores_garbage() {
    let device = UdpSocket::bind("127.0.0.1:0").unwrap();
    let target = device.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let mut buf = [0u8; 256];
        if let Ok((n, from)) = device.recv_from(&mut buf) {
            assert_eq!(&buf[..n], hdhomerun::discover_request().as_slice());
            let _ = device.send_to(b"garbage", from);
            let _ = device.send_to(
                &hdhomerun::build_reply(0x1012_3456, "http://127.0.0.1:80"),
                from,
            );
        }
    });
    let found = hdhomerun::discover(&target, std::time::Duration::from_secs(1));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].device_id, "10123456");
}
