use std::time::{Duration, Instant};

use ffmpeg_next as ffmpeg;
use tv_core::audio_desc::{PmtAudio, PmtFinder};
use tv_core::scan::{ScanCodec, StreamFacts, scan_h264, scan_mpeg2};

const KEEP_BYTES: usize = 700_000;
const WANT_SPAN: Duration = Duration::from_millis(2500);
const MAX_BYTES: usize = 6_000_000;
const PMT_BYTES: usize = 188 * 4096;

pub struct ProbeResult {
    pub facts: StreamFacts,
    pub audio: Vec<PmtAudio>,
}

pub fn scan_codec(id: ffmpeg::codec::Id) -> Option<ScanCodec> {
    match id {
        ffmpeg::codec::Id::H264 => Some(ScanCodec::H264),
        ffmpeg::codec::Id::MPEG2VIDEO => Some(ScanCodec::Mpeg2),
        _ => None,
    }
}

pub fn pmt_audio_in(ts: &[u8]) -> Vec<PmtAudio> {
    let mut finder = PmtFinder::default();
    let start = ts.iter().position(|b| *b == 0x47).unwrap_or(0);
    let mut found = Vec::new();
    for packet in ts[start..].as_chunks::<188>().0 {
        if let Some(audio) = finder.push(packet) {
            found = audio;
            break;
        }
    }
    found
}

fn head_bytes(url: &str, timeout: Duration) -> Vec<u8> {
    use std::io::Read;
    let path = crate::colour_probe::path_of(url);
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        let mut buf = Vec::new();
        if let Ok(f) = std::fs::File::open(path) {
            let _ = f.take(PMT_BYTES as u64).read_to_end(&mut buf);
        }
        return buf;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .into();
    let Ok(resp) = agent.get(url).call() else {
        return Vec::new();
    };
    let mut buf = Vec::new();
    let _ = resp
        .into_body()
        .into_reader()
        .take(PMT_BYTES as u64)
        .read_to_end(&mut buf);
    buf
}

pub fn probe(url: &str, timeout: Duration) -> Option<ProbeResult> {
    let deadline = Instant::now() + timeout;
    let mut input = crate::colour_probe::open_input(url, timeout)?;
    let stream = input.streams().best(ffmpeg::media::Type::Video)?;
    let codec = scan_codec(stream.parameters().id())?;
    let index = stream.index();
    let tb = stream.time_base();
    let is_ts = input.format().name().contains("mpegts");
    let mut kept: Vec<u8> = Vec::new();
    let mut total = 0usize;
    let mut first_ts: Option<i64> = None;
    let mut last_ts: Option<i64> = None;
    let secs = |t: i64| t as f64 * tb.numerator() as f64 / tb.denominator().max(1) as f64;
    for (s, packet) in input.packets() {
        if Instant::now() >= deadline || total >= MAX_BYTES {
            break;
        }
        if s.index() != index {
            continue;
        }
        let Some(data) = packet.data() else {
            continue;
        };
        if let Some(t) = packet.dts().or(packet.pts()) {
            first_ts.get_or_insert(t);
            last_ts = Some(t);
        }
        total += data.len();
        if kept.len() < KEEP_BYTES {
            kept.extend_from_slice(data);
        }
        if let (Some(a), Some(b)) = (first_ts, last_ts)
            && secs(b - a) >= WANT_SPAN.as_secs_f64()
            && kept.len() >= KEEP_BYTES / 4
        {
            break;
        }
    }
    drop(input);
    let scan = match codec {
        ScanCodec::H264 => scan_h264(&kept)?,
        ScanCodec::Mpeg2 => scan_mpeg2(&kept)?,
    };
    let mut facts = StreamFacts::from_scan(&scan);
    facts.bitrate = match (first_ts, last_ts) {
        (Some(a), Some(b)) if b > a => {
            let span = secs(b - a);
            (span >= 0.5).then(|| (total as f64 * 8.0 / span) as u64)
        }
        _ => None,
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    let audio = if is_ts && !remaining.is_zero() {
        pmt_audio_in(&head_bytes(url, remaining))
    } else {
        Vec::new()
    };
    Some(ProbeResult { facts, audio })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_codecs_the_scanner_reads_are_scanned() {
        assert_eq!(scan_codec(ffmpeg::codec::Id::H264), Some(ScanCodec::H264));
        assert_eq!(scan_codec(ffmpeg::codec::Id::MPEG2VIDEO), Some(ScanCodec::Mpeg2));
        assert_eq!(scan_codec(ffmpeg::codec::Id::HEVC), None);
    }

    #[test]
    fn bytes_without_a_pmt_give_no_audio_kinds() {
        assert!(pmt_audio_in(&[0u8; 188 * 4]).is_empty());
        assert!(pmt_audio_in(&[]).is_empty());
    }
}
