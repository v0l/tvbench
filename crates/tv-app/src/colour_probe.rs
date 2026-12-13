#![allow(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ffmpeg_next as ffmpeg;
use ffmpeg::util::color::TransferCharacteristic;
use ffmpeg::util::frame::side_data::Type as FrameSide;
use tv_core::colour::{ColourInfo, ContentLight, MasteringDisplay, VideoRange};
use tv_core::scan::Interlace;

pub fn path_of(url: &str) -> &str {
    url.strip_prefix("file://").unwrap_or(url)
}

pub fn open_input(url: &str, timeout: Duration) -> Option<ffmpeg::format::context::Input> {
    ffmpeg::init().ok()?;
    let deadline = Instant::now() + timeout;
    let gave_up = Arc::new(AtomicBool::new(false));
    let flag = gave_up.clone();
    ffmpeg::format::input_with_interrupt(path_of(url), move || {
        let over = Instant::now() >= deadline;
        if over {
            flag.store(true, Ordering::Relaxed);
        }
        over
    })
    .ok()
}

pub fn range_of(transfer: TransferCharacteristic) -> Option<VideoRange> {
    match transfer {
        TransferCharacteristic::SMPTE2084 => Some(VideoRange::Hdr10),
        TransferCharacteristic::ARIB_STD_B67 => Some(VideoRange::Hlg),
        TransferCharacteristic::Unspecified | TransferCharacteristic::Reserved0 => None,
        _ => Some(VideoRange::Sdr),
    }
}

fn q(r: Rational) -> f32 {
    if r.den == 0 {
        0.0
    } else {
        r.num as f32 / r.den as f32
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rational {
    num: i32,
    den: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MasteringDisplayMetadata {
    display_primaries: [[Rational; 2]; 3],
    white_point: [Rational; 2],
    min_luminance: Rational,
    max_luminance: Rational,
    has_primaries: i32,
    has_luminance: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ContentLightMetadata {
    max_cll: u32,
    max_fall: u32,
}

fn mastering_of(frame: &ffmpeg::frame::Video) -> Option<MasteringDisplay> {
    let side = frame.side_data(FrameSide::MasteringDisplayMetadata)?;
    let bytes = side.data();
    if bytes.len() < std::mem::size_of::<MasteringDisplayMetadata>() {
        return None;
    }
    let m = unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const MasteringDisplayMetadata) };
    if m.has_luminance == 0 {
        return None;
    }
    let _ = m.has_primaries;
    let p = m.display_primaries;
    let md = MasteringDisplay {
        red: (q(p[0][0]), q(p[0][1])),
        green: (q(p[1][0]), q(p[1][1])),
        blue: (q(p[2][0]), q(p[2][1])),
        white: (q(m.white_point[0]), q(m.white_point[1])),
        max_nits: q(m.max_luminance),
        min_nits: q(m.min_luminance),
    };
    (md.max_nits > 0.0 && md.max_nits > md.min_nits).then_some(md)
}

fn light_of(frame: &ffmpeg::frame::Video) -> Option<ContentLight> {
    let side = frame.side_data(FrameSide::ContentLightLevel)?;
    let bytes = side.data();
    if bytes.len() < std::mem::size_of::<ContentLightMetadata>() {
        return None;
    }
    let l = unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const ContentLightMetadata) };
    (l.max_cll > 0).then_some(ContentLight {
        max_content_nits: l.max_cll as f32,
        max_frame_average_nits: l.max_fall as f32,
    })
}

pub fn interlace_of(frame: &ffmpeg::frame::Video) -> Interlace {
    match (frame.is_interlaced(), frame.is_top_first()) {
        (false, _) => Interlace::None,
        (true, true) => Interlace::TopFirst,
        (true, false) => Interlace::BottomFirst,
    }
}

pub fn colour_of_frame(frame: &ffmpeg::frame::Video) -> Option<ColourInfo> {
    let range = range_of(frame.color_transfer_characteristic())?;
    Some(ColourInfo {
        range,
        mastering: mastering_of(frame),
        light: light_of(frame),
        dovi: None,
    })
}

pub fn probe(url: &str, timeout: Duration) -> Option<ColourInfo> {
    probe_with_caps(url, timeout).0
}

pub fn probe_with_caps(url: &str, timeout: Duration) -> (Option<ColourInfo>, Option<Interlace>) {
    first_frame(url, timeout)
        .map(|f| (colour_of_frame(&f), Some(interlace_of(&f))))
        .unwrap_or((None, None))
}

fn first_frame(url: &str, timeout: Duration) -> Option<ffmpeg::frame::Video> {
    let deadline = Instant::now() + timeout;
    let mut input = open_input(url, timeout)?;
    let stream = input.streams().best(ffmpeg::media::Type::Video)?;
    let index = stream.index();
    let mut ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters()).ok()?;
    ctx.set_threading(ffmpeg::codec::threading::Config::count(2));
    let mut decoder = ctx.decoder().video().ok()?;
    let mut frame = ffmpeg::frame::Video::empty();
    for (s, packet) in input.packets() {
        if Instant::now() >= deadline {
            return None;
        }
        if s.index() != index {
            continue;
        }
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        if decoder.receive_frame(&mut frame).is_ok() {
            return Some(frame);
        }
    }
    let _ = decoder.send_eof();
    decoder.receive_frame(&mut frame).ok().map(|_| frame)
}

pub fn probe_rpu(url: &str, timeout: Duration) -> Option<glass_bench_render::dovi::DoviParams> {
    let deadline = Instant::now() + timeout;
    let mut input = open_input(url, timeout)?;
    let stream = input.streams().best(ffmpeg::media::Type::Video)?;
    if stream.parameters().id() != ffmpeg::codec::Id::HEVC {
        return None;
    }
    let index = stream.index();
    let extradata = stream_extradata(&stream);
    let length_size = (!is_annexb(&extradata))
        .then(|| {
            lumina_video_core::annexb::headers_of(lumina_video_core::annexb::NalCodec::Hevc, &extradata)
                .map(|h| h.nal_length)
        })
        .flatten();
    for (s, packet) in input.packets() {
        if Instant::now() >= deadline {
            return None;
        }
        if s.index() != index {
            continue;
        }
        let Some(data) = packet.data() else {
            continue;
        };
        let annexb = match length_size.filter(|_| !is_annexb(data)) {
            Some(n) => match lumina_video_core::annexb::to_annex_b(
                data,
                n,
                lumina_video_core::annexb::NalCodec::Hevc,
            ) {
                Some((b, _)) => b,
                None => continue,
            },
            None => data.to_vec(),
        };
        if let Some(p) = glass_bench_render::dovi::find_rpu_nals(&annexb)
            .iter()
            .find_map(|nal| glass_bench_render::dovi::DoviParams::from_nal(nal).ok())
        {
            return Some(p);
        }
    }
    None
}

pub fn is_annexb(data: &[u8]) -> bool {
    data.starts_with(&[0, 0, 1]) || data.starts_with(&[0, 0, 0, 1])
}

fn stream_extradata(stream: &ffmpeg::format::stream::Stream) -> Vec<u8> {
    unsafe {
        let par = (*stream.as_ptr()).codecpar;
        if par.is_null() || (*par).extradata.is_null() || (*par).extradata_size <= 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts((*par).extradata, (*par).extradata_size as usize).to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_functions_map_to_ranges() {
        assert_eq!(range_of(TransferCharacteristic::SMPTE2084), Some(VideoRange::Hdr10));
        assert_eq!(range_of(TransferCharacteristic::ARIB_STD_B67), Some(VideoRange::Hlg));
        assert_eq!(range_of(TransferCharacteristic::BT709), Some(VideoRange::Sdr));
        assert_eq!(range_of(TransferCharacteristic::Unspecified), None);
    }

    #[test]
    fn start_codes_mark_annex_b_and_hvcc_does_not() {
        assert!(is_annexb(&[0, 0, 0, 1, 0x40]));
        assert!(is_annexb(&[0, 0, 1, 0x40]));
        assert!(!is_annexb(&[1, 0x01, 0x60, 0, 0]));
        assert!(!is_annexb(&[]));
    }

    #[test]
    fn file_urls_open_as_paths() {
        assert_eq!(path_of("file:///tmp/a.mkv"), "/tmp/a.mkv");
        assert_eq!(path_of("http://h/x.ts"), "http://h/x.ts");
    }

    #[test]
    fn a_missing_file_gives_nothing_quickly() {
        let started = Instant::now();
        assert_eq!(probe_with_caps("/nonexistent/a.mkv", Duration::from_secs(2)), (None, None));
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
