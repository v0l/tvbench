use std::time::{Duration, Instant};

use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};

pub const RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
const BUFFER_US: u32 = 200_000;

pub fn playable_device(device: &str) -> String {
    match device.strip_prefix("hw:") {
        Some(rest) => format!("plughw:{rest}"),
        None => device.to_string(),
    }
}

pub fn pipewire_node(node: &str) -> String {
    format!("pipewire:NODE={node}")
}

pub struct Report {
    pub underruns: u64,
    pub queued_ms: Option<u32>,
}

enum Kind {
    Alsa { pcm: PCM, buffer_frames: u64 },
    Null { started: Option<Instant>, paused_at: Option<Instant>, paused_for: Duration },
    Queued { delay_frames: u64, period_frames: Option<usize> },
}

pub struct Output {
    kind: Kind,
    written: u64,
    underruns: u64,
    played_reported: u64,
    name: String,
}

impl Output {
    pub fn null() -> Output {
        Output {
            kind: Kind::Null {
                started: None,
                paused_at: None,
                paused_for: Duration::ZERO,
            },
            written: 0,
            underruns: 0,
            played_reported: 0,
            name: "null".into(),
        }
    }

    pub fn queued(delay_frames: u64) -> Output {
        Output {
            kind: Kind::Queued {
                delay_frames,
                period_frames: None,
            },
            written: 0,
            underruns: 0,
            played_reported: 0,
            name: "queued".into(),
        }
    }

    pub fn queued_with_period(delay_frames: u64, period_frames: usize) -> Output {
        Output {
            kind: Kind::Queued {
                delay_frames,
                period_frames: Some(period_frames),
            },
            ..Output::queued(delay_frames)
        }
    }

    pub fn open(device: &str) -> Result<Output, String> {
        let pcm = PCM::new(device, Direction::Playback, false)
            .map_err(|e| format!("{device}: {e}"))?;
        let buffer_frames = {
            let hw = HwParams::any(&pcm).map_err(|e| format!("{device}: {e}"))?;
            hw.set_channels(CHANNELS)
                .map_err(|e| format!("{device}: stereo refused: {e}"))?;
            hw.set_rate(RATE, ValueOr::Nearest)
                .map_err(|e| format!("{device}: {RATE} Hz refused: {e}"))?;
            hw.set_format(Format::float())
                .or_else(|_| hw.set_format(Format::s16()))
                .map_err(|e| format!("{device}: no float or 16 bit format: {e}"))?;
            hw.set_access(Access::RWInterleaved)
                .map_err(|e| format!("{device}: {e}"))?;
            let _ = hw.set_buffer_time_near(BUFFER_US, ValueOr::Nearest);
            pcm.hw_params(&hw).map_err(|e| format!("{device}: {e}"))?;
            if let Ok(sw) = pcm.sw_params_current() {
                let period = pcm.hw_params_current().ok().and_then(|h| h.get_period_size().ok());
                let _ = sw.set_start_threshold(period.unwrap_or(1).max(1));
                let _ = pcm.sw_params(&sw);
            }
            let current = pcm.hw_params_current().map_err(|e| format!("{device}: {e}"))?;
            current.get_buffer_size().unwrap_or(0).max(0) as u64
        };
        Ok(Output {
            kind: Kind::Alsa { pcm, buffer_frames },
            written: 0,
            underruns: 0,
            played_reported: 0,
            name: device.to_string(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_null(&self) -> bool {
        matches!(self.kind, Kind::Null { .. })
    }

    pub fn buffer_ms(&self) -> Option<u32> {
        match &self.kind {
            Kind::Alsa { buffer_frames, .. } => Some((buffer_frames * 1000 / RATE as u64) as u32),
            Kind::Null { .. } => None,
            Kind::Queued { delay_frames, .. } => Some((delay_frames * 1000 / RATE as u64) as u32),
        }
    }

    pub fn period_frames(&self) -> Option<usize> {
        match &self.kind {
            Kind::Alsa { pcm, .. } => pcm
                .hw_params_current()
                .ok()
                .and_then(|h| h.get_period_size().ok())
                .filter(|p| *p > 0)
                .map(|p| p as usize),
            Kind::Queued { period_frames, .. } => *period_frames,
            Kind::Null { .. } => None,
        }
    }

    pub fn write_clocked(
        &mut self,
        interleaved: &[f32],
        mut played: impl FnMut(u64),
    ) -> Result<(), String> {
        let step = self.period_frames().unwrap_or(usize::MAX / 4) * CHANNELS as usize;
        for chunk in interleaved.chunks(step.max(CHANNELS as usize)) {
            self.write(chunk)?;
            played(self.take_played_samples());
        }
        Ok(())
    }

    pub fn write(&mut self, interleaved: &[f32]) -> Result<(), String> {
        let frames = (interleaved.len() / CHANNELS as usize) as u64;
        match &mut self.kind {
            Kind::Alsa { pcm, .. } => write_alsa(pcm, interleaved, &mut self.underruns)?,
            Kind::Queued { .. } => {}
            Kind::Null { started, paused_for, .. } => {
                let start = *started.get_or_insert_with(Instant::now);
                let due = Duration::from_secs_f64((self.written + frames) as f64 / RATE as f64);
                let ahead = due.saturating_sub(start.elapsed().saturating_sub(*paused_for));
                let slack = Duration::from_secs_f64(frames as f64 / RATE as f64);
                if ahead > slack {
                    std::thread::sleep(ahead - slack);
                }
            }
        }
        self.written += frames;
        Ok(())
    }

    pub fn played_frames(&self) -> u64 {
        match &self.kind {
            Kind::Alsa { pcm, .. } => {
                let delay = pcm.delay().unwrap_or(0).max(0) as u64;
                self.written.saturating_sub(delay)
            }
            Kind::Queued { delay_frames, .. } => self.written.saturating_sub(*delay_frames),
            Kind::Null { started, paused_at, paused_for } => {
                let Some(start) = started else {
                    return 0;
                };
                let now = paused_at.unwrap_or_else(Instant::now);
                let elapsed = now.saturating_duration_since(*start).saturating_sub(*paused_for);
                ((elapsed.as_secs_f64() * RATE as f64) as u64).min(self.written)
            }
        }
    }

    pub fn take_played_samples(&mut self) -> u64 {
        let played = self.played_frames().max(self.played_reported);
        let delta = played - self.played_reported;
        self.played_reported = played;
        delta * CHANNELS as u64
    }

    pub fn pause(&mut self, on: bool) {
        match &mut self.kind {
            Kind::Alsa { pcm, .. } => {
                if pcm.hw_params_current().is_ok_and(|h| h.can_pause()) {
                    let _ = pcm.pause(on);
                }
            }
            Kind::Null { paused_at, paused_for, .. } => match (on, paused_at.take()) {
                (true, None) => *paused_at = Some(Instant::now()),
                (true, Some(at)) => *paused_at = Some(at),
                (false, Some(at)) => *paused_for += at.elapsed(),
                (false, None) => {}
            },
            Kind::Queued { .. } => {}
        }
    }

    pub fn flush(&mut self) {
        if let Kind::Alsa { pcm, .. } = &self.kind {
            let _ = pcm.drop();
            let _ = pcm.prepare();
        }
        if let Kind::Null { started, paused_at, paused_for } = &mut self.kind {
            *started = None;
            *paused_at = None;
            *paused_for = Duration::ZERO;
        }
        self.written = 0;
        self.played_reported = 0;
    }

    pub fn drain(&mut self) {
        if let Kind::Alsa { pcm, .. } = &self.kind {
            let _ = pcm.drain();
        }
    }

    pub fn report(&self) -> Report {
        Report {
            underruns: self.underruns,
            queued_ms: Some(
                ((self.written.saturating_sub(self.played_frames())) * 1000 / RATE as u64) as u32,
            ),
        }
    }
}

fn write_alsa(pcm: &PCM, interleaved: &[f32], underruns: &mut u64) -> Result<(), String> {
    let float = pcm
        .hw_params_current()
        .ok()
        .and_then(|h| h.get_format().ok())
        .is_some_and(|f| f == Format::float());
    let s16: Vec<i16> = if float {
        Vec::new()
    } else {
        interleaved
            .iter()
            .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
            .collect()
    };
    let channels = CHANNELS as usize;
    let mut at = 0usize;
    while at < interleaved.len() {
        let result = if float {
            pcm.io_f32().and_then(|io| io.writei(&interleaved[at..]))
        } else {
            pcm.io_i16().and_then(|io| io.writei(&s16[at..]))
        };
        match result {
            Ok(frames) => at += frames * channels,
            Err(e) if e.errno() == libc::EPIPE => {
                *underruns += 1;
                pcm.try_recover(e, true).map_err(|e| e.to_string())?;
            }
            Err(e) => {
                pcm.try_recover(e, true).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

pub fn tone(seconds: f32, hz: f32, level: f32) -> Vec<f32> {
    let frames = (seconds * RATE as f32) as usize;
    (0..frames)
        .flat_map(|i| {
            let v = (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin() * level;
            [v, v]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raw_hw_device_is_opened_through_plughw_so_the_stream_is_converted() {
        assert_eq!(
            playable_device("hw:CARD=vc4hdmi0,DEV=0"),
            "plughw:CARD=vc4hdmi0,DEV=0"
        );
        assert_eq!(playable_device("plughw:CARD=x,DEV=0"), "plughw:CARD=x,DEV=0");
        assert_eq!(playable_device("default"), "default");
    }

    #[test]
    fn the_null_output_plays_in_real_time_and_counts_what_was_heard() {
        let mut out = Output::null();
        let started = Instant::now();
        for _ in 0..10 {
            out.write(&tone(0.02, 440.0, 0.1)).unwrap();
        }
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(170), "{elapsed:?}");
        assert!(out.played_frames() <= out.written);
        let samples = out.take_played_samples();
        assert!(samples > 0);
        assert!(out.take_played_samples() < samples);
    }

    #[test]
    fn a_paused_null_output_stops_its_clock() {
        let mut out = Output::null();
        out.write(&tone(0.05, 440.0, 0.1)).unwrap();
        out.pause(true);
        let at = out.played_frames();
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(out.played_frames(), at);
        out.pause(false);
    }

    #[test]
    fn the_clock_counts_only_what_left_the_device_queue() {
        let delay = 4504;
        let mut out = Output::queued(delay);
        let handle = lumina_video_core::audio::AudioHandle::new();
        handle.set_audio_format(RATE, CHANNELS);
        handle.set_audio_base_pts(Duration::from_secs(10));
        handle.start_playback_epoch();
        let block = 1152;
        for _ in 0..100 {
            out.write(&vec![0.0; block * CHANNELS as usize]).unwrap();
            handle.add_samples_played(out.take_played_samples());
        }
        let written = Duration::from_secs_f64((100 * block) as f64 / RATE as f64);
        let queued = Duration::from_secs_f64(delay as f64 / RATE as f64);
        let audio_present = Duration::from_secs(10) + written - queued;
        let period = Duration::from_secs_f64(256.0 / RATE as f64);
        let video_present = audio_present;
        let offset = handle.position().abs_diff(video_present);
        assert!(offset <= period, "clock {:?} want {audio_present:?}", handle.position());
        assert_eq!(out.report().queued_ms, Some((delay * 1000 / RATE as u64) as u32));
    }

    #[test]
    fn the_clock_moves_one_device_period_at_a_time_not_one_decoded_block() {
        let period = 256;
        let mut out = Output::queued_with_period(4504, period);
        out.write(&vec![0.0; 4504 * CHANNELS as usize]).unwrap();
        out.take_played_samples();
        let mp2_block = 1152;
        let mut steps = Vec::new();
        out.write_clocked(&vec![0.0; mp2_block * CHANNELS as usize], |s| {
            steps.push(s / CHANNELS as u64)
        })
        .unwrap();
        assert_eq!(steps.iter().sum::<u64>(), mp2_block as u64);
        assert!(
            steps.iter().all(|s| *s <= period as u64),
            "the clock jumped {steps:?} frames at once"
        );
    }

    #[test]
    fn a_300_ms_device_queue_is_taken_off_the_clock_within_one_video_frame() {
        let delay = 300 * RATE as u64 / 1000;
        let mut out = Output::queued(delay);
        let handle = lumina_video_core::audio::AudioHandle::new();
        handle.set_audio_format(RATE, CHANNELS);
        let trim_ms = 50;
        handle.set_audio_base_pts(crate::audio_pipe::clock_base(Duration::from_secs(10), trim_ms));
        handle.start_playback_epoch();
        let block = 1152;
        for _ in 0..200 {
            out.write(&vec![0.0; block * CHANNELS as usize]).unwrap();
            handle.add_samples_played(out.take_played_samples());
        }
        let written = Duration::from_secs_f64((200 * block) as f64 / RATE as f64);
        let heard = Duration::from_secs(10) + written - Duration::from_millis(300);
        let frame = Duration::from_millis(40);
        let shown_with_trim = heard + Duration::from_millis(trim_ms as u64);
        assert!(handle.position().abs_diff(shown_with_trim) <= frame, "{:?} want {shown_with_trim:?}", handle.position());
        let without_compensation = Duration::from_secs(10) + written + Duration::from_millis(trim_ms as u64);
        assert!(handle.position().abs_diff(without_compensation) >= Duration::from_millis(250));
    }

    #[test]
    fn a_device_that_does_not_exist_reports_its_name() {
        let err = Output::open("hw:CARD=nosuchcard,DEV=0").err().unwrap();
        assert!(err.contains("nosuchcard"), "{err}");
    }
}
