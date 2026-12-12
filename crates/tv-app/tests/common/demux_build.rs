#![allow(dead_code)]

use hwmedia::SideData;
use tv_app::demux::es;
use tv_app::demux::mp4::Mp4Demuxer;
use tv_app::demux::source::{MemSource, Source};
use tv_app::demux::{Demuxer, MediaInfo, Packet, PacketKind};

pub fn data(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

pub fn drain(d: &mut dyn Demuxer) -> Vec<Packet> {
    let mut out = Vec::new();
    while let Some(p) = d.next().unwrap() {
        out.push(p);
        assert!(out.len() < 100_000);
    }
    out
}

pub fn mem(bytes: Vec<u8>) -> Box<dyn Source> {
    Box::new(MemSource(bytes))
}

pub fn mp4_packets() -> (MediaInfo, Vec<Packet>) {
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

pub fn asc_of(info: &MediaInfo) -> Vec<u8> {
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

pub fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend(vint_size(body.len()));
    out.extend_from_slice(body);
    out
}

pub fn uint_el(id: &[u8], v: u64) -> Vec<u8> {
    el(id, &v.to_be_bytes())
}

fn simple_block(track: u8, rel_ms: i16, key: bool, payload: &[u8]) -> Vec<u8> {
    let mut b = vec![0x80 | track];
    b.extend_from_slice(&rel_ms.to_be_bytes());
    b.push(if key { 0x80 } else { 0 });
    b.extend_from_slice(payload);
    el(&[0xA3], &b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lacing {
    Xiph,
    Fixed,
    Ebml,
}

fn ebml_lace_num(v: u64) -> Vec<u8> {
    let mut len = 1;
    while len < 8 && v >= (1u64 << (7 * len)) - 1 {
        len += 1;
    }
    let marked = v | (1u64 << (7 * len));
    marked.to_be_bytes()[8 - len..].to_vec()
}

fn ebml_lace_signed(v: i64) -> Vec<u8> {
    let mut len = 1;
    while len < 8 && v.unsigned_abs() >= (1u64 << (7 * len - 1)) - 1 {
        len += 1;
    }
    let bias = (1i64 << (7 * len - 1)) - 1;
    ebml_lace_num_len((v + bias) as u64, len)
}

fn ebml_lace_num_len(v: u64, len: usize) -> Vec<u8> {
    let marked = v | (1u64 << (7 * len));
    marked.to_be_bytes()[8 - len..].to_vec()
}

pub fn laced_block(track: u8, rel_ms: i16, lacing: Lacing, frames: &[&[u8]]) -> Vec<u8> {
    let mut b = vec![0x80 | track];
    b.extend_from_slice(&rel_ms.to_be_bytes());
    b.push(0x80 | match lacing {
        Lacing::Xiph => 0x02,
        Lacing::Fixed => 0x04,
        Lacing::Ebml => 0x06,
    });
    b.push((frames.len() - 1) as u8);
    let heads = &frames[..frames.len() - 1];
    match lacing {
        Lacing::Xiph => {
            for f in heads {
                let mut n = f.len();
                while n >= 255 {
                    b.push(255);
                    n -= 255;
                }
                b.push(n as u8);
            }
        }
        Lacing::Fixed => {}
        Lacing::Ebml => {
            if let Some(first) = heads.first() {
                b.extend(ebml_lace_num(first.len() as u64));
                for w in heads.windows(2) {
                    b.extend(ebml_lace_signed(w[1].len() as i64 - w[0].len() as i64));
                }
            }
        }
    }
    for f in frames {
        b.extend_from_slice(f);
    }
    el(&[0xA3], &b)
}

pub fn make_mkv(info: &MediaInfo, packets: &[Packet]) -> Vec<u8> {
    make_mkv_laced(info, packets, None)
}

pub fn make_mkv_laced(info: &MediaInfo, packets: &[Packet], lace: Option<(Lacing, usize)>) -> Vec<u8> {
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
    let codec_id: &[u8] = match a.codec.as_str() {
        "eac3" => b"A_EAC3",
        "ac3" => b"A_AC3",
        _ => b"A_AAC",
    };
    let private = if codec_id == b"A_AAC" { el(&[0x63, 0xA2], &asc_of(info)) } else { Vec::new() };
    let a_entry = [
        uint_el(&[0xD7], 2),
        uint_el(&[0x83], 2),
        el(&[0x86], codec_id),
        private,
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
    let mut pending: Vec<(i16, Vec<u8>)> = Vec::new();
    let emit = |pending: &mut Vec<(i16, Vec<u8>)>, body: &mut Vec<u8>| {
        if let (Some((lacing, _)), Some((rel, _))) = (lace, pending.first()) {
            let frames: Vec<&[u8]> = pending.iter().map(|(_, d)| d.as_slice()).collect();
            body.extend(laced_block(2, *rel, lacing, &frames));
        }
        pending.clear();
    };
    for p in packets {
        let ms = p.chunk.pts_us / 1000;
        if p.kind == PacketKind::Video && p.chunk.key && (cluster_start_ms < 0 || ms - cluster_start_ms > 1500) {
            emit(&mut pending, &mut body);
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
            PacketKind::Audio => match lace {
                Some((_, per_block)) => {
                    pending.push((rel, p.chunk.data.clone()));
                    if pending.len() >= per_block {
                        emit(&mut pending, &mut body);
                    }
                }
                None => body.extend(simple_block(2, rel, true, &p.chunk.data)),
            },
        }
    }
    emit(&mut pending, &mut body);
    flush(cluster_start_ms, &mut body, &mut clusters);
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

pub fn ts_packets(pid: u16, pusi: bool, payload: &[u8], counter: &mut u8, out: &mut Vec<u8>) {
    let mut sent = 0;
    let mut first = true;
    while sent < payload.len() || first {
        let room = 184;
        let n = (payload.len() - sent).min(room);
        let mut p = vec![0x47, ((pusi && first) as u8) << 6 | (pid >> 8) as u8, pid as u8];
        if n < room {
            let pad = room - n;
            p.push(0x30 | (*counter & 0xF));
            p.push((pad - 1) as u8);
            if pad > 1 {
                p.push(0);
                p.extend(std::iter::repeat_n(0xFF, pad - 2));
            }
        } else {
            p.push(0x10 | (*counter & 0xF));
        }
        *counter = counter.wrapping_add(1);
        p.extend_from_slice(&payload[sent..sent + n]);
        assert_eq!(p.len(), 188);
        out.extend(p);
        sent += n;
        first = false;
    }
}

pub fn psi_section(table: u8, id: u16, body: &[u8]) -> Vec<u8> {
    let len = 5 + body.len() + 4;
    let mut s = vec![table, 0xB0 | (len >> 8) as u8, len as u8, (id >> 8) as u8, id as u8, 0xC1, 0, 0];
    s.extend_from_slice(body);
    s.extend_from_slice(&[0, 0, 0, 0]);
    let mut with_ptr = vec![0];
    with_ptr.extend(s);
    with_ptr
}

pub fn pts_bytes(marker: u8, pts: i64) -> Vec<u8> {
    vec![
        (marker << 4) | (((pts >> 30) as u8 & 7) << 1) | 1,
        (pts >> 22) as u8,
        (((pts >> 15) as u8) << 1) | 1,
        (pts >> 7) as u8,
        ((pts as u8) << 1) | 1,
    ]
}

pub fn make_ts(info: &MediaInfo, packets: &[Packet]) -> Vec<u8> {
    let mut counters = std::collections::HashMap::<u16, u8>::new();
    let mut out = Vec::new();
    let mut put = |pid: u16, pusi: bool, payload: &[u8], out: &mut Vec<u8>| {
        let c = counters.entry(pid).or_insert(0);
        ts_packets(pid, pusi, payload, c, out);
    };
    put(0, true, &psi_section(0, 1, &[0, 1, 0xE0, 0x20]), &mut out);
    let pmt_body = [
        0xE1, 0x00, 0xF0, 0x00,
        0x1B, 0xE1, 0x00, 0xF0, 0x00,
        0x0F, 0xE1, 0x01, 0xF0, 0x06, 0x0A, 0x04, b'e', b'n', b'g', 0,
    ];
    put(0x20, true, &psi_section(2, 1, &pmt_body), &mut out);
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
        put(pid, true, &pes, &mut out);
    }
    out
}
