use hwmedia::{Chunk, Codec, SideData};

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
    fn seek(&mut self, secs: f64) -> Result<(), String>;
    fn select_audio(&mut self, id: i64) -> Result<(), String>;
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
}
