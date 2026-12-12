use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use lumina_video_core::audio::AudioHandle;
use lumina_video_core::media_backend::{AudioOutput, MediaProviders};
use lumina_video_core::media_decoder::MediaAudioDecoder;
use lumina_video_core::media_info::MediaInfoHandle;

use crate::audio_out::{CHANNELS, Output, RATE};
use crate::player::AudioReading;

#[derive(Default)]
pub struct AudioMeter {
    frames: AtomicU64,
    rms_milli: AtomicU32,
    peak_milli: AtomicU32,
}

impl AudioMeter {
    pub fn feed(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let mut peak = 0f32;
        let mut sum = 0f64;
        for s in samples {
            peak = peak.max(s.abs());
            sum += (*s as f64) * (*s as f64);
        }
        let rms = (sum / samples.len() as f64).sqrt();
        self.frames
            .fetch_add((samples.len() / CHANNELS as usize) as u64, Ordering::SeqCst);
        self.rms_milli.store((rms * 1000.0) as u32, Ordering::SeqCst);
        self.peak_milli
            .fetch_max((peak.min(1.0) * 1000.0) as u32, Ordering::SeqCst);
    }

    pub fn reading(&self) -> AudioReading {
        AudioReading {
            frames: self.frames.load(Ordering::SeqCst),
            rms: self.rms_milli.load(Ordering::SeqCst) as f32 / 1000.0,
            peak: self.peak_milli.load(Ordering::SeqCst) as f32 / 1000.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipeStatus {
    pub error: Option<String>,
    pub ended: bool,
    pub codec: Option<String>,
    pub source_rate: u32,
    pub source_channels: u32,
    pub bitrate: Option<u32>,
}

enum Command {
    Play,
    Pause,
    Seek(Duration),
    Select(u32),
    Speed(f32),
}

pub struct Settings {
    pub follow_video_clock: bool,
    pub relative: bool,
    pub origin: Option<Duration>,
}

impl Settings {
    fn decoder_relative(&self) -> bool {
        self.relative && self.origin.is_none()
    }

    pub fn to_timeline(&self, pts: Duration) -> Duration {
        match self.origin {
            Some(origin) if self.relative => pts.saturating_sub(origin),
            _ => pts,
        }
    }

    pub fn to_stream(&self, at: Duration) -> Duration {
        match self.origin {
            Some(origin) if self.relative => at.saturating_add(origin),
            _ => at,
        }
    }
}

pub struct AudioPipe {
    tx: Sender<Command>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    status: Arc<Mutex<PipeStatus>>,
    meter: Arc<AudioMeter>,
}

impl AudioPipe {
    pub fn start(
        url: &str,
        providers: Arc<MediaProviders>,
        handle: AudioHandle,
        media: Option<MediaInfoHandle>,
        settings: Settings,
    ) -> AudioPipe {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(PipeStatus::default()));
        let meter = Arc::new(AudioMeter::default());
        let worker = Worker {
            url: url.to_string(),
            providers,
            handle,
            media,
            settings,
            rx,
            stop: stop.clone(),
            status: status.clone(),
            meter: meter.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("tvbench-audio".into())
            .spawn(move || worker.run())
            .ok();
        AudioPipe {
            tx,
            stop,
            thread,
            status,
            meter,
        }
    }

    pub fn play(&self) {
        let _ = self.tx.send(Command::Play);
    }

    pub fn pause(&self) {
        let _ = self.tx.send(Command::Pause);
    }

    pub fn seek(&self, to: Duration) {
        let _ = self.tx.send(Command::Seek(to));
    }

    pub fn select(&self, track: u32) {
        let _ = self.tx.send(Command::Select(track));
    }

    pub fn set_speed(&self, speed: f32) {
        let _ = self.tx.send(Command::Speed(speed));
    }

    pub fn status(&self) -> PipeStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn meter(&self) -> AudioReading {
        self.meter.reading()
    }
}

impl Drop for AudioPipe {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        crate::audio_sink::clear_live();
    }
}

struct Worker {
    url: String,
    providers: Arc<MediaProviders>,
    handle: AudioHandle,
    media: Option<MediaInfoHandle>,
    settings: Settings,
    rx: Receiver<Command>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<PipeStatus>>,
    meter: Arc<AudioMeter>,
}

pub fn apply_gain(samples: &mut [f32], gain: f32) {
    if gain != 1.0 {
        for s in samples.iter_mut() {
            *s *= gain;
        }
    }
}

pub fn clock_base(pts: Duration, delay_ms: i32) -> Duration {
    if delay_ms >= 0 {
        pts + Duration::from_millis(delay_ms as u64)
    } else {
        pts.saturating_sub(Duration::from_millis(delay_ms.unsigned_abs() as u64))
    }
}

impl Worker {
    fn set_status(&self, f: impl FnOnce(&mut PipeStatus)) {
        f(&mut self.status.lock().unwrap_or_else(|e| e.into_inner()));
    }

    fn run(self) {
        let output = AudioOutput {
            sample_rate: RATE,
            channels: CHANNELS as u16,
        };
        let mut decoder = match MediaAudioDecoder::open_cancellable(
            &self.url,
            self.providers.clone(),
            output,
            self.settings.decoder_relative(),
            self.stop.clone(),
        ) {
            Ok(d) => d,
            Err(e) => {
                log::info!("no audio for this stream: {e}");
                self.handle.set_available(false);
                self.set_status(|s| s.error = Some(e.to_string()));
                return;
            }
        };
        let stream = decoder.stream().clone();
        self.set_status(|s| {
            s.codec = Some(stream.codec.clone());
            s.source_rate = stream.sample_rate;
            s.source_channels = stream.channels;
            s.bitrate = (stream.bit_rate > 0).then_some(stream.bit_rate as u32);
        });
        let mut out = crate::audio_sink::open(&crate::audio_sink::choice());
        log::info!("audio output {} for {}", out.name(), stream.codec);
        self.handle.set_audio_format(RATE, CHANNELS);
        self.handle.set_available(true);
        if !self.settings.follow_video_clock {
            self.handle.start_playback_epoch();
        }
        let mut playing = !self.settings.follow_video_clock;
        let mut reseed = true;
        let mut drop_before: Option<Duration> = None;
        let mut delay = crate::audio_sink::choice().delay_ms;
        let mut speed = 1.0f32;
        while !self.stop.load(Ordering::SeqCst) {
            self.handle.add_samples_played(out.take_played_samples());
            let cmd = if playing {
                self.rx.try_recv().ok()
            } else {
                match self.rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(cmd) = cmd {
                match cmd {
                    Command::Play => {
                        playing = true;
                        out.pause(false);
                    }
                    Command::Pause => {
                        playing = false;
                        out.pause(true);
                    }
                    Command::Seek(to) => {
                        out.flush();
                        if let Err(e) = decoder.seek(self.settings.to_stream(to)) {
                            log::warn!("audio seek: {e}");
                        }
                        drop_before = Some(to);
                        reseed = true;
                        self.set_status(|s| s.ended = false);
                    }
                    Command::Select(track) => {
                        let at = self.handle.position();
                        match decoder.select_track(track) {
                            Ok(()) => {
                                if let Some(m) = &self.media {
                                    m.update(|m| m.selected_audio = Some(track));
                                }
                                out.flush();
                                let _ = decoder.seek(self.settings.to_stream(at));
                                drop_before = Some(at);
                                reseed = true;
                            }
                            Err(e) => log::warn!("audio track {track}: {e}"),
                        }
                    }
                    Command::Speed(s) => {
                        speed = s;
                        decoder.set_output_rate((RATE as f32 / s).round().max(1.0) as u32);
                        self.handle.set_speed(s);
                    }
                }
                continue;
            }
            if !playing {
                continue;
            }
            if self.settings.follow_video_clock && self.handle.playback_epoch().is_none() {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let mut samples = match decoder.decode_next() {
                Ok(Some(mut s)) => {
                    s.pts = self.settings.to_timeline(s.pts);
                    s
                }
                Ok(None) => {
                    if decoder.is_eof() {
                        out.drain();
                        self.set_status(|s| s.ended = true);
                        playing = false;
                    } else {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    continue;
                }
                Err(e) => {
                    log::warn!("audio decode: {e}");
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
            };
            if let Some(target) = drop_before {
                let frames = samples.data.len() / CHANNELS as usize;
                let end = samples.pts
                    + Duration::from_secs_f64(frames as f64 * speed as f64 / RATE as f64);
                if end <= target {
                    continue;
                }
                drop_before = None;
            }
            let now_delay = crate::audio_sink::choice().delay_ms;
            if reseed {
                reseed = false;
                delay = now_delay;
                self.handle.reset_samples_played();
                self.handle.set_audio_base_pts(clock_base(samples.pts, delay));
            } else if now_delay != delay {
                if let Some(base) = self.handle.audio_base_pts() {
                    let shifted = clock_base(base, now_delay - delay);
                    self.handle.set_audio_base_pts(shifted);
                }
                delay = now_delay;
            }
            apply_gain(&mut samples.data, self.handle.effective_volume());
            self.meter.feed(&samples.data);
            if let Err(e) = out.write_clocked(&samples.data, |s| self.handle.add_samples_played(s)) {
                log::warn!("audio output {}: {e}", out.name());
                self.set_status(|s| s.error = Some(e.clone()));
                out = Output::null();
            }
            self.handle.add_samples_played(out.take_played_samples());
            crate::audio_sink::publish(&out);
            crate::audio_probe::sample_runq();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_positive_delay_runs_the_video_clock_ahead_so_audio_is_heard_later() {
        let pts = Duration::from_millis(5000);
        assert_eq!(clock_base(pts, 200), Duration::from_millis(5200));
        assert_eq!(clock_base(pts, -300), Duration::from_millis(4700));
        assert_eq!(clock_base(Duration::from_millis(100), -500), Duration::ZERO);
    }

    #[test]
    fn the_audio_shares_the_video_origin_so_both_timelines_start_together() {
        let video_origin = Duration::from_millis(93_000);
        let shared = Settings {
            follow_video_clock: true,
            relative: true,
            origin: Some(video_origin),
        };
        assert!(!shared.decoder_relative());
        let first_audio_after_late_join = Duration::from_millis(98_300);
        assert_eq!(shared.to_timeline(first_audio_after_late_join), Duration::from_millis(5_300));
        assert_eq!(shared.to_stream(Duration::from_millis(5_300)), first_audio_after_late_join);
        let own = Settings {
            follow_video_clock: false,
            relative: true,
            origin: None,
        };
        assert!(own.decoder_relative());
        assert_eq!(own.to_timeline(Duration::from_millis(7)), Duration::from_millis(7));
    }

    #[test]
    fn mute_and_volume_scale_the_samples() {
        let mut s = vec![0.5f32, -0.5];
        apply_gain(&mut s, 0.5);
        assert_eq!(s, vec![0.25, -0.25]);
        apply_gain(&mut s, 0.0);
        assert_eq!(s, vec![0.0, 0.0]);
    }

    #[test]
    fn the_meter_counts_frames_and_keeps_the_peak() {
        let m = AudioMeter::default();
        m.feed(&[0.5, -0.5, 0.25, 0.25]);
        let r = m.reading();
        assert_eq!(r.frames, 2);
        assert_eq!(r.peak, 0.5);
        assert!(r.rms > 0.3 && r.rms < 0.45, "{}", r.rms);
    }
}
