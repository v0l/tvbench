#![cfg(feature = "tuner")]

use std::io::Write;
use std::time::{Duration, Instant};

use tv_providers::tuner::mpegts::{
    PACKET, Polarisation, SectionReader, parse_nit, parse_pat, parse_sdt, service_kind, table_id,
};
use tv_providers::tuner::satip::SatIp;
use tv_providers::tuner::{Tune, TunerBackend};

#[test]
#[ignore]
fn real_minisatip_one_short_tuning() {
    let Ok(address) = std::env::var("TVBENCH_REAL_SATIP") else {
        return;
    };
    let satip = SatIp::from_address(&address).unwrap();
    let mut t = Tune::satellite(10_847_000, Polarisation::Horizontal, 23_000, true);
    t.fec = "34".into();
    let pids = [0u16, 16, 17, 18];
    println!("tuning {}", satip.stream_url(&t, &pids));
    let before = satip.frontends().unwrap();
    println!(
        "before: {:?}",
        before.iter().map(|f| f.line()).collect::<Vec<_>>()
    );
    let mut s = satip.open(&t, &pids).unwrap();
    let mut reader = SectionReader::new();
    let mut raw = Vec::new();
    let end = Instant::now() + Duration::from_secs(6);
    while Instant::now() < end {
        let Ok(chunk) = s.read(Duration::from_millis(500)) else {
            continue;
        };
        raw.extend_from_slice(&chunk);
        for p in chunk.chunks(PACKET) {
            for (_, sec) in reader.push(p) {
                match table_id(&sec) {
                    Some(0x00) => {
                        if let Some(p) = parse_pat(&sec) {
                            println!("PAT ts {} programs {}", p.ts_id, p.programs.len());
                        }
                    }
                    Some(0x42) => {
                        if let Some(d) = parse_sdt(&sec) {
                            for sv in d.services {
                                println!(
                                    "SDT {} {:?} scrambled {}",
                                    sv.name,
                                    service_kind(sv.service_type),
                                    sv.scrambled
                                );
                            }
                        }
                    }
                    Some(0x40) => {
                        if let Some(n) = parse_nit(&sec) {
                            println!("NIT {} transports {}", n.name, n.transports.len());
                        }
                    }
                    _ => {}
                }
            }
        }
        println!("reading {:?}", s.signal());
    }
    let during = satip.frontends().unwrap();
    println!(
        "during: {:?}",
        during.iter().map(|f| f.line()).collect::<Vec<_>>()
    );
    drop(s);
    std::thread::sleep(Duration::from_secs(3));
    let after = satip.frontends().unwrap();
    println!(
        "after: {:?}",
        after.iter().map(|f| f.line()).collect::<Vec<_>>()
    );
    println!("captured {} bytes", raw.len());
    if let Ok(path) = std::env::var("TVBENCH_CAPTURE") {
        std::fs::File::create(path)
            .unwrap()
            .write_all(&raw)
            .unwrap();
    }
    assert!(after.iter().all(|f| !f.in_use));
}
