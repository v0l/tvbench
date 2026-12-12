use hwmedia::{Chunk, Codec, SideData};

pub mod es;
pub mod mkv;
pub mod mp4;
pub mod source;
pub mod threaded;
pub mod ts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketKind {
    Video,
    Audio,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub kind: PacketKind,
    pub chunk: Chunk,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<f32>,
    pub bit_depth: u8,
    pub side_data: Vec<SideData>,
    pub sps: Option<es::SpsInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioInfo {
    pub id: i64,
    pub codec: String,
    pub channels: u16,
    pub sample_rate: u32,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub side_data: Vec<SideData>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub duration_secs: f64,
    pub video: Option<VideoInfo>,
    pub audio: Vec<AudioInfo>,
    pub selected_audio: Option<i64>,
}

impl MediaInfo {
    pub fn selected(&self) -> Option<&AudioInfo> {
        let id = self.selected_audio?;
        self.audio.iter().find(|a| a.id == id)
    }
}

pub trait Demuxer: Send {
    fn info(&self) -> &MediaInfo;
    fn next(&mut self) -> Result<Option<Packet>, String>;
    fn ready(&mut self) -> bool {
        true
    }
    fn seek(&mut self, secs: f64) -> Result<(), String>;
    fn select_audio(&mut self, id: i64) -> Result<(), String>;
    fn fill(&self) -> Option<DemuxFill> {
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DemuxFill {
    pub buffered_bytes: u64,
    pub dry: u64,
    pub read_bytes: u64,
}

pub trait DemuxOpener: Send {
    fn open(&self, url: &str, start_secs: f64) -> Result<Box<dyn Demuxer>, String>;
}

pub struct NoDemuxer;

impl DemuxOpener for NoDemuxer {
    fn open(&self, _url: &str, _start_secs: f64) -> Result<Box<dyn Demuxer>, String> {
        Err("This build has no demuxer for the TV decoder yet, so nothing can be played".into())
    }
}

pub struct ContainerOpener;

pub fn open_container(
    mut src: Box<dyn source::Source>,
    start_secs: f64,
) -> Result<Box<dyn Demuxer>, String> {
    let head = src.read_at(0, 1024)?;
    if ts::looks_like_ts(&head) {
        return Ok(Box::new(ts::TsDemuxer::open(src, start_secs)?));
    }
    if mkv::looks_like_matroska(&head) {
        return Ok(Box::new(mkv::MkvDemuxer::open(src, start_secs)?));
    }
    if mp4::looks_like_mp4(&head) {
        return Ok(Box::new(mp4::Mp4Demuxer::open(src, start_secs)?));
    }
    Err("This file is not an MPEG-TS, MP4 or Matroska stream the TV player understands".into())
}

impl DemuxOpener for ContainerOpener {
    fn open(&self, url: &str, start_secs: f64) -> Result<Box<dyn Demuxer>, String> {
        open_container(source::open_source(url)?, start_secs)
    }
}

pub fn hw_codec(name: &str) -> Codec {
    match name.to_ascii_lowercase().as_str() {
        "h264" | "avc" | "avc1" => Codec::H264,
        "hevc" | "h265" => Codec::Hevc,
        "av1" => Codec::Av1,
        "vp9" => Codec::Vp9,
        "vp8" => Codec::Vp8,
        "aac" => Codec::Aac,
        "opus" => Codec::Opus,
        "mp3" => Codec::Mp3,
        "flac" => Codec::Flac,
        "alac" => Codec::Alac,
        other => Codec::Other(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_names_map_to_hwmedia_codecs() {
        assert_eq!(hw_codec("h264"), Codec::H264);
        assert_eq!(hw_codec("HEVC"), Codec::Hevc);
        assert_eq!(hw_codec("eac3"), Codec::Other("eac3".into()));
    }

    fn decoder_line(file: &str) -> String {
        let path = format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"));
        let d = ContainerOpener.open(&path, 0.0).unwrap();
        let v = d.info().video.clone().unwrap();
        crate::presented_player::PresentedReading::describe("webos", true, &v).decoder_text()
    }

    #[test]
    fn the_presented_decoder_line_reads_profile_level_depth_and_chroma_from_each_container() {
        let mp4 = decoder_line("bench_clip.mp4");
        assert!(mp4.starts_with("hwmedia webos hardware decoder, H.264 High level 3.1, 8 bit 4:2:0, 1280x720"), "{mp4}");
        let mkv = decoder_line("synth_hevc_ac3.mkv");
        assert_eq!(mkv, "hwmedia webos hardware decoder, HEVC Main level 1.0, 8 bit 4:2:0, 128x72");
        let hdr = decoder_line("hdr10.mp4");
        assert!(hdr.contains("HEVC Main 10 level 2.0, 10 bit 4:2:0, 320x180"), "{hdr}");
        let ts = decoder_line("synth_h264_eac3.ts");
        assert!(ts.contains("H.264 Baseline level 1.0, 8 bit 4:2:0, 128x72"), "{ts}");
    }
}
