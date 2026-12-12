#[path = "common/demux_build.rs"]
mod demux_build;

use std::sync::{Arc, Mutex};

use demux_build::{data, drain, mem};
use tv_app::app_audio::{AudioOut, Gate, PcmSink, drift_adjust, video_gate};
use tv_app::demux::es;
use tv_app::demux::ts::TsDemuxer;
use tv_app::demux::{AudioInfo, Demuxer, PacketKind};
use tv_app::soft_audio::{OUT_RATE, Pcm, SoftCodec, SoftDecoder};

fn info(codec: &str, channels: u16, rate: u32) -> AudioInfo {
    AudioInfo {
        id: 1,
        codec: codec.into(),
        channels,
        sample_rate: rate,
        lang: None,
        title: None,
        side_data: Vec::new(),
    }
}

fn tone_strength(pcm: &[f32], rate: u32, hz: f64) -> (f64, f64) {
    let skip = pcm.len() / 2 / 10;
    let (mut re, mut im, mut energy, mut n) = (0.0, 0.0, 0.0, 0.0);
    for (i, left) in pcm.iter().step_by(2).enumerate().skip(skip) {
        let a = 2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64;
        re += *left as f64 * a.cos();
        im += *left as f64 * a.sin();
        energy += (*left as f64).powi(2);
        n += 1.0;
    }
    let tone = 2.0 * (re * re + im * im).sqrt() / n;
    let total = (2.0 * energy / n).sqrt();
    (tone, total)
}

fn decode_all(codec: SoftCodec, name: &str, file: &str, split: fn(&[u8]) -> Vec<Vec<u8>>, ch: u16) -> (Vec<f32>, u32) {
    let mut dec = SoftDecoder::new(codec, &info(name, ch, 48_000)).unwrap();
    let bytes = data(file);
    let mut out = Vec::new();
    let mut rate = 0;
    for frame in split(&bytes) {
        for p in dec.decode(&frame) {
            rate = p.rate;
            out.extend(p.samples);
        }
    }
    assert_eq!(dec.errors, 0);
    (out, rate)
}

fn whole(b: &[u8]) -> Vec<Vec<u8>> {
    b.chunks(417).map(|c| c.to_vec()).collect()
}

fn adts(b: &[u8]) -> Vec<Vec<u8>> {
    es::split_adts(b).into_iter().map(|f| f.to_vec()).collect()
}

fn ac3(b: &[u8]) -> Vec<Vec<u8>> {
    es::split_ac3(b).into_iter().map(|f| f.to_vec()).collect()
}

fn check_tone(pcm: &[f32], rate: u32, hz: f64) {
    let frames = pcm.len() / 2;
    let secs = frames as f64 / rate as f64;
    assert!((secs - 1.0).abs() < 0.07, "{secs} s of audio");
    let (tone, total) = tone_strength(pcm, rate, hz);
    assert!(tone > 0.05, "tone {tone}");
    assert!(tone / total > 0.95, "tone {tone} of {total}");
    let (off, _) = tone_strength(pcm, rate, hz * 1.5);
    assert!(off < tone * 0.05, "off {off}");
}

#[test]
fn aac_lc_decodes_a_one_khz_tone_of_one_second() {
    let (pcm, rate) = decode_all(SoftCodec::Aac, "aac", "tone_1k.aac", adts, 2);
    assert_eq!(rate, 48_000);
    check_tone(&pcm, rate, 1000.0);
}

#[test]
fn aac_at_44100_keeps_its_own_rate_for_the_resampler() {
    let (pcm, rate) = decode_all(SoftCodec::Aac, "aac", "tone_1k_44.aac", adts, 2);
    assert_eq!(rate, 44_100);
    check_tone(&pcm, rate, 1000.0);
}

#[test]
fn mp2_decodes_a_one_khz_tone_from_arbitrary_chunks() {
    let (pcm, rate) = decode_all(SoftCodec::Mp2, "mp2", "tone_1k.mp2", whole, 2);
    check_tone(&pcm, rate, 1000.0);
}

#[test]
fn mp3_decodes_a_one_khz_tone_from_arbitrary_chunks() {
    let (pcm, rate) = decode_all(SoftCodec::Mp3, "mp3", "tone_1k.mp3", whole, 2);
    check_tone(&pcm, rate, 1000.0);
}

#[test]
fn ac3_decodes_a_one_khz_tone() {
    let (pcm, rate) = decode_all(SoftCodec::Ac3, "ac3", "tone_1k.ac3", ac3, 2);
    check_tone(&pcm, rate, 1000.0);
}

#[test]
fn eac3_decodes_a_one_khz_tone() {
    let (pcm, rate) = decode_all(SoftCodec::Eac3, "eac3", "tone_1k.eac3", ac3, 2);
    check_tone(&pcm, rate, 1000.0);
}

#[test]
fn ac3_five_one_folds_down_to_stereo_with_the_tone_intact() {
    let (pcm, rate) = decode_all(SoftCodec::Ac3, "ac3", "tone_1k_51.ac3", ac3, 6);
    let (tone, total) = tone_strength(&pcm, rate, 1000.0);
    assert!(tone > 0.05 && tone / total > 0.9, "{tone} {total}");
    assert!(pcm.iter().all(|v| v.abs() <= 1.0));
}

#[test]
fn the_recorded_mp2_radio_stream_decodes_to_its_duration() {
    let mut d = TsDemuxer::open(mem(data("synth_radio_mp2.ts")), 0.0).unwrap();
    let a = d.info().audio[0].clone();
    let mut dec = SoftDecoder::new(SoftCodec::from_name(&a.codec).unwrap(), &a).unwrap();
    let mut frames = 0usize;
    for p in drain(&mut d) {
        assert_eq!(p.kind, PacketKind::Audio);
        for pcm in dec.decode(&p.chunk.data) {
            frames += pcm.frames();
        }
    }
    let secs = frames as f64 / 48_000.0;
    assert!((secs - 5.78).abs() < 0.25, "{secs}");
    assert_eq!(dec.errors, 0);
}

#[test]
fn the_recorded_aac_radio_stream_decodes_to_its_duration() {
    let mut d = TsDemuxer::open(mem(data("synth_radio_aac.ts")), 0.0).unwrap();
    let a = d.info().audio[0].clone();
    let mut dec = SoftDecoder::new(SoftCodec::Aac, &a).unwrap();
    let mut frames = 0usize;
    for p in drain(&mut d) {
        for pcm in dec.decode(&p.chunk.data) {
            frames += pcm.frames();
        }
    }
    let secs = frames as f64 / 48_000.0;
    assert!((secs - 5.84).abs() < 0.25, "{secs}");
}

#[test]
fn ac3_and_eac3_tracks_of_the_synthetic_videos_decode() {
    for (file, codec, name) in [
        ("synth_hevc_ac3.ts", SoftCodec::Ac3, "ac3"),
        ("synth_h264_eac3.ts", SoftCodec::Eac3, "eac3"),
    ] {
        let mut d = TsDemuxer::open(mem(data(file)), 0.0).unwrap();
        let a = d.info().audio[0].clone();
        assert_eq!(a.codec, name);
        let mut dec = SoftDecoder::new(codec, &a).unwrap();
        let mut frames = 0usize;
        for p in drain(&mut d) {
            if p.kind == PacketKind::Audio {
                for pcm in dec.decode(&p.chunk.data) {
                    frames += pcm.frames();
                }
            }
        }
        assert!(frames > 1536, "{file} {frames}");
        assert_eq!(dec.errors, 0, "{file}");
    }
}

#[test]
fn a_damaged_frame_is_counted_and_the_stream_goes_on() {
    let bytes = data("tone_1k.aac");
    let mut frames = es::split_adts(&bytes).into_iter().map(|f| f.to_vec()).collect::<Vec<_>>();
    let mid = frames.len() / 2;
    for b in frames[mid].iter_mut().skip(9) {
        *b = 0xA5;
    }
    let mut dec = SoftDecoder::new(SoftCodec::Aac, &info("aac", 2, 48_000)).unwrap();
    let mut total = 0usize;
    for f in &frames {
        total += dec.decode(f).iter().map(Pcm::frames).sum::<usize>();
    }
    assert!(total > 40_000, "{total}");
}

#[derive(Default)]
struct SinkState {
    written: u64,
    played: u64,
    capacity: usize,
    flushed: u32,
    samples: Vec<f32>,
}

#[derive(Clone)]
struct FakeSink(Arc<Mutex<SinkState>>);

impl FakeSink {
    fn new(capacity: usize) -> FakeSink {
        FakeSink(Arc::new(Mutex::new(SinkState { capacity, ..SinkState::default() })))
    }

    fn play(&self, frames: u64) {
        let mut s = self.0.lock().unwrap();
        s.played = (s.played + frames).min(s.written);
    }
}

impl PcmSink for FakeSink {
    fn name(&self) -> String {
        "fake".into()
    }
    fn space_frames(&self) -> usize {
        let s = self.0.lock().unwrap();
        s.capacity.saturating_sub((s.written - s.played) as usize)
    }
    fn write(&mut self, interleaved: &[f32]) {
        let mut s = self.0.lock().unwrap();
        s.written += (interleaved.len() / 2) as u64;
        s.samples.extend_from_slice(interleaved);
    }
    fn delay_frames(&self) -> u64 {
        let s = self.0.lock().unwrap();
        s.written - s.played
    }
    fn flush(&mut self) {
        let mut s = self.0.lock().unwrap();
        s.played = s.written;
        s.flushed += 1;
    }
}

fn adts_packets() -> Vec<Vec<u8>> {
    adts(&data("tone_1k.aac"))
}

fn out_with(sink: FakeSink) -> AudioOut {
    let dec = SoftDecoder::new(SoftCodec::Aac, &info("aac", 2, 48_000)).unwrap();
    AudioOut::new(dec, Box::new(sink))
}

#[test]
fn the_audio_clock_is_the_position_of_what_has_been_played() {
    let sink = FakeSink::new(48_000);
    let mut out = out_with(sink.clone());
    assert_eq!(out.clock_us(), None);
    let mut pts = 2_000_000i64;
    for p in adts_packets().iter().take(20) {
        out.push_packet(p, pts);
        pts += 21_333;
    }
    out.pump();
    let written = sink.0.lock().unwrap().written;
    assert!(written > 0);
    let c0 = out.clock_us().unwrap();
    assert!((c0 - 2_000_000).abs() < 2_000, "{c0}");
    sink.play(12_000);
    let c1 = out.clock_us().unwrap();
    assert!((c1 - 2_250_000).abs() < 3_000, "{c1}");
}

#[test]
fn a_paused_clock_holds_still_while_the_sink_drains() {
    let sink = FakeSink::new(48_000);
    let mut out = out_with(sink.clone());
    for (i, p) in adts_packets().iter().take(20).enumerate() {
        out.push_packet(p, i as i64 * 21_333);
    }
    out.pump();
    sink.play(10_000);
    out.set_paused(true);
    let held = out.clock_us().unwrap();
    sink.play(10_000);
    assert_eq!(out.clock_us().unwrap(), held);
    out.set_paused(false);
    assert!(out.clock_us().unwrap() >= held);
}

#[test]
fn video_follows_the_audio_clock_late_dropped_early_waits() {
    let clock = Some(10_000_000);
    assert_eq!(video_gate(10_000_000, false, clock, false), Gate::Submit);
    assert_eq!(video_gate(10_050_000, false, clock, false), Gate::Submit);
    assert_eq!(video_gate(10_400_000, false, clock, false), Gate::Wait);
    assert_eq!(video_gate(9_800_000, false, clock, false), Gate::Drop);
    assert_eq!(video_gate(9_950_000, false, clock, false), Gate::Submit);
    assert_eq!(video_gate(10_000_000, false, None, false), Gate::Wait);
}

#[test]
fn b_frames_in_decode_order_are_released_one_per_frame_interval() {
    let decode_order = [829_078_000, 829_162_000, 829_120_000, 829_245_000, 829_203_000, 829_328_000, 829_287_000];
    let mut pacer = tv_app::app_audio::DecodePacer::default();
    for p in decode_order {
        pacer.push(p);
    }
    let mut deadlines = Vec::new();
    for _ in decode_order {
        deadlines.push(pacer.deadline().unwrap());
        pacer.release();
    }
    let gaps: Vec<i64> = deadlines.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|g| (40_000..=44_000).contains(g)), "{gaps:?}");
    assert_eq!(pacer.deadline(), None);
}

#[test]
fn after_a_drop_only_a_key_frame_resumes_the_picture() {
    let clock = Some(10_000_000);
    assert_eq!(video_gate(10_000_000, false, clock, true), Gate::Drop);
    assert_eq!(video_gate(10_000_000, true, clock, true), Gate::Submit);
}

#[test]
fn the_queue_is_bounded_and_the_demuxer_is_held_back() {
    let sink = FakeSink::new(4_800);
    let mut out = out_with(sink);
    let mut pushed = 0;
    let packets = adts_packets();
    for p in packets.iter().cycle().take(2000) {
        if !out.has_room() {
            break;
        }
        out.push_packet(p, 0);
        pushed += 1;
    }
    assert!(pushed < 2000, "{pushed}");
    assert!(pushed > 10);
}

#[test]
fn an_underrun_is_counted_once_and_playback_resumes() {
    let sink = FakeSink::new(48_000);
    let mut out = out_with(sink.clone());
    let packets = adts_packets();
    for (i, p) in packets.iter().take(10).enumerate() {
        out.push_packet(p, i as i64 * 21_333);
    }
    out.pump();
    sink.play(u64::MAX / 4);
    out.pump();
    out.pump();
    assert_eq!(out.stats().underruns, 1);
    for (i, p) in packets.iter().skip(10).take(10).enumerate() {
        out.push_packet(p, (10 + i) as i64 * 21_333);
    }
    out.pump();
    sink.play(u64::MAX / 4);
    out.pump();
    assert_eq!(out.stats().underruns, 2);
}

#[test]
fn the_end_of_the_stream_is_not_an_underrun() {
    let sink = FakeSink::new(48_000);
    let mut out = out_with(sink.clone());
    for (i, p) in adts_packets().iter().take(10).enumerate() {
        out.push_packet(p, i as i64 * 21_333);
    }
    out.pump();
    out.finish();
    sink.play(u64::MAX / 4);
    out.pump();
    assert_eq!(out.stats().underruns, 0);
    assert!(out.is_drained());
}

#[test]
fn drift_correction_stays_inside_half_a_percent_and_points_the_right_way() {
    let target = 14_400;
    assert!((drift_adjust(target) - 1.0).abs() < 1e-9);
    assert!(drift_adjust(target * 4) > 1.0 && drift_adjust(target * 4) <= 1.005);
    assert!(drift_adjust(0) < 1.0 && drift_adjust(0) >= 0.995);
}

#[test]
fn a_fast_source_clock_over_an_hour_is_absorbed_by_the_resampler() {
    let mut fill: i64 = 14_400;
    let source_per_tick = 48_000.0 * 1.0003 / 10.0;
    let sink_per_tick = 4_800.0;
    for _ in 0..(3600 * 10) {
        let adjust = drift_adjust(fill.max(0) as u64);
        let made = source_per_tick / adjust;
        fill += (made - sink_per_tick) as i64;
    }
    assert!((fill - 14_400).abs() < 4_800, "{fill}");
}

#[test]
fn a_seek_clears_the_queue_and_the_sink() {
    let sink = FakeSink::new(48_000);
    let mut out = out_with(sink.clone());
    for (i, p) in adts_packets().iter().take(10).enumerate() {
        out.push_packet(p, i as i64 * 21_333);
    }
    out.pump();
    out.reset();
    assert_eq!(sink.0.lock().unwrap().flushed, 1);
    assert_eq!(out.clock_us(), None);
}

#[test]
fn the_description_names_the_decoder_and_the_output() {
    let out = out_with(FakeSink::new(100));
    assert_eq!(
        out.description(),
        format!("decoded by the app (AAC), output fake {OUT_RATE} Hz stereo")
    );
}
