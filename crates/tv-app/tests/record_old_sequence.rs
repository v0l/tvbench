use sha2::{Digest, Sha256};
use tv_app::demux::{ContainerOpener, DemuxOpener, PacketKind};

const FILES: &[&str] = &[
    "bench_clip.mp4",
    "hdr10.mp4",
    "synth_hevc_ac3.mp4",
    "synth_hevc_ac3.mkv",
    "synth_hevc_ac3.ts",
    "synth_h264_eac3.mp4",
    "synth_h264_eac3.mkv",
    "synth_h264_eac3.ts",
];

#[test]
#[ignore]
fn record_the_old_packet_sequence() {
    let mut out = String::new();
    for file in FILES {
        let path = format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"));
        let mut d = ContainerOpener.open(&path, 0.0).unwrap();
        let info = d.info().clone();
        out.push_str(&format!("file {file}\n"));
        if let Some(v) = &info.video {
            out.push_str(&format!("video {} {}x{} depth {}\n", v.codec, v.width, v.height, v.bit_depth));
        }
        for a in &info.audio {
            out.push_str(&format!("audio {} {} ch {} rate {}\n", a.id, a.codec, a.channels, a.sample_rate));
        }
        while let Some(p) = d.next().unwrap() {
            let kind = match p.kind {
                PacketKind::Video => "V",
                PacketKind::Audio => "A",
            };
            let hash = Sha256::digest(&p.chunk.data);
            out.push_str(&format!(
                "{kind} {} {} {} {:x}\n",
                p.chunk.pts_us,
                u8::from(p.chunk.key),
                p.chunk.data.len(),
                u64::from_be_bytes(hash[..8].try_into().unwrap())
            ));
        }
    }
    std::fs::write(
        format!("{}/tests/data/old_packet_sequence.txt", env!("CARGO_MANIFEST_DIR")),
        out,
    )
    .unwrap();
}
