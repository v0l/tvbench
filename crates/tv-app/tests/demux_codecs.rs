#[path = "common/demux_build.rs"]
mod demux_build;

use demux_build::{Lacing, data, drain, make_mkv_laced, mem};
use tv_app::demux::mkv::MkvDemuxer;
use tv_app::demux::mp4::Mp4Demuxer;
use tv_app::demux::ts::TsDemuxer;
use tv_app::demux::{Demuxer, MediaInfo, PacketKind, open_container};

fn check_hevc_ac3(info: &MediaInfo) {
    let v = info.video.as_ref().unwrap();
    assert_eq!(v.codec, "hevc");
    assert_eq!((v.width, v.height, v.bit_depth), (128, 72, 8));
    assert_eq!(info.audio.len(), 1);
    assert_eq!(info.audio[0].codec, "ac3");
    assert_eq!(info.audio[0].sample_rate, 48000);
    assert_eq!(info.audio[0].channels, 6);
}

fn check_h264_eac3(info: &MediaInfo) {
    let v = info.video.as_ref().unwrap();
    assert_eq!(v.codec, "h264");
    assert_eq!((v.width, v.height), (128, 72));
    assert_eq!(info.audio[0].codec, "eac3");
    assert_eq!(info.audio[0].sample_rate, 48000);
    assert_eq!(info.audio[0].channels, 2);
}

fn check_packets(d: &mut dyn Demuxer, nal_start: &[u8]) {
    let out = drain(d);
    let video: Vec<_> = out.iter().filter(|p| p.kind == PacketKind::Video).collect();
    let audio: Vec<_> = out.iter().filter(|p| p.kind == PacketKind::Audio).collect();
    assert!(video.len() >= 8, "{} video packets", video.len());
    assert!(audio.len() >= 20, "{} audio packets", audio.len());
    assert!(video[0].chunk.key);
    assert!(video[0].chunk.data.starts_with(nal_start));
    assert!(audio.iter().all(|p| p.chunk.data.starts_with(&[0x0B, 0x77])));
}

#[test]
fn hevc_with_ac3_in_mp4_opens_and_yields_annexb_and_ac3_frames() {
    let mut d = Mp4Demuxer::open(mem(data("synth_hevc_ac3.mp4")), 0.0).unwrap();
    check_hevc_ac3(d.info());
    check_packets(&mut d, &[0, 0, 0, 1]);
}

#[test]
fn hevc_with_ac3_in_matroska_opens_and_yields_annexb_and_ac3_frames() {
    let mut d = MkvDemuxer::open(mem(data("synth_hevc_ac3.mkv")), 0.0).unwrap();
    check_hevc_ac3(d.info());
    check_packets(&mut d, &[0, 0, 0, 1]);
}

#[test]
fn hevc_with_ac3_in_transport_stream_opens_and_yields_annexb_and_ac3_frames() {
    let mut d = TsDemuxer::open(mem(data("synth_hevc_ac3.ts")), 0.0).unwrap();
    check_hevc_ac3(d.info());
    check_packets(&mut d, &[0, 0, 0, 1]);
}

#[test]
fn h264_with_eac3_in_mp4_opens_and_yields_eac3_frames() {
    let mut d = Mp4Demuxer::open(mem(data("synth_h264_eac3.mp4")), 0.0).unwrap();
    check_h264_eac3(d.info());
    check_packets(&mut d, &[0, 0, 0, 1]);
}

#[test]
fn h264_with_eac3_in_matroska_opens_and_yields_eac3_frames() {
    let mut d = MkvDemuxer::open(mem(data("synth_h264_eac3.mkv")), 0.0).unwrap();
    check_h264_eac3(d.info());
    check_packets(&mut d, &[0, 0, 0, 1]);
}

#[test]
fn h264_with_eac3_in_transport_stream_opens_and_yields_eac3_frames() {
    let mut d = TsDemuxer::open(mem(data("synth_h264_eac3.ts")), 0.0).unwrap();
    check_h264_eac3(d.info());
    check_packets(&mut d, &[0, 0, 0, 1]);
}

#[test]
fn laced_eac3_blocks_in_matroska_yield_every_frame_in_order() {
    let mut src = Mp4Demuxer::open(mem(data("synth_h264_eac3.mp4")), 0.0).unwrap();
    let info = src.info().clone();
    let packets = drain(&mut src);
    for lacing in [Lacing::Xiph, Lacing::Fixed, Lacing::Ebml] {
        let bytes = make_mkv_laced(&info, &packets, Some((lacing, 6)));
        let mut d = MkvDemuxer::open(mem(bytes), 0.0).unwrap();
        let audio: Vec<_> = drain(&mut d).into_iter().filter(|p| p.kind == PacketKind::Audio).collect();
        let got: Vec<Vec<u8>> = audio.iter().map(|p| p.chunk.data.clone()).collect();
        let plain = make_mkv_laced(&info, &packets, None);
        let want: Vec<Vec<u8>> = drain(&mut MkvDemuxer::open(mem(plain), 0.0).unwrap())
            .into_iter()
            .filter(|p| p.kind == PacketKind::Audio)
            .map(|p| p.chunk.data)
            .collect();
        assert!(want.len() >= 20);
        assert_eq!(got.len(), want.len(), "{lacing:?}");
        assert!(got == want, "{lacing:?}: frames differ");
        assert!(
            audio.windows(2).all(|w| w[1].chunk.pts_us > w[0].chunk.pts_us),
            "{lacing:?}: {:?}",
            audio.iter().map(|p| p.chunk.pts_us).collect::<Vec<_>>()
        );
    }
}

#[test]
fn the_container_opener_picks_each_new_fixture() {
    for name in [
        "synth_hevc_ac3.mp4",
        "synth_hevc_ac3.mkv",
        "synth_hevc_ac3.ts",
        "synth_h264_eac3.mp4",
        "synth_h264_eac3.mkv",
        "synth_h264_eac3.ts",
    ] {
        let d = open_container(mem(data(name)), 0.0).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(d.info().video.is_some(), "{name}");
    }
}
