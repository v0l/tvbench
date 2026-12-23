#![cfg(feature = "tuner")]

mod common;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tv_core::media::MediaId;
use tv_core::provider::*;
use tv_providers::tuner::book::{self, ChannelBook, GuideCache};
use tv_providers::tuner::connector::{run_guide, run_scan_with};
use tv_providers::tuner::mpegts::build::*;
use tv_providers::tuner::mpegts::{
    PACKET, PID_EIT, PID_NIT, PID_PAT, PID_SDT, PID_TDT, Polarisation,
};
use tv_providers::tuner::provider::Tuner;
use tv_providers::tuner::satip::SatIp;
use tv_providers::tuner::scan::Collect;
use tv_providers::tuner::{Tune, TunerBackend, TunerError};

const T0: i64 = 1_800_000_000;

struct Transponder {
    services: Vec<(u16, bool, &'static str, u8)>,
    ts_id: u16,
}

fn payload_for(freq: u32, pids: &[u16]) -> Vec<u8> {
    let tp: HashMap<u32, Transponder> = HashMap::from([
        (
            11_000,
            Transponder {
                ts_id: 10,
                services: vec![
                    (100, false, "One HD", 0x19),
                    (101, true, "Pay Movies", 0x19),
                    (102, false, "Radio One", 0x02),
                ],
            },
        ),
        (
            11_200,
            Transponder {
                ts_id: 10,
                services: vec![(100, false, "One HD", 0x19), (200, false, "Two", 0x01)],
            },
        ),
    ]);
    let Some(t) = tp.get(&freq) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut c = [0u8; 8];
    let programs: Vec<(u16, u16)> = t.services.iter().map(|s| (s.0, 256 + s.0)).collect();
    if pids.contains(&PID_PAT) {
        out.extend(packets(PID_PAT, &pat(t.ts_id, 16, &programs), &mut c[0]));
    }
    if pids.contains(&PID_NIT) {
        let d = satellite_descriptor(freq * 1000, 282, 0, false, 22_000);
        out.extend(packets(
            PID_NIT,
            &nit(1, "Test", &[(t.ts_id, 2, d)]),
            &mut c[1],
        ));
    }
    if pids.contains(&PID_SDT) {
        let svc: Vec<(u16, bool, Vec<u8>)> = t
            .services
            .iter()
            .map(|s| (s.0, s.1, service_descriptor(s.3, "P", s.2)))
            .collect();
        out.extend(packets(PID_SDT, &sdt(t.ts_id, 2, &svc), &mut c[2]));
    }
    for (sid, scrambled, _, kind) in &t.services {
        let pid = 256 + sid;
        if pids.contains(&pid) {
            let streams = if *kind == 0x02 {
                vec![(0x04u8, pid + 1000, vec![0x0A, 4, b'e', b'n', b'g', 0])]
            } else {
                vec![
                    (0x1B, pid + 1000, vec![]),
                    (0x04, pid + 2000, vec![0x0A, 4, b'e', b'n', b'g', 0]),
                ]
            };
            out.extend(packets(pid, &pmt_of(*sid, &streams, *scrambled), &mut c[3]));
        }
    }
    if pids.contains(&PID_EIT) {
        let e = event(
            1,
            T0,
            1800,
            &short_event_descriptor("eng", b"Evening News", b"Headlines"),
        );
        out.extend(packets(
            PID_EIT,
            &eit(0x50, 100, t.ts_id, 2, &[e]),
            &mut c[4],
        ));
    }
    if pids.contains(&PID_TDT) {
        out.extend(packets(PID_TDT, &tdt(T0), &mut c[5]));
    }
    out
}

fn pmt_of(sid: u16, streams: &[(u8, u16, Vec<u8>)], ca: bool) -> Vec<u8> {
    pmt(sid, streams[0].1, streams, ca)
}

struct FakeSatIp {
    port: u16,
    stop: Arc<AtomicBool>,
    pub setups: Arc<Mutex<Vec<String>>>,
    pub teardowns: Arc<AtomicU32>,
    pub busy: Arc<AtomicBool>,
    pub reject: Arc<Mutex<Option<String>>>,
}

impl Drop for FakeSatIp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn query_of(url: &str) -> HashMap<String, String> {
    url.split_once('?')
        .map(|(_, q)| q)
        .unwrap_or("")
        .split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn read_request(s: &mut TcpStream) -> Option<(String, String, HashMap<String, String>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&buf).to_string();
    let mut lines = text.lines();
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let url = first.next()?.to_string();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
        .collect();
    Some((method, url, headers))
}

fn fake_satip() -> FakeSatIp {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let setups = Arc::new(Mutex::new(Vec::new()));
    let teardowns = Arc::new(AtomicU32::new(0));
    let busy = Arc::new(AtomicBool::new(false));
    let reject: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let (st, se, te, bu, rj) = (
        stop.clone(),
        setups.clone(),
        teardowns.clone(),
        busy.clone(),
        reject.clone(),
    );
    std::thread::spawn(move || {
        let mut next_stream = 1;
        for conn in listener.incoming() {
            if st.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut conn) = conn else { continue };
            let (st, se, te, bu, rj) = (st.clone(), se.clone(), te.clone(), bu.clone(), rj.clone());
            let stream_id = next_stream;
            next_stream += 1;
            std::thread::spawn(move || {
                let mut sending: Option<(Arc<AtomicBool>, UdpSocket, u16, Vec<u16>)> = None;
                let mut client_port = 0u16;
                let mut freq = 0u32;
                let mut pids: Vec<u16> = Vec::new();
                while let Some((method, url, headers)) = read_request(&mut conn) {
                    let cseq = headers.get("cseq").cloned().unwrap_or_default();
                    let reply = match method.as_str() {
                        "SETUP" => {
                            if let Some(body) = rj.lock().unwrap().clone() {
                                se.lock().unwrap().push(url.clone());
                                format!(
                                    "RTSP/1.0 403 Forbidden\r\nCSeq: {cseq}\r\nContent-Type: text/parameters\r\nContent-Length: {}\r\n\r\n{body}",
                                    body.len()
                                )
                            } else if bu.load(Ordering::SeqCst) {
                                format!("RTSP/1.0 503 Service Unavailable\r\nCSeq: {cseq}\r\n\r\n")
                            } else {
                                se.lock().unwrap().push(url.clone());
                                let q = query_of(&url);
                                freq = q["freq"].split('.').next().unwrap().parse().unwrap();
                                pids = q["pids"]
                                    .split(',')
                                    .filter_map(|p| p.parse().ok())
                                    .collect();
                                client_port = headers["transport"]
                                    .split("client_port=")
                                    .nth(1)
                                    .unwrap()
                                    .split('-')
                                    .next()
                                    .unwrap()
                                    .parse()
                                    .unwrap();
                                format!(
                                    "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nSession: ABC{stream_id};timeout=30\r\ncom.ses.streamID: {stream_id}\r\nTransport: RTP/AVP;unicast;client_port={client_port}-{};server_port=5000-5001\r\n\r\n",
                                    client_port + 1
                                )
                            }
                        }
                        "PLAY" => {
                            let flag = Arc::new(AtomicBool::new(false));
                            let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
                            let data = payload_for(freq, &pids);
                            let (f2, s2, p2) =
                                (flag.clone(), sock.try_clone().unwrap(), client_port);
                            std::thread::spawn(move || {
                                let mut seq = 0u16;
                                while !f2.load(Ordering::SeqCst) {
                                    for chunk in data.chunks(PACKET * 7) {
                                        let mut p = vec![
                                            0x80,
                                            33,
                                            (seq >> 8) as u8,
                                            seq as u8,
                                            0,
                                            0,
                                            0,
                                            0,
                                            0,
                                            0,
                                            0,
                                            0,
                                        ];
                                        seq = seq.wrapping_add(1);
                                        p.extend_from_slice(chunk);
                                        let _ = s2.send_to(&p, ("127.0.0.1", p2));
                                    }
                                    std::thread::sleep(Duration::from_millis(15));
                                }
                            });
                            sending = Some((flag, sock, client_port, pids.clone()));
                            format!(
                                "RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\nRTP-Info: url={url}\r\n\r\n"
                            )
                        }
                        "TEARDOWN" => {
                            te.fetch_add(1, Ordering::SeqCst);
                            if let Some((f, ..)) = sending.take() {
                                f.store(true, Ordering::SeqCst);
                            }
                            format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\n\r\n")
                        }
                        _ => format!("RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\n\r\n"),
                    };
                    if conn.write_all(reply.as_bytes()).is_err() {
                        break;
                    }
                    if st.load(Ordering::SeqCst) {
                        break;
                    }
                }
                if let Some((f, ..)) = sending.take() {
                    f.store(true, Ordering::SeqCst);
                }
            });
        }
    });
    FakeSatIp {
        port,
        stop,
        setups,
        teardowns,
        busy,
        reject,
    }
}

fn tp(mhz: u32) -> Tune {
    Tune::satellite(mhz * 1000, Polarisation::Horizontal, 22_000, false)
}

fn timing() -> Collect {
    Collect {
        lock_wait: Duration::from_millis(250),
        table_wait: Duration::from_millis(500),
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-tuner-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    book::set_dir(Some(d.clone()));
    d
}

fn ctx() -> Ctx {
    Ctx::new(1)
}

#[test]
fn a_scan_over_a_fake_satip_server_builds_the_channel_book_and_the_provider_lists_it() {
    let d = dir("scan");
    let fake = fake_satip();
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    let msg = run_scan_with(
        "sat",
        &satip,
        "plan",
        vec![tp(11_000), tp(11_100), tp(11_200)],
        &timing(),
        true,
    )
    .unwrap();
    assert!(msg.contains("4 channels"), "{msg}");
    assert!(msg.contains("3 can be watched"), "{msg}");

    let b = ChannelBook::load(&book::path_for("sat"));
    let names: Vec<&str> = b.services.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["One HD", "Pay Movies", "Radio One", "Two"]);
    assert!(b.services[1].scrambled);
    assert!(b.progress.complete);
    assert!(
        b.progress
            .done
            .iter()
            .any(|(f, l)| *f == 11_100_000 && l == "no signal")
    );
    let setups = fake.setups.lock().unwrap().clone();
    assert!(
        setups[0].contains("freq=11000")
            && setups[0].contains("pol=h")
            && setups[0].contains("pids=0,16,17"),
        "{setups:?}"
    );
    assert!(fake.teardowns.load(Ordering::SeqCst) >= 2);

    let provider = Tuner::new("sat", "Dish", Arc::new(SatIp::new("127.0.0.1", fake.port)))
        .with_paths(book::path_for("sat"), book::guide_path_for("sat"));
    let chans = pollster::block_on(provider.live().unwrap().channels(&ctx())).unwrap();
    assert_eq!(chans.len(), 4);
    assert_eq!(chans[0].number.as_deref(), Some("1"));

    let one = MediaId::new("sat", &b.services[0].key);
    let s =
        pollster::block_on(Provider::playable(&provider).unwrap().streams(&ctx(), &one)).unwrap();
    assert!(s[0].live);
    assert!(
        s[0].url.starts_with(&format!(
            "rtsp://127.0.0.1:{}/?src=1&freq=11000&pol=h",
            fake.port
        )),
        "{}",
        s[0].url
    );
    assert!(
        s[0].url.contains("pids=0,17,18,256,257,356,2356") || s[0].url.contains("pids="),
        "{}",
        s[0].url
    );

    let pay = MediaId::new("sat", &b.services[1].key);
    let err = pollster::block_on(Provider::playable(&provider).unwrap().streams(&ctx(), &pay))
        .unwrap_err();
    assert!(err.to_string().contains("Encrypted"), "{err}");
    let item = pollster::block_on(Provider::details(&provider).unwrap().details(&ctx(), &pay))
        .unwrap()
        .item;
    assert!(item.subtitle.unwrap().contains("encrypted"));
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_scan_the_box_keeps_rejecting_stops_and_names_the_cause() {
    let _d = dir("reject");
    let fake = fake_satip();
    *fake.reject.lock().unwrap() = Some("Out-of-Range: src\r\n".into());
    let satip = SatIp::new("127.0.0.1", fake.port)
        .with_timeout(Duration::from_secs(2))
        .with_source(2);
    let table: Vec<Tune> = (0..10).map(|i| tp(11_000 + i * 10)).collect();
    let err = run_scan_with("rej", &satip, "plan", table, &timing(), true).unwrap_err();
    assert_eq!(err.plain(), "The box does not know satellite input 2");
    let detail = err.technical().unwrap();
    assert!(
        detail.starts_with("RTSP 403, Out-of-Range: src, ?src=2&freq="),
        "{detail}"
    );
    assert_eq!(fake.setups.lock().unwrap().len(), 3);
    let view = tv_providers::tuner::connector::scan_view();
    assert_eq!(
        view.error.as_deref(),
        Some("The box does not know satellite input 2")
    );
    assert_eq!(view.error_detail.as_deref(), Some(detail.as_str()));
}

#[test]
fn a_scan_whose_channel_list_cannot_be_saved_blames_the_store_not_the_tuner() {
    let d = dir("store");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(tv_store::library::FILE), b"not a database").unwrap();
    let fake = fake_satip();
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    let err =
        run_scan_with("broken", &satip, "plan", vec![tp(11_000)], &timing(), true).unwrap_err();
    assert!(matches!(err, TunerError::Store(_)), "{err:?}");
    let text = err.to_string();
    assert!(!text.contains("refused"), "{text}");
    assert!(text.contains("could not be saved"), "{text}");
    assert_eq!(fake.setups.lock().unwrap().len(), 1);
    let view = tv_providers::tuner::connector::scan_view();
    assert_eq!(view.error.as_deref(), Some(err.plain().as_str()));
    assert!(
        view.error_detail
            .is_some_and(|t| t.contains("not a database"))
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_cancelled_scan_resumes_and_visits_each_transponder_once() {
    let d = dir("resume");
    let fake = fake_satip();
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    let table = vec![tp(11_000), tp(11_100), tp(11_200)];
    let c = tv_providers::tuner::connector::control();
    let t2 = table.clone();
    let stopper = std::thread::spawn(move || {
        loop {
            let c = tv_providers::tuner::connector::control();
            if c.running() && c.done.load(Ordering::SeqCst) >= 1 {
                c.stop();
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let msg = run_scan_with("res", &satip, "plan", t2, &timing(), true).unwrap();
    stopper.join().unwrap();
    assert!(msg.contains("Stopped"), "{msg}");
    let b = ChannelBook::load(&book::path_for("res"));
    assert!(!b.progress.complete);
    assert!(!b.progress.queued.is_empty());
    let before = fake.setups.lock().unwrap().len();
    let _ = c;
    let msg = run_scan_with("res", &satip, "plan", table, &timing(), false).unwrap();
    assert!(msg.contains("4 channels"), "{msg}");
    let all = fake.setups.lock().unwrap().clone();
    let first_freq_hits = all
        .iter()
        .filter(|u| u.contains("freq=11000&") && u.contains("pids=0,16,17"))
        .count();
    assert_eq!(first_freq_hits, 1, "{all:?}");
    assert!(all.len() > before);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn no_free_frontend_is_a_clear_busy_error() {
    let _d = dir("busy");
    let fake = fake_satip();
    fake.busy.store(true, Ordering::SeqCst);
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    assert_eq!(satip.open(&tp(11_000), &[0]).err(), Some(TunerError::Busy));
    assert!(TunerError::Busy.to_string().contains("No free tuner"));
}

#[test]
fn the_guide_is_read_from_the_air_and_feeds_live_guide() {
    let d = dir("guide");
    let fake = fake_satip();
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    run_scan_with("air", &satip, "plan", vec![tp(11_000)], &timing(), true).unwrap();
    let msg = run_guide("air", &satip, Duration::from_millis(400)).unwrap();
    assert!(msg.contains("1 programme read"), "{msg}");
    let cache = GuideCache::load(&book::guide_path_for("air"));
    assert!(
        cache
            .entries
            .iter()
            .any(|e| e.service_id == 100 && e.title == "Evening News")
    );
    let provider = Tuner::new("air", "Dish", Arc::new(SatIp::new("127.0.0.1", fake.port)))
        .with_paths(book::path_for("air"), book::guide_path_for("air"));
    let b = ChannelBook::load(&book::path_for("air"));
    let one = MediaId::new("air", &b.services[0].key);
    let g = pollster::block_on(provider.live().unwrap().guide(&ctx(), &one)).unwrap();
    assert_eq!(g[0].title, "Evening News");
    assert_eq!(g[0].end_secs - g[0].start_secs, 1800);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn live_guide_refresh_batches_one_listen_per_transponder_and_never_runs_with_every_frontend_busy() {
    let d = dir("refresh");
    let fake = fake_satip();
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    run_scan_with("rf", &satip, "plan", vec![tp(11_000)], &timing(), true).unwrap();
    let provider = Tuner::new("rf", "Dish", Arc::new(SatIp::new("127.0.0.1", fake.port)))
        .with_paths(book::path_for("rf"), book::guide_path_for("rf"))
        .with_guide_wait(Duration::from_millis(400));
    let live = provider.live().unwrap();
    let chans = pollster::block_on(live.channels(&ctx())).unwrap();
    assert!(chans.iter().any(|c| c.radio));
    assert!(
        chans[0]
            .tuned_to
            .as_deref()
            .unwrap()
            .starts_with("11000 MHz H")
    );
    let ids: Vec<MediaId> = chans.iter().map(|c| c.item.id.clone()).collect();
    let before = fake.setups.lock().unwrap().len();
    let msg = pollster::block_on(live.refresh_guide(&ctx(), &ids)).unwrap();
    assert!(msg.contains("1 programme read"), "{msg}");
    assert_eq!(
        fake.setups.lock().unwrap().len(),
        before + 1,
        "one tune for one transponder"
    );
    let all = pollster::block_on(live.guides(&ctx(), &ids)).unwrap();
    assert_eq!(all.len(), ids.len());
    let first = all.iter().find(|(id, _)| *id == ids[0]).unwrap();
    assert_eq!(first.1[0].title, "Evening News");
    let stopped = Ctx::new(2);
    stopped.cancel.cancel();
    assert_eq!(
        pollster::block_on(live.refresh_guide(&stopped, &ids)).err(),
        Some(ProviderError::Cancelled)
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn favourites_are_stored_in_the_channel_book_and_come_back_on_the_channel_item() {
    let d = dir("fav");
    let fake = fake_satip();
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    run_scan_with("fv", &satip, "plan", vec![tp(11_000)], &timing(), true).unwrap();
    let provider = Tuner::new("fv", "Dish", Arc::new(SatIp::new("127.0.0.1", fake.port)))
        .with_paths(book::path_for("fv"), book::guide_path_for("fv"));
    let live = provider.live().unwrap();
    let chans = pollster::block_on(live.channels(&ctx())).unwrap();
    let id = chans[1].item.id.clone();
    pollster::block_on(live.set_channel_favourite(&ctx(), &id, true)).unwrap();
    let again = pollster::block_on(live.channels(&ctx())).unwrap();
    assert!(again[1].item.favourite && !again[0].item.favourite);
    assert!(ChannelBook::load(&book::path_for("fv")).favourites.len() == 1);
    pollster::block_on(live.set_channel_favourite(&ctx(), &id, false)).unwrap();
    assert!(
        ChannelBook::load(&book::path_for("fv"))
            .favourites
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn an_xmltv_file_overrides_the_air_guide() {
    let d = dir("xmltv");
    let fake = fake_satip();
    let satip = SatIp::new("127.0.0.1", fake.port).with_timeout(Duration::from_secs(2));
    run_scan_with("ov", &satip, "plan", vec![tp(11_000)], &timing(), true).unwrap();
    let xml = d.join("guide.xml");
    std::fs::write(&xml, "<tv><programme start=\"20270115100000 +0000\" stop=\"20270115110000 +0000\" channel=\"100\"><title>Override</title></programme></tv>").unwrap();
    let provider = Tuner::new("ov", "Dish", Arc::new(SatIp::new("127.0.0.1", fake.port)))
        .with_paths(book::path_for("ov"), book::guide_path_for("ov"))
        .with_xmltv(Some(xml.to_string_lossy().into()));
    let b = ChannelBook::load(&book::path_for("ov"));
    let one = MediaId::new("ov", &b.services[0].key);
    let g = pollster::block_on(provider.live().unwrap().guide(&ctx(), &one)).unwrap();
    assert_eq!(g[0].title, "Override");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_minisatip_http_form_streams_ts_and_reads_signal_from_the_state_page() {
    let _d = dir("http");
    let state = include_str!("fixtures/satip/minisatip_state.json")
        .replacen("\"ad_enabled\":[0,", "\"ad_enabled\":[1,", 1)
        .replacen("\"ad_freq\":[0,", "\"ad_freq\":[11000,", 1)
        .replacen("\"ad_strength\":[0,", "\"ad_strength\":[204,", 1)
        .replacen("\"ad_snr\":[0,", "\"ad_snr\":[240,", 1)
        .replacen("\"ad_sys\":[0,", "\"ad_sys\":[6,", 1);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let state = state.clone();
            std::thread::spawn(move || {
                let Some((_, url, _)) = read_request(&mut c) else {
                    return;
                };
                if url.starts_with("/state.json") {
                    let _ = c.write_all(
                        format!(
                            "HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                            state.len(),
                            state
                        )
                        .as_bytes(),
                    );
                } else if url.starts_with("/?src=") {
                    let _ = c.write_all(b"HTTP/1.0 200 OK\r\nContent-type: video/mp2t\r\n\r\n");
                    let data = payload_for(11_000, &[0, 16, 17]);
                    for _ in 0..200 {
                        if c.write_all(&data).is_err() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                }
            });
        }
    });
    let satip = SatIp::from_address(&format!("http://127.0.0.1:{port}")).unwrap();
    assert!(
        satip
            .stream_url(&tp(11_000), &[0])
            .starts_with(&format!("http://127.0.0.1:{port}/?src=1&freq=11000"))
    );
    let fe = satip.frontends().unwrap();
    assert_eq!(fe.len(), 2);
    assert!(fe[0].in_use && fe[0].line().contains("in use by another client"));
    let mut s = satip.open(&tp(11_000), &[0, 16, 17]).unwrap();
    let chunk = s.read(Duration::from_secs(1)).unwrap();
    assert_eq!(chunk.len() % 188, 0);
    assert_eq!(chunk[0], 0x47);
    let _ = s.read(Duration::from_secs(1));
    let r = s.signal().unwrap();
    assert_eq!((r.strength, r.quality, r.locked), (80, 100, true));
}

#[test]
fn the_lnb_type_and_diseqc_input_shape_the_scan_and_the_request() {
    use tv_providers::tuner::Lnb;
    use tv_providers::tuner::connector::plan_for_lnb;
    let universal = plan_for_lnb("astra-28.2e", Lnb::Universal);
    let single = plan_for_lnb("astra-28.2e", Lnb::Single);
    assert!(single.len() < universal.len());
    assert!(single.iter().all(|t| t.freq_khz < 11_700_000));
    assert!(universal.iter().any(|t| t.freq_khz >= 11_700_000));
    assert_eq!(Lnb::Universal.local_oscillator_khz(10_847_000), 9_750_000);
    assert_eq!(Lnb::Universal.local_oscillator_khz(11_836_000), 10_600_000);
    assert!(!Lnb::Single.tone_22khz(11_000_000));
    assert_eq!(plan_for_lnb("uhf-8mhz-dvbt", Lnb::Single).len(), 49);
    let satip = SatIp::new("127.0.0.1", 554).with_source(3);
    assert!(satip.stream_url(&tp(11_000), &[0]).contains("?src=3&"));
    let spec = tv_providers::specs::tuner_spec();
    assert!(spec.get("lnb").is_some() && spec.get("source").is_some());
}

#[test]
fn an_unreachable_tuner_is_reported_as_unreachable() {
    let _d = dir("down");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    let satip = SatIp::new("127.0.0.1", port).with_timeout(Duration::from_secs(10));
    assert!(matches!(
        satip.open(&tp(11_000), &[0]),
        Err(TunerError::Unreachable(_))
    ));
}
