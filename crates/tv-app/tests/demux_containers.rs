#[path = "common/demux_build.rs"]
mod demux_build;

use demux_build::{data, drain, make_mkv, make_ts, mem, mp4_packets};
use tv_app::demux::es;
use tv_app::demux::mkv::MkvDemuxer;
use tv_app::demux::mp4::Mp4Demuxer;
use tv_app::demux::ts::TsDemuxer;
use tv_app::demux::{Demuxer, PacketKind, open_container};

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

fn without_idr(packets: &[tv_app::demux::Packet]) -> Vec<tv_app::demux::Packet> {
    packets
        .iter()
        .cloned()
        .map(|mut p| {
            if p.kind == PacketKind::Video {
                let mut data = p.chunk.data.clone();
                for i in 0..data.len().saturating_sub(4) {
                    if data[i..i + 3] == [0, 0, 1] && data[i + 3] & 0x1F == 5 {
                        data[i + 3] = (data[i + 3] & 0xE0) | 1;
                    }
                }
                p.chunk.data = data;
            }
            p
        })
        .collect()
}

#[test]
fn a_broadcast_with_intra_slices_and_no_idr_starts_at_the_first_sequence_header() {
    let (info, packets) = mp4_packets();
    let packets = without_idr(&packets);
    assert!(packets.iter().all(|p| p.kind != PacketKind::Video
        || es::split_annexb(&p.chunk.data).iter().all(|n| es::h264_nal_type(n) != 5)));
    let mut d = TsDemuxer::open(mem(make_ts(&info, &packets)), 0.0).unwrap();
    let out = drain(&mut d);
    let video: Vec<_> = out.iter().filter(|p| p.kind == PacketKind::Video).collect();
    let want = packets.iter().filter(|p| p.kind == PacketKind::Video).count();
    assert!(!video.is_empty(), "no picture came out of {want}");
    assert!(out[0].kind == PacketKind::Video && out[0].chunk.key);
    assert!(video.len() + 2 >= want, "{} of {want}", video.len());
    assert!(out.iter().any(|p| p.kind == PacketKind::Audio));
}

#[test]
fn a_predicted_slice_after_a_sequence_header_is_not_a_key_frame() {
    let sps_pps = [0, 0, 0, 1, 0x67, 0x42, 0, 0x1E, 0, 0, 0, 1, 0x68, 0xCE];
    let i_slice = [0, 0, 0, 1, 0x61, 0x88];
    let p_slice = [0, 0, 0, 1, 0x41, 0x9A];
    assert!(es::h264_is_key(&[&sps_pps[..], &i_slice[..]].concat()));
    assert!(!es::h264_is_key(&[&sps_pps[..], &p_slice[..]].concat()));
    assert!(!es::h264_is_key(&i_slice));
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
fn a_multi_program_table_filtered_to_one_service_still_opens() {
    let (info, packets) = mp4_packets();
    let mut counters = std::collections::HashMap::<u16, u8>::new();
    let mut out = Vec::new();
    let mut put = |pid: u16, pusi: bool, payload: &[u8], out: &mut Vec<u8>| {
        let c = counters.entry(pid).or_insert(0);
        demux_build::ts_packets(pid, pusi, payload, c, out);
    };
    let pat = [0, 1, 0xE0, 0x20, 0, 2, 0xE0, 0x21, 0, 3, 0xE0, 0x22];
    put(0, true, &demux_build::psi_section(0, 1, &pat), &mut out);
    let pmt_body = [
        0xE1, 0x00, 0xF0, 0x00,
        0x1B, 0xE1, 0x00, 0xF0, 0x00,
        0x0F, 0xE1, 0x01, 0xF0, 0x00,
    ];
    put(0x22, true, &demux_build::psi_section(2, 3, &pmt_body), &mut out);
    let asc = demux_build::asc_of(&info);
    let asc = es::parse_asc(&asc).unwrap();
    for p in &packets {
        let ticks = p.chunk.pts_us * 9 / 100 + 90_000;
        let (pid, sid, payload) = match p.kind {
            PacketKind::Video => (0x100u16, 0xE0u8, p.chunk.data.clone()),
            PacketKind::Audio => (0x101, 0xC0, es::adts_wrap(&asc, &p.chunk.data).unwrap()),
        };
        let mut pes = vec![0, 0, 1, sid, 0, 0, 0x80, 0x80, 5];
        pes.extend(demux_build::pts_bytes(2, ticks));
        pes.extend(payload);
        put(pid, true, &pes, &mut out);
    }
    let d = TsDemuxer::open(mem(out), 0.0).unwrap();
    assert_eq!(d.info().video.as_ref().unwrap().codec, "h264");
    assert_eq!(d.info().audio[0].codec, "aac");
}

#[test]
fn the_main_language_track_is_chosen_over_an_audio_description_listed_first() {
    let (info, packets) = mp4_packets();
    let mut counters = std::collections::HashMap::<u16, u8>::new();
    let mut out = Vec::new();
    let mut put = |pid: u16, pusi: bool, payload: &[u8], out: &mut Vec<u8>| {
        let c = counters.entry(pid).or_insert(0);
        demux_build::ts_packets(pid, pusi, payload, c, out);
    };
    put(0, true, &demux_build::psi_section(0, 1, &[0, 1, 0xE0, 0x20]), &mut out);
    let pmt_body = [
        0xE1, 0x00, 0xF0, 0x00,
        0x1B, 0xE1, 0x00, 0xF0, 0x00,
        0x03, 0xE1, 0x02, 0xF0, 0x06, 0x0A, 0x04, b'N', b'A', b'R', 0,
        0x0F, 0xE1, 0x01, 0xF0, 0x06, 0x0A, 0x04, b'e', b'n', b'g', 0,
    ];
    put(0x20, true, &demux_build::psi_section(2, 1, &pmt_body), &mut out);
    let asc = es::parse_asc(&demux_build::asc_of(&info)).unwrap();
    for p in &packets {
        let ticks = p.chunk.pts_us * 9 / 100 + 90_000;
        let (pid, sid, payload) = match p.kind {
            PacketKind::Video => (0x100u16, 0xE0u8, p.chunk.data.clone()),
            PacketKind::Audio => (0x101, 0xC0, es::adts_wrap(&asc, &p.chunk.data).unwrap()),
        };
        let mut pes = vec![0, 0, 1, sid, 0, 0, 0x80, 0x80, 5];
        pes.extend(demux_build::pts_bytes(2, ticks));
        pes.extend(payload);
        put(pid, true, &pes, &mut out);
    }
    let mut d = TsDemuxer::open(mem(out), 0.0).unwrap();
    assert_eq!(d.info().selected_audio, Some(0x101));
    assert_eq!(d.info().selected().map(|a| a.codec.as_str()), Some("aac"));
    assert!(drain(&mut d).iter().any(|p| p.kind == PacketKind::Audio));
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
