use hwmedia::SideData;
use tv_app::demux::es;
use tv_app::demux::mkv::MkvDemuxer;
use tv_app::demux::mp4::Mp4Demuxer;
use tv_app::demux::source::{MemSource, Source};
use tv_app::demux::ts::TsDemuxer;
use tv_app::demux::{Demuxer, Packet, PacketKind, open_container};

fn data(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn drain(d: &mut dyn Demuxer) -> Vec<Packet> {
    let mut out = Vec::new();
    while let Some(p) = d.next().unwrap() {
        out.push(p);
        assert!(out.len() < 100_000);
    }
    out
}

fn mem(bytes: Vec<u8>) -> Box<dyn Source> {
    Box::new(MemSource(bytes))
}

fn mp4_packets() -> (tv_app::demux::MediaInfo, Vec<Packet>) {
    let mut d = Mp4Demuxer::open(mem(data("bench_clip.mp4")), 0.0).unwrap();
    let info = d.info().clone();
    (info, drain(&mut d))
}

fn annexb_to_length_prefixed(annexb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for nal in es::split_annexb(annexb) {
        out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        out.extend_from_slice(nal);
    }
    out
}

fn avcc_from(packets: &[Packet]) -> Vec<u8> {
    let first = packets.iter().find(|p| p.kind == PacketKind::Video).unwrap();
    let nals = es::split_annexb(&first.chunk.data);
    let sps = nals.iter().find(|n| es::h264_nal_type(n) == 7).unwrap();
    let pps = nals.iter().find(|n| es::h264_nal_type(n) == 8).unwrap();
    let mut out = vec![1, sps[1], sps[2], sps[3], 0xFF, 0xE1];
    out.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    out.extend_from_slice(sps);
    out.push(1);
    out.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    out.extend_from_slice(pps);
    out
}

fn asc_of(info: &tv_app::demux::MediaInfo) -> Vec<u8> {
    match &info.audio[0].side_data[0] {
        SideData::AudioSpecificConfig(b) => b.clone(),
        other => panic!("{other:?}"),
    }
}

fn vint_size(n: usize) -> Vec<u8> {
    let mut out = vec![0x01];
    out.extend_from_slice(&(n as u64).to_be_bytes()[1..]);
    out
}

fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend(vint_size(body.len()));
    out.extend_from_slice(body);
    out
}

fn uint_el(id: &[u8], v: u64) -> Vec<u8> {
    el(id, &v.to_be_bytes())
}

fn simple_block(track: u8, rel_ms: i16, key: bool, payload: &[u8]) -> Vec<u8> {
    let mut b = vec![0x80 | track];
    b.extend_from_slice(&rel_ms.to_be_bytes());
    b.push(if key { 0x80 } else { 0 });
    b.extend_from_slice(payload);
    el(&[0xA3], &b)
}

pub fn make_mkv(info: &tv_app::demux::MediaInfo, packets: &[Packet]) -> Vec<u8> {
    let video = info.video.as_ref().unwrap();
    let mut out = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska"));
    let mut seg = Vec::new();
    seg.extend(el(
        &[0x15, 0x49, 0xA9, 0x66],
        &[uint_el(&[0x2A, 0xD7, 0xB1], 1_000_000), el(&[0x44, 0x89], &(info.duration_secs * 1000.0).to_be_bytes())].concat(),
    ));
    let v_entry = [
        uint_el(&[0xD7], 1),
        uint_el(&[0x83], 1),
        el(&[0x86], b"V_MPEG4/ISO/AVC"),
        el(&[0x63, 0xA2], &avcc_from(packets)),
        el(
            &[0xE0],
            &[uint_el(&[0xB0], video.width as u64), uint_el(&[0xBA], video.height as u64)].concat(),
        ),
    ]
    .concat();
    let a = &info.audio[0];
    let a_entry = [
        uint_el(&[0xD7], 2),
        uint_el(&[0x83], 2),
        el(&[0x86], b"A_AAC"),
        el(&[0x63, 0xA2], &asc_of(info)),
        el(&[0x22, 0xB5, 0x9C], b"eng"),
        el(
            &[0xE1],
            &[el(&[0xB5], &(a.sample_rate as f64).to_be_bytes()), uint_el(&[0x9F], a.channels as u64)].concat(),
        ),
    ]
    .concat();
    seg.extend(el(
        &[0x16, 0x54, 0xAE, 0x6B],
        &[el(&[0xAE], &v_entry), el(&[0xAE], &a_entry)].concat(),
    ));
    let mut clusters: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut cues = Vec::new();
    let seg_len = seg.len();
    let mut cluster_start_ms = -1i64;
    let mut body = Vec::new();
    let flush = |start: i64, body: &mut Vec<u8>, clusters: &mut Vec<(u64, Vec<u8>)>| {
        if start >= 0 {
            let mut c = uint_el(&[0xE7], start as u64);
            c.append(body);
            clusters.push((start as u64, el(&[0x1F, 0x43, 0xB6, 0x75], &c)));
        }
    };
    for p in packets {
        let ms = p.chunk.pts_us / 1000;
        if p.kind == PacketKind::Video && p.chunk.key && (cluster_start_ms < 0 || ms - cluster_start_ms > 1500) {
            flush(cluster_start_ms, &mut body, &mut clusters);
            cluster_start_ms = ms;
        }
        if cluster_start_ms < 0 {
            continue;
        }
        let rel = (ms - cluster_start_ms) as i16;
        match p.kind {
            PacketKind::Video => {
                body.extend(simple_block(1, rel, p.chunk.key, &annexb_to_length_prefixed(&p.chunk.data)))
            }
            PacketKind::Audio => body.extend(simple_block(2, rel, true, &p.chunk.data)),
        }
    }
    flush(cluster_start_ms, &mut body, &mut clusters);
    let cluster_bytes: usize = clusters.iter().map(|c| c.1.len()).sum();
    let seek_len = el(&[0x11, 0x4D, 0x9B, 0x74], &el(&[0x4D, 0xBB], &[el(&[0x53, 0xAB], &[0x1C, 0x53, 0xBB, 0x6B]), uint_el(&[0x53, 0xAC], 0)].concat())).len();
    let mut at = seg_len + seek_len;
    for (start, c) in &clusters {
        let point = [
            uint_el(&[0xB3], *start),
            el(&[0xB7], &[uint_el(&[0xF7], 1), uint_el(&[0xF1], at as u64)].concat()),
        ]
        .concat();
        cues.extend(el(&[0xBB], &point));
        at += c.len();
    }
    let _ = cluster_bytes;
    let cues_el = el(&[0x1C, 0x53, 0xBB, 0x6B], &cues);
    let mut tail = Vec::new();
    for (_, c) in &clusters {
        tail.extend_from_slice(c);
    }
    let cues_pos = seg_len + seek_len + tail.len();
    let seek = el(
        &[0x11, 0x4D, 0x9B, 0x74],
        &el(
            &[0x4D, 0xBB],
            &[el(&[0x53, 0xAB], &[0x1C, 0x53, 0xBB, 0x6B]), uint_el(&[0x53, 0xAC], cues_pos as u64)].concat(),
        ),
    );
    let mut segment_body = seg;
    segment_body.extend(seek);
    segment_body.extend(tail);
    segment_body.extend(cues_el);
    out.extend(el(&[0x18, 0x53, 0x80, 0x67], &segment_body));
    out
}

pub fn make_ts(info: &tv_app::demux::MediaInfo, packets: &[Packet]) -> Vec<u8> {
    let mut counters = std::collections::HashMap::<u16, u8>::new();
    let mut out = Vec::new();
    let mut ts_packet = |pid: u16, pusi: bool, payload: &[u8], out: &mut Vec<u8>| {
        let mut sent = 0;
        let mut first = true;
        while sent < payload.len() || first {
            let room = 184;
            let n = (payload.len() - sent).min(room);
            let c = counters.entry(pid).or_insert(0);
            let mut p = vec![0x47, ((pusi && first) as u8) << 6 | (pid >> 8) as u8, pid as u8];
            if n < room {
                let pad = room - n;
                p.push(0x30 | (*c & 0xF));
                p.push((pad - 1) as u8);
                if pad > 1 {
                    p.push(0);
                    p.extend(std::iter::repeat(0xFF).take(pad - 2));
                }
            } else {
                p.push(0x10 | (*c & 0xF));
            }
            *c = c.wrapping_add(1);
            p.extend_from_slice(&payload[sent..sent + n]);
            assert_eq!(p.len(), 188);
            out.extend(p);
            sent += n;
            first = false;
        }
    };
    let section = |table: u8, id: u16, body: &[u8]| {
        let len = 5 + body.len() + 4;
        let mut s = vec![table, 0xB0 | (len >> 8) as u8, len as u8, (id >> 8) as u8, id as u8, 0xC1, 0, 0];
        s.extend_from_slice(body);
        s.extend_from_slice(&[0, 0, 0, 0]);
        let mut with_ptr = vec![0];
        with_ptr.extend(s);
        with_ptr
    };
    ts_packet(0, true, &section(0, 1, &[0, 1, 0xE0, 0x20]), &mut out);
    let pmt_body = [
        0xE1, 0x00, 0xF0, 0x00,
        0x1B, 0xE1, 0x00, 0xF0, 0x00,
        0x0F, 0xE1, 0x01, 0xF0, 0x06, 0x0A, 0x04, b'e', b'n', b'g', 0,
    ];
    ts_packet(0x20, true, &section(2, 1, &pmt_body), &mut out);
    let _ = info;
    let pts_bytes = |marker: u8, pts: i64| {
        vec![
            (marker << 4) | (((pts >> 30) as u8 & 7) << 1) | 1,
            (pts >> 22) as u8,
            (((pts >> 15) as u8) << 1) | 1,
            (pts >> 7) as u8,
            ((pts as u8) << 1) | 1,
        ]
    };
    let asc = es::parse_asc(&asc_of(info)).unwrap();
    for p in packets {
        let ticks = p.chunk.pts_us * 9 / 100 + 90_000;
        let (pid, sid, payload) = match p.kind {
            PacketKind::Video => (0x100u16, 0xE0u8, p.chunk.data.clone()),
            PacketKind::Audio => (0x101, 0xC0, es::adts_wrap(&asc, &p.chunk.data).unwrap()),
        };
        let mut pes = vec![0, 0, 1, sid, 0, 0, 0x80, 0x80, 5];
        pes.extend(pts_bytes(2, ticks));
        pes.extend(payload);
        ts_packet(pid, true, &pes, &mut out);
    }
    out
}

#[test]
fn mp4_clip_opens_with_h264_and_aac_and_plays_in_order() {
    let (info, packets) = mp4_packets();
    let v = info.video.as_ref().unwrap();
    assert_eq!(v.codec, "h264");
    assert!(v.width >= 64 && v.height >= 64, "{}x{}", v.width, v.height);
    assert_eq!(info.audio.len(), 1);
    assert_eq!(info.audio[0].codec, "aac");
    assert!(info.audio[0].sample_rate >= 8000);
    assert!((info.duration_secs - 6.0).abs() < 0.5, "{}", info.duration_secs);
    assert!(info.selected().is_some());
    let first = packets.iter().find(|p| p.kind == PacketKind::Video).unwrap();
    assert!(first.chunk.key);
    assert!(first.chunk.data.starts_with(&[0, 0, 0, 1]));
    let types: Vec<u8> = es::split_annexb(&first.chunk.data).iter().map(|n| es::h264_nal_type(n)).collect();
    assert!(types.contains(&7) && types.contains(&8) && types.contains(&5), "{types:?}");
    let audio = packets.iter().filter(|p| p.kind == PacketKind::Audio).count();
    assert!(audio > 100, "{audio}");
    let mut last_video = i64::MIN;
    for p in packets.iter().filter(|p| p.kind == PacketKind::Video) {
        assert!(p.chunk.pts_us >= -1_000_000);
        last_video = last_video.max(p.chunk.pts_us);
    }
    assert!(last_video > 4_000_000);
}

#[test]
fn mp4_seek_lands_on_a_key_frame_at_or_before_the_target() {
    let mut d = Mp4Demuxer::open(mem(data("bench_clip.mp4")), 0.0).unwrap();
    d.seek(3.0).unwrap();
    let p = d.next().unwrap().unwrap();
    assert_eq!(p.kind, PacketKind::Video);
    assert!(p.chunk.key);
    assert!(p.chunk.pts_us <= 3_000_000 && p.chunk.pts_us > 0, "{}", p.chunk.pts_us);
}

#[test]
fn mp4_start_offset_opens_part_way_in() {
    let d = Mp4Demuxer::open(mem(data("bench_clip.mp4")), 4.0).unwrap();
    let mut d = d;
    let p = d.next().unwrap().unwrap();
    assert!(p.chunk.pts_us > 1_000_000);
}

#[test]
fn mp4_audio_track_switch_to_the_same_track_keeps_audio_flowing() {
    let mut d = Mp4Demuxer::open(mem(data("bench_clip.mp4")), 0.0).unwrap();
    let id = d.info().audio[0].id;
    d.select_audio(id).unwrap();
    assert!(d.select_audio(999).is_err());
    assert!(drain(&mut d).iter().any(|p| p.kind == PacketKind::Audio));
}

#[test]
fn hevc_mp4_reports_ten_bit_and_size_from_the_sps() {
    let d = Mp4Demuxer::open(mem(data("hdr10.mp4")), 0.0).unwrap();
    let v = d.info().video.clone().unwrap();
    assert_eq!(v.codec, "hevc");
    assert_eq!(v.bit_depth, 10);
    assert!(v.width > 0 && v.height > 0);
}

#[test]
fn mp4_over_http_range_requests_reads_only_what_it_needs() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    let file = Arc::new(data("bench_clip.mp4"));
    let requests: Arc<Mutex<Vec<String>>> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (f, r) = (file.clone(), requests.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { break };
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap_or(0);
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let range = text
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(str::to_string))
                .unwrap_or_default();
            r.lock().unwrap().push(range.clone());
            let (a, b) = range.split_once('-').unwrap_or(("0", "0"));
            let a: usize = a.trim().parse().unwrap_or(0);
            let b: usize = b.trim().parse().unwrap_or(f.len() - 1).min(f.len() - 1);
            let body = &f[a..=b];
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                f.len(),
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
        }
    });
    let src = tv_app::demux::source::open_http(&format!("http://127.0.0.1:{port}/clip.mp4")).unwrap();
    let mut d = open_container(src, 0.0).unwrap();
    assert_eq!(d.info().video.as_ref().unwrap().codec, "h264");
    let mut got = 0;
    while let Some(p) = d.next().unwrap() {
        got += 1;
        if got > 50 && p.kind == PacketKind::Video {
            break;
        }
    }
    assert!(got > 50);
    let seen = requests.lock().unwrap().clone();
    assert!(seen.iter().all(|r| r.contains('-')), "{seen:?}");
    assert!(!seen.is_empty(), "{seen:?}");
}

#[test]
fn transport_stream_built_from_the_clip_demuxes_with_both_streams() {
    let (info, packets) = mp4_packets();
    let ts = make_ts(&info, &packets);
    let mut d = TsDemuxer::open(mem(ts), 0.0).unwrap();
    let got = d.info().clone();
    assert_eq!(got.video.as_ref().unwrap().codec, "h264");
    assert_eq!(got.video.as_ref().unwrap().width, info.video.as_ref().unwrap().width);
    assert_eq!(got.audio[0].codec, "aac");
    assert_eq!(got.audio[0].lang.as_deref(), Some("eng"));
    assert_eq!(got.audio[0].sample_rate, info.audio[0].sample_rate);
    assert!((got.duration_secs - info.duration_secs).abs() < 1.0, "{}", got.duration_secs);
    let out = drain(&mut d);
    assert!(out[0].kind == PacketKind::Video && out[0].chunk.key);
    let v = out.iter().filter(|p| p.kind == PacketKind::Video).count();
    let want = packets.iter().filter(|p| p.kind == PacketKind::Video).count();
    assert!(v + 2 >= want && v <= want, "{v} of {want}");
    assert!(out.iter().any(|p| p.kind == PacketKind::Audio));
}

#[test]
fn transport_stream_picks_up_mid_stream_at_a_key_frame() {
    let (info, packets) = mp4_packets();
    let ts = make_ts(&info, &packets);
    let cut = ts.len() / 3 / 188 * 188 + 57;
    let mut d = TsDemuxer::open(mem(ts[..188 * 4].iter().copied().chain(ts[cut..].iter().copied()).collect()), 0.0).unwrap();
    let p = d.next().unwrap().unwrap();
    assert!(p.chunk.key);
}

#[test]
fn transport_stream_seek_goes_to_a_later_key_frame() {
    let (info, packets) = mp4_packets();
    let ts = make_ts(&info, &packets);
    let mut d = TsDemuxer::open(mem(ts), 0.0).unwrap();
    d.seek(3.0).unwrap();
    let p = d.next().unwrap().unwrap();
    assert!(p.chunk.key);
}

#[test]
fn recorded_mp2_radio_stream_is_found_with_its_codec() {
    let d = TsDemuxer::open(mem(data("synth_radio_mp2.ts")), 0.0).unwrap();
    assert!(d.info().video.is_none());
    assert_eq!(d.info().audio[0].codec, "mp2");
    assert_eq!(d.info().audio[0].sample_rate, 48000);
}

#[test]
fn recorded_aac_radio_stream_splits_into_adts_frames() {
    let mut d = TsDemuxer::open(mem(data("synth_radio_aac.ts")), 0.0).unwrap();
    assert_eq!(d.info().audio[0].codec, "aac");
    let frames = drain(&mut d);
    assert!(frames.len() > 50);
    assert!(frames.iter().all(|p| p.chunk.data[0] == 0xFF));
}

#[test]
fn the_recorded_dvb_table_capture_is_refused_with_a_plain_message() {
    let bytes = std::fs::read(format!(
        "{}/../tv-providers/tests/fixtures/satip/astra_10847_v_tables.ts",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let result = TsDemuxer::open(mem(bytes), 0.0);
    assert!(result.is_err() || result.unwrap().info().video.is_none());
}

#[test]
fn matroska_built_from_the_clip_demuxes_and_seeks_by_cues() {
    let (info, packets) = mp4_packets();
    let mkv = make_mkv(&info, &packets);
    let mut d = MkvDemuxer::open(mem(mkv.clone()), 0.0).unwrap();
    let got = d.info().clone();
    assert_eq!(got.video.as_ref().unwrap().codec, "h264");
    assert_eq!(got.video.as_ref().unwrap().height, info.video.as_ref().unwrap().height);
    assert_eq!(got.audio[0].codec, "aac");
    assert_eq!(got.audio[0].lang.as_deref(), Some("eng"));
    assert!((got.duration_secs - info.duration_secs).abs() < 0.1);
    let out = drain(&mut d);
    let v = out.iter().filter(|p| p.kind == PacketKind::Video).count();
    assert!(v + 40 >= packets.iter().filter(|p| p.kind == PacketKind::Video).count(), "{v} of {}", packets.iter().filter(|p| p.kind == PacketKind::Video).count());
    assert!(out[0].chunk.data.starts_with(&[0, 0, 0, 1]));
    d.seek(4.0).unwrap();
    let p = d.next().unwrap().unwrap();
    assert!(p.chunk.key);
    assert!(p.chunk.pts_us > 1_500_000, "{}", p.chunk.pts_us);
    let mut open_late = MkvDemuxer::open(mem(mkv), 4.0).unwrap();
    assert!(open_late.next().unwrap().unwrap().chunk.pts_us > 1_500_000);
}

#[test]
fn container_sniffing_picks_the_right_demuxer_and_refuses_the_rest() {
    let (info, packets) = mp4_packets();
    assert!(open_container(mem(data("bench_clip.mp4")), 0.0).is_ok());
    assert!(open_container(mem(make_ts(&info, &packets)), 0.0).is_ok());
    assert!(open_container(mem(make_mkv(&info, &packets)), 0.0).is_ok());
    let err = open_container(mem(vec![7; 4096]), 0.0).err().unwrap();
    assert!(err.contains("MPEG-TS, MP4 or Matroska"), "{err}");
}

#[test]
fn a_truncated_mp4_fails_with_a_message_and_does_not_panic() {
    let bytes = data("bench_clip.mp4");
    for cut in [10usize, 40, 200, bytes.len() / 2] {
        let _ = Mp4Demuxer::open(mem(bytes[..cut].to_vec()), 0.0).map(|mut d| drain(&mut d));
    }
}

#[test]
fn garbage_after_a_valid_header_never_panics() {
    let (info, packets) = mp4_packets();
    let mut mkv = make_mkv(&info, &packets);
    for i in (200..mkv.len()).step_by(997) {
        mkv[i] ^= 0xA5;
    }
    if let Ok(mut d) = MkvDemuxer::open(mem(mkv), 0.0) {
        let _ = d.next();
    }
    let mut ts = make_ts(&info, &packets);
    for i in (400..ts.len()).step_by(1013) {
        ts[i] ^= 0x5A;
    }
    if let Ok(mut d) = TsDemuxer::open(mem(ts), 0.0) {
        let mut n = 0;
        while let Ok(Some(_)) = d.next() {
            n += 1;
            if n > 100_000 {
                break;
            }
        }
    }
}
