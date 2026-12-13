use hwmedia::{Chunk, Codec, SideData, VideoDecoderConfig};
use lumina_video_core::annexb::{AnnexB, NalCodec, headers_of};
use lumina_video_core::media_backend::{Packet, StreamInfo, ticks_to_us};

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

pub fn packet_pts_us(packet: &Packet, time_base: (i32, i32), origin_us: i64) -> Option<i64> {
    packet
        .pts
        .or(packet.dts)
        .and_then(|t| ticks_to_us(t, time_base))
        .map(|us| us - origin_us)
}

pub struct VideoSeam {
    stream: usize,
    time_base: (i32, i32),
    origin_us: i64,
    annex_b: Option<AnnexB>,
    config: VideoDecoderConfig,
}

impl VideoSeam {
    pub fn new(video: &StreamInfo, origin: std::time::Duration) -> VideoSeam {
        let kind = NalCodec::of(&video.codec);
        let headers = kind.and_then(|k| headers_of(k, &video.extradata));
        let format = lumina_video_core::ffmpeg_media::video_format(video).unwrap_or_default();
        let sets = headers.as_ref().map(|h| h.sets.clone()).unwrap_or_default();
        VideoSeam {
            stream: video.index,
            time_base: video.time_base,
            origin_us: origin.as_micros() as i64,
            annex_b: kind.map(|k| AnnexB::new(k, headers.as_ref())),
            config: VideoDecoderConfig {
                codec: hw_codec(&video.codec),
                width: video.width,
                height: video.height,
                bit_depth: format.bit_depth.or(video.bit_depth).unwrap_or(8),
                side_data: if sets.is_empty() {
                    Vec::new()
                } else {
                    vec![SideData::ParameterSets(sets)]
                },
                ..Default::default()
            },
        }
    }

    pub fn stream(&self) -> usize {
        self.stream
    }

    pub fn config(&self) -> &VideoDecoderConfig {
        &self.config
    }

    pub fn chunk(&self, packet: &Packet) -> Result<Option<Chunk>, String> {
        if packet.stream != self.stream {
            return Ok(None);
        }
        let Some(pts_us) = packet_pts_us(packet, self.time_base, self.origin_us) else {
            return Ok(None);
        };
        let (data, key) = match &self.annex_b {
            Some(a) => a.access_unit(packet.bytes(), packet.keyframe)?,
            None => (packet.bytes().to_vec(), packet.keyframe),
        };
        Ok(Some(Chunk::new(data, pts_us, key)))
    }
}
