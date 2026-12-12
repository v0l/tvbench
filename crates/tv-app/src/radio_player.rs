use std::sync::Arc;
use std::time::Duration;

use lumina_video_core::audio::AudioHandle;

pub use crate::player::AudioReading;
use crate::audio_pipe::{AudioPipe, Settings};
use crate::player::{PlayerEvent, Track};

pub fn codec_id(tag: &str) -> String {
    let t = tag.to_lowercase();
    if t.contains("layer 2") || t.contains("mp2") {
        "mp2".into()
    } else if t.contains("layer 3") || t.contains("mp3") {
        "mp3".into()
    } else if t.contains("aac") {
        "aac".into()
    } else if t.contains("ac-3") || t.contains("ac3") {
        "ac3".into()
    } else {
        t
    }
}

pub struct RadioCore {
    pipe: AudioPipe,
    handle: AudioHandle,
    last_position_ms: i64,
    paused: bool,
    announced_paused: Option<bool>,
    tracks_sent: bool,
    ended: bool,
    failed: bool,
}

impl RadioCore {
    pub fn start(url: &str, volume: u32, muted: bool) -> Result<RadioCore, String> {
        let providers = lumina_video_core::media_backend::default_providers()
            .ok_or("this build has no audio decoder")?;
        let handle = AudioHandle::new();
        handle.set_volume(volume.min(100));
        handle.set_muted(muted);
        let pipe = AudioPipe::start(
            url,
            Arc::new(providers),
            handle.clone(),
            None,
            Settings {
                follow_video_clock: false,
                relative: true,
                origin: None,
            },
        );
        Ok(RadioCore {
            pipe,
            handle,
            last_position_ms: -1,
            paused: false,
            announced_paused: None,
            tracks_sent: false,
            ended: false,
            failed: false,
        })
    }

    pub fn reading(&self) -> AudioReading {
        self.pipe.meter()
    }

    pub fn set_volume(&self, percent: u32) {
        self.handle.set_volume(percent.min(100));
    }

    pub fn set_muted(&self, muted: bool) {
        self.handle.set_muted(muted);
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if self.paused {
            self.pipe.pause();
        } else {
            self.pipe.play();
        }
    }

    pub fn poll(&mut self) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        let status = self.pipe.status();
        if let Some(e) = status.error.clone().filter(|_| !self.failed)
            && self.pipe.meter().frames == 0
        {
            self.failed = true;
            out.push(PlayerEvent::Failed(format!("Audio error: {e}")));
            return out;
        }
        if status.ended && !self.ended {
            self.ended = true;
            out.push(PlayerEvent::Ended { finished: true });
        }
        let reading = self.pipe.meter();
        if reading.frames == 0 {
            return out;
        }
        if !self.tracks_sent && status.codec.is_some() {
            self.tracks_sent = true;
            let mut t = Track::new(0, "audio");
            t.codec = status.codec.as_deref().map(codec_id);
            t.bitrate = status.bitrate;
            t.sample_rate = Some(status.source_rate).filter(|r| *r > 0);
            t.channels = Some(status.source_channels).filter(|c| *c > 0);
            t.selected = true;
            t.default = true;
            out.push(PlayerEvent::Tracks(vec![t]));
        }
        let pos = self.handle.position();
        let bucket = pos.as_millis() as i64 / 100;
        if bucket != self.last_position_ms {
            self.last_position_ms = bucket;
            out.push(PlayerEvent::Position(pos.as_secs_f64()));
        }
        if self.announced_paused != Some(self.paused) {
            self.announced_paused = Some(self.paused);
            out.push(PlayerEvent::Paused(self.paused));
        }
        out
    }

    pub fn position(&self) -> Duration {
        self.handle.position()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_codec_names_map_to_short_ids() {
        assert_eq!(codec_id("mp2"), "mp2");
        assert_eq!(codec_id("MPEG-1 Layer 2 (MP2)"), "mp2");
        assert_eq!(codec_id("aac"), "aac");
        assert_eq!(codec_id("ac3"), "ac3");
        assert_eq!(codec_id("mp3float"), "mp3");
    }
}
