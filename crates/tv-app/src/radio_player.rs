use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use gstreamer as gst;
use gstreamer::prelude::*;

pub use crate::player::AudioReading;
use crate::player::{PlayerEvent, Track};

#[derive(Default)]
pub struct AudioMeter {
    frames: AtomicU64,
    rms_milli: AtomicU32,
    peak_milli: AtomicU32,
    channels: AtomicU32,
    rate: AtomicU32,
}

impl AudioMeter {
    fn feed(&self, samples: &[i16], channels: u32) {
        if samples.is_empty() || channels == 0 {
            return;
        }
        let mut peak = 0i32;
        let mut sum = 0f64;
        for s in samples {
            let v = (*s as i32).abs();
            peak = peak.max(v);
            sum += (*s as f64) * (*s as f64);
        }
        let rms = (sum / samples.len() as f64).sqrt() / 32768.0;
        self.frames
            .fetch_add((samples.len() as u32 / channels) as u64, Ordering::SeqCst);
        self.rms_milli.store((rms * 1000.0) as u32, Ordering::SeqCst);
        self.peak_milli
            .fetch_max((peak as f32 / 32768.0 * 1000.0) as u32, Ordering::SeqCst);
    }

    pub fn reading(&self) -> AudioReading {
        AudioReading {
            frames: self.frames.load(Ordering::SeqCst),
            rms: self.rms_milli.load(Ordering::SeqCst) as f32 / 1000.0,
            peak: self.peak_milli.load(Ordering::SeqCst) as f32 / 1000.0,
        }
    }
}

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
    pipeline: gst::Element,
    meter: Arc<AudioMeter>,
    last_position_ms: i64,
    paused: bool,
    announced_paused: bool,
    codec: Option<String>,
    bitrate: Option<u32>,
    tracks_sent: Option<(Option<String>, Option<u32>, u32, u32)>,
    ended: bool,
}

impl RadioCore {
    pub fn start(url: &str, volume: u32, muted: bool) -> Result<RadioCore, String> {
        gst::init().map_err(|e| e.to_string())?;
        crate::audio_sink::install(crate::audio_sink::choice());
        let meter = Arc::new(AudioMeter::default());
        let bin = gst::parse::bin_from_description(
            &format!(
                "audioconvert ! audioresample ! capsfilter name=meter caps=audio/x-raw,format=S16LE,layout=interleaved ! {}",
                crate::audio_sink::FACTORY
            ),
            true,
        )
        .map_err(|e| format!("audio chain: {e}"))?;
        if let Some(filter) = bin.by_name("meter")
            && let Some(pad) = filter.static_pad("src")
        {
            let m = meter.clone();
            pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
                if let Some(gst::PadProbeData::Buffer(buf)) = &info.data
                    && let Ok(map) = buf.map_readable()
                {
                    let channels = pad
                        .current_caps()
                        .and_then(|c| c.structure(0).and_then(|s| s.get::<i32>("channels").ok()))
                        .unwrap_or(2) as u32;
                    if let Some(rate) = pad
                        .current_caps()
                        .and_then(|c| c.structure(0).and_then(|s| s.get::<i32>("rate").ok()))
                    {
                        m.rate.store(rate as u32, Ordering::SeqCst);
                    }
                    m.channels.store(channels, Ordering::SeqCst);
                    let samples: Vec<i16> = map
                        .as_slice()
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| i16::from_le_bytes(*b))
                        .collect();
                    m.feed(&samples, channels);
                }
                gst::PadProbeReturn::Ok
            });
        }
        let silent_video = gst::ElementFactory::make("fakesink")
            .build()
            .map_err(|e| e.to_string())?;
        let pipeline = gst::ElementFactory::make("playbin3")
            .property("uri", url)
            .property("audio-sink", &bin)
            .property("video-sink", &silent_video)
            .build()
            .map_err(|e| format!("playbin3: {e}"))?;
        pipeline.set_property_from_str("flags", "audio+soft-volume");
        pipeline.set_property("volume", volume.min(100) as f64 / 100.0);
        pipeline.set_property("mute", muted);
        pipeline
            .set_state(gst::State::Playing)
            .map_err(|e| format!("Pipeline error: {e:?}"))?;
        Ok(RadioCore {
            pipeline,
            meter,
            last_position_ms: -1,
            paused: false,
            announced_paused: false,
            codec: None,
            bitrate: None,
            tracks_sent: None,
            ended: false,
        })
    }

    pub fn reading(&self) -> AudioReading {
        self.meter.reading()
    }

    pub fn set_volume(&self, percent: u32) {
        self.pipeline
            .set_property("volume", percent.min(100) as f64 / 100.0);
    }

    pub fn set_muted(&self, muted: bool) {
        self.pipeline.set_property("mute", muted);
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        let _ = self.pipeline.set_state(if self.paused {
            gst::State::Paused
        } else {
            gst::State::Playing
        });
    }

    pub fn stop(&self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }

    pub fn poll(&mut self) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        if let Some(bus) = self.pipeline.bus() {
            while let Some(msg) = bus.pop_filtered(&[
                gst::MessageType::Error,
                gst::MessageType::Eos,
                gst::MessageType::Tag,
                gst::MessageType::Buffering,
            ]) {
                match msg.view() {
                    gst::MessageView::Buffering(b) => {
                        let _ = self.pipeline.set_state(if b.percent() >= 100 && !self.paused {
                            gst::State::Playing
                        } else {
                            gst::State::Paused
                        });
                    }
                    gst::MessageView::Error(e) => {
                        out.push(PlayerEvent::Failed(format!(
                            "Pipeline error: {}",
                            e.error()
                        )));
                        return out;
                    }
                    gst::MessageView::Eos(_) => {
                        if !self.ended {
                            self.ended = true;
                            out.push(PlayerEvent::Ended { finished: true });
                        }
                    }
                    gst::MessageView::Tag(t) => {
                        let tags = t.tags();
                        if let Some(c) = tags.get::<gst::tags::AudioCodec>() {
                            self.codec = Some(codec_id(c.get()));
                        }
                        if let Some(b) = tags.get::<gst::tags::NominalBitrate>() {
                            self.bitrate = Some(b.get());
                        }
                    }
                    _ => {}
                }
            }
        }
        let reading = self.meter.reading();
        let rate = self.meter.rate.load(Ordering::SeqCst);
        let channels = self.meter.channels.load(Ordering::SeqCst);
        let tracks = (self.codec.clone(), self.bitrate, rate, channels);
        if reading.frames > 0 && self.tracks_sent.as_ref() != Some(&tracks) {
            self.tracks_sent = Some(tracks.clone());
            let mut t = Track::new(0, "audio");
            t.codec = tracks.0;
            t.bitrate = tracks.1;
            t.sample_rate = Some(tracks.2).filter(|r| *r > 0);
            t.channels = Some(tracks.3).filter(|c| *c > 0);
            t.selected = true;
            t.default = true;
            out.push(PlayerEvent::Tracks(vec![t]));
        }
        if reading.frames > 0 {
            let pos = self
                .pipeline
                .query_position::<gst::ClockTime>()
                .map(|p| p.mseconds() as i64)
                .unwrap_or(0);
            let bucket = pos / 100;
            if bucket != self.last_position_ms {
                self.last_position_ms = bucket;
                out.push(PlayerEvent::Position(pos as f64 / 1000.0));
            }
            if !self.announced_paused || self.paused != self.announced_paused_value() {
                self.announced_paused = true;
                out.push(PlayerEvent::Paused(self.paused));
            }
        }
        out
    }

    fn announced_paused_value(&self) -> bool {
        self.paused
    }
}

impl Drop for RadioCore {
    fn drop(&mut self) {
        self.stop();
    }
}
