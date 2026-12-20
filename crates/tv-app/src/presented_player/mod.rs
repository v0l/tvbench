#[cfg(any(feature = "webos", feature = "desktop"))]
mod ndl_sink;
#[cfg(any(feature = "webos", feature = "desktop"))]
mod options;
#[cfg(any(feature = "webos", feature = "desktop"))]
mod platform_pcm;
#[cfg(any(feature = "webos", feature = "desktop"))]
mod player;
#[cfg(any(feature = "webos", feature = "desktop"))]
mod seam;
#[cfg(any(feature = "webos", feature = "desktop"))]
pub mod sound_output;

#[cfg(any(feature = "webos", feature = "desktop"))]
pub use ndl_sink::{FeedMode, NdlSink};
#[cfg(any(feature = "webos", feature = "desktop"))]
pub use platform_pcm::platform_audio_of;
#[cfg(any(feature = "webos", feature = "desktop"))]
pub use player::{AudioOutputFactory, Clock, PresentedPlayer, SyncRoute, webos_player};
#[cfg(any(feature = "webos", feature = "desktop"))]
pub use seam::{VideoSeam, hw_codec, packet_pts_us};

use crate::player::Aspect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl VideoRect {
    pub fn full(screen: (u32, u32)) -> VideoRect {
        VideoRect {
            x: 0,
            y: 0,
            width: screen.0.max(1),
            height: screen.1.max(1),
        }
    }
}

pub fn video_rect(video: Option<(u32, u32)>, screen: (u32, u32), aspect: Aspect) -> VideoRect {
    let full = VideoRect::full(screen);
    let Some((vw, vh)) = video.filter(|v| v.0 > 0 && v.1 > 0) else {
        return full;
    };
    if aspect != Aspect::Fit {
        return full;
    }
    let (sw, sh) = (full.width as f64, full.height as f64);
    let scale = (sw / vw as f64).min(sh / vh as f64);
    let w = ((vw as f64 * scale).round() as u32).clamp(1, full.width);
    let h = ((vh as f64 * scale).round() as u32).clamp(1, full.height);
    VideoRect {
        x: ((full.width - w) / 2) as i32,
        y: ((full.height - h) / 2) as i32,
        width: w,
        height: h,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresentedReading {
    pub backend: String,
    pub hardware: bool,
    pub video_codec: String,
    pub profile: Option<String>,
    pub level: Option<String>,
    pub bit_depth: u8,
    pub chroma: Option<&'static str>,
    pub size: (u32, u32),
    pub frame_rate: Option<f32>,
    pub audio_codec: Option<String>,
    pub audio_note: Option<String>,
    pub audio_plan: crate::audio_plan::AudioPlanReading,
    pub dolby_vision: Option<String>,
}

#[cfg(any(feature = "webos", feature = "desktop"))]
fn h264_profile(idc: u8) -> Option<&'static str> {
    Some(match idc {
        66 => "Baseline",
        77 => "Main",
        88 => "Extended",
        100 => "High",
        110 => "High 10",
        122 => "High 4:2:2",
        244 => "High 4:4:4 Predictive",
        _ => return None,
    })
}

#[cfg(any(feature = "webos", feature = "desktop"))]
fn hevc_profile(idc: u8) -> Option<&'static str> {
    Some(match idc {
        1 => "Main",
        2 => "Main 10",
        3 => "Main Still Picture",
        4 => "Range Extensions",
        _ => return None,
    })
}

#[cfg(any(feature = "webos", feature = "desktop"))]
fn chroma_name(format: u8) -> Option<&'static str> {
    Some(match format {
        0 => "4:0:0",
        1 => "4:2:0",
        2 => "4:2:2",
        3 => "4:4:4",
        _ => return None,
    })
}

#[cfg(any(feature = "webos", feature = "desktop"))]
fn level_text(level: u32, per_unit: u32) -> String {
    let (major, minor) = (level / per_unit, (level % per_unit) * 10 / per_unit);
    format!("{major}.{minor}")
}

impl PresentedReading {
    #[cfg(any(feature = "webos", feature = "desktop"))]
    pub fn describe(
        backend: &str,
        hardware: bool,
        codec: &str,
        size: (u32, u32),
        frame_rate: Option<f32>,
        format: lumina_video_core::annexb::VideoFormat,
    ) -> PresentedReading {
        let hevc = matches!(codec, "hevc" | "h265");
        PresentedReading {
            backend: backend.to_string(),
            hardware,
            video_codec: crate::playback_info::video_codec_name(codec),
            profile: format
                .profile_idc
                .and_then(|p| {
                    if hevc {
                        hevc_profile(p)
                    } else {
                        h264_profile(p)
                    }
                })
                .map(str::to_string),
            level: format
                .level_idc
                .map(|l| level_text(l as u32, if hevc { 30 } else { 10 })),
            bit_depth: format.bit_depth.unwrap_or(8),
            chroma: format.chroma_format_idc.and_then(chroma_name),
            size,
            frame_rate: frame_rate.filter(|f| *f > 0.0),
            audio_codec: None,
            audio_note: None,
            audio_plan: Default::default(),
            dolby_vision: None,
        }
    }

    pub fn decoder_text(&self) -> String {
        let kind = if self.hardware {
            "hardware decoder"
        } else {
            "decoder"
        };
        let mut codec = self.video_codec.clone();
        if let Some(p) = &self.profile {
            codec.push(' ');
            codec.push_str(p);
        }
        if let Some(l) = &self.level {
            codec.push_str(&format!(" level {l}"));
        }
        let mut parts = vec![format!("hwmedia {} {kind}", self.backend), codec];
        let mut depth = format!("{} bit", self.bit_depth);
        if let Some(c) = self.chroma {
            depth.push(' ');
            depth.push_str(c);
        }
        parts.push(depth);
        parts.push(format!("{}x{}", self.size.0, self.size.1));
        if let Some(f) = self.frame_rate {
            let fps = format!("{f:.3}");
            parts.push(format!(
                "{} fps",
                fps.trim_end_matches('0').trim_end_matches('.')
            ));
        }
        parts.join(", ")
    }
}

pub trait VideoPlane: Send {
    fn window(&mut self) -> Result<String, String>;
    fn place(&mut self, video: (u32, u32), rect: VideoRect);
    fn render_queue(&mut self) -> Option<u32> {
        None
    }
}
