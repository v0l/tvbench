use hwmedia::SideData;
use symphonia_bundle_mp3::MpaDecoder;
use symphonia_core::audio::SampleBuffer;
use symphonia_core::codecs::{
    CODEC_TYPE_MP2, CODEC_TYPE_MP3, CodecParameters, CodecType, Decoder, DecoderOptions,
};
use symphonia_core::formats::Packet;

use crate::demux::AudioInfo;

pub const OUT_RATE: u32 = 48_000;
pub const OUT_CHANNELS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftCodec {
    Aac,
    Ac3,
    Eac3,
    Mp2,
    Mp3,
}

impl SoftCodec {
    pub fn from_name(name: &str) -> Option<SoftCodec> {
        match name.to_ascii_lowercase().as_str() {
            "aac" => Some(SoftCodec::Aac),
            "ac3" | "ac-3" => Some(SoftCodec::Ac3),
            "eac3" | "ec-3" => Some(SoftCodec::Eac3),
            "mp2" => Some(SoftCodec::Mp2),
            "mp3" => Some(SoftCodec::Mp3),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SoftCodec::Aac => "AAC",
            SoftCodec::Ac3 => "AC-3",
            SoftCodec::Eac3 => "E-AC-3",
            SoftCodec::Mp2 => "MP2",
            SoftCodec::Mp3 => "MP3",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pcm {
    pub rate: u32,
    pub samples: Vec<f32>,
}

impl Pcm {
    pub fn frames(&self) -> usize {
        self.samples.len() / OUT_CHANNELS
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    L,
    R,
    C,
    S,
    Ls,
    Rs,
    Lfe,
}

fn roles_for_count(n: usize) -> Vec<Role> {
    use Role::*;
    match n {
        1 => vec![C],
        2 => vec![L, R],
        3 => vec![L, R, C],
        4 => vec![L, R, C, S],
        5 => vec![L, R, C, Ls, Rs],
        6 => vec![L, R, C, Lfe, Ls, Rs],
        7 => vec![L, R, C, Lfe, Ls, Rs, S],
        _ => vec![L, R, C, Lfe, Ls, Rs, Ls, Rs],
    }
}

fn roles_for_ac3(acmod: u8, lfe: bool) -> Vec<Role> {
    use Role::*;
    let mut v = match acmod {
        1 => vec![C],
        0 | 2 => vec![L, R],
        3 => vec![L, R, C],
        4 => vec![L, R, S],
        5 => vec![L, R, C, S],
        6 => vec![L, R, Ls, Rs],
        _ => vec![L, R, C, Ls, Rs],
    };
    if lfe {
        v.push(Lfe);
    }
    v
}

const CENTRE: f32 = 0.707;
const DOWNMIX_GAIN: f32 = 0.6;

fn mix_frame(frame: &[f32], roles: &[Role]) -> (f32, f32) {
    let (mut l, mut r) = (0.0f32, 0.0f32);
    let mut extra = false;
    for (v, role) in frame.iter().zip(roles) {
        match role {
            Role::L => l += v,
            Role::R => r += v,
            Role::C => {
                if roles.len() == 1 {
                    l += v;
                    r += v;
                } else {
                    l += CENTRE * v;
                    r += CENTRE * v;
                    extra = true;
                }
            }
            Role::S => {
                l += CENTRE * v;
                r += CENTRE * v;
                extra = true;
            }
            Role::Ls => {
                l += CENTRE * v;
                extra = true;
            }
            Role::Rs => {
                r += CENTRE * v;
                extra = true;
            }
            Role::Lfe => {}
        }
    }
    let g = if extra { DOWNMIX_GAIN } else { 1.0 };
    ((l * g).clamp(-1.0, 1.0), (r * g).clamp(-1.0, 1.0))
}

pub fn to_stereo(interleaved: &[f32], channels: usize) -> Vec<f32> {
    mix_interleaved(interleaved, &roles_for_count(channels.max(1)))
}

fn mix_interleaved(interleaved: &[f32], roles: &[Role]) -> Vec<f32> {
    let n = roles.len();
    if n == 2 && roles == [Role::L, Role::R] {
        return interleaved.to_vec();
    }
    let mut out = Vec::with_capacity(interleaved.len() / n * 2);
    for frame in interleaved.chunks_exact(n) {
        let (l, r) = mix_frame(frame, roles);
        out.push(l);
        out.push(r);
    }
    out
}

enum Engine {
    Aac(Box<rusty_aac::AacDecoder>),
    Ac3(Box<filmcraft_ac3::Decoder>),
    Mpa { decoder: Box<MpaDecoder>, carry: Vec<u8> },
}

pub struct SoftDecoder {
    codec: SoftCodec,
    engine: Engine,
    config: Option<Vec<u8>>,
    pub decoded_frames: u64,
    pub errors: u64,
}

fn mpa_params(codec: CodecType, rate: u32) -> CodecParameters {
    let mut p = CodecParameters::new();
    p.for_codec(codec).with_sample_rate(rate);
    p
}

fn config_of(info: &AudioInfo) -> Option<Vec<u8>> {
    info.side_data.iter().find_map(|s| match s {
        SideData::AudioSpecificConfig(b) => Some(b.clone()),
        _ => None,
    })
}

fn make_engine(codec: SoftCodec, info_rate: u32, config: &Option<Vec<u8>>) -> Result<Engine, String> {
    match codec {
        SoftCodec::Aac => {
            let d = match config {
                Some(c) => rusty_aac::AacDecoder::with_config_bytes(c).map_err(|e| e.to_string())?,
                None => rusty_aac::AacDecoder::new(),
            };
            Ok(Engine::Aac(Box::new(d)))
        }
        SoftCodec::Ac3 | SoftCodec::Eac3 => Ok(Engine::Ac3(Box::new(filmcraft_ac3::Decoder::new()))),
        SoftCodec::Mp2 | SoftCodec::Mp3 => {
            let ct = if codec == SoftCodec::Mp2 { CODEC_TYPE_MP2 } else { CODEC_TYPE_MP3 };
            let d = MpaDecoder::try_new(&mpa_params(ct, info_rate), &DecoderOptions::default())
                .map_err(|e| e.to_string())?;
            Ok(Engine::Mpa { decoder: Box::new(d), carry: Vec::new() })
        }
    }
}

const MPEG_BITRATES_V1_L2: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
const MPEG_BITRATES_V1_L3: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const MPEG_BITRATES_V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

pub fn mpeg_frame_len(h: &[u8]) -> Option<usize> {
    if h.len() < 4 || h[0] != 0xFF || h[1] & 0xE0 != 0xE0 {
        return None;
    }
    let version = (h[1] >> 3) & 3;
    let layer = (h[1] >> 1) & 3;
    let bit_index = (h[2] >> 4) as usize;
    let rate_index = ((h[2] >> 2) & 3) as usize;
    let padding = ((h[2] >> 1) & 1) as u32;
    if version == 1 || layer == 0 || layer == 3 || bit_index == 0 || bit_index >= 15 || rate_index == 3 {
        return None;
    }
    let base = [44100u32, 48000, 32000][rate_index];
    let rate = match version {
        3 => base,
        2 => base / 2,
        _ => base / 4,
    };
    let kbps = match (version, layer) {
        (3, 2) => MPEG_BITRATES_V1_L2[bit_index],
        (3, 1) => MPEG_BITRATES_V1_L3[bit_index],
        _ => MPEG_BITRATES_V2[bit_index],
    };
    let coef = if layer == 1 && version != 3 { 72 } else { 144 };
    Some((coef * kbps * 1000 / rate + padding) as usize)
}

impl SoftDecoder {
    pub fn new(codec: SoftCodec, info: &AudioInfo) -> Result<SoftDecoder, String> {
        let config = config_of(info);
        let engine = make_engine(codec, info.sample_rate, &config)?;
        Ok(SoftDecoder { codec, engine, config, decoded_frames: 0, errors: 0 })
    }

    pub fn codec(&self) -> SoftCodec {
        self.codec
    }

    pub fn reset(&mut self) {
        match &mut self.engine {
            Engine::Aac(_) => {
                if let Ok(e) = make_engine(self.codec, 48_000, &self.config) {
                    self.engine = e;
                }
            }
            Engine::Ac3(d) => d.reset(),
            Engine::Mpa { decoder, carry } => {
                decoder.reset();
                carry.clear();
            }
        }
    }

    pub fn decode(&mut self, data: &[u8]) -> Vec<Pcm> {
        let out = match &mut self.engine {
            Engine::Aac(d) => decode_aac(d, data),
            Engine::Ac3(d) => decode_ac3(d, data),
            Engine::Mpa { decoder, carry } => decode_mpa(decoder, carry, data),
        };
        let mut ok = Vec::new();
        for r in out {
            match r {
                Ok(p) => {
                    self.decoded_frames += p.frames() as u64;
                    ok.push(p);
                }
                Err(e) => {
                    self.errors += 1;
                    log::debug!("soft audio {}: {e}", self.codec.label());
                }
            }
        }
        ok
    }
}

fn decode_aac(d: &mut rusty_aac::AacDecoder, data: &[u8]) -> Vec<Result<Pcm, String>> {
    match d.decode(data, None) {
        Ok(a) => vec![Ok(Pcm {
            rate: a.sample_rate,
            samples: to_stereo(&a.samples, a.channels as usize),
        })],
        Err(rusty_aac::Error::Again) => Vec::new(),
        Err(e) => vec![Err(e.to_string())],
    }
}

fn decode_ac3(d: &mut filmcraft_ac3::Decoder, data: &[u8]) -> Vec<Result<Pcm, String>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let header = match filmcraft_ac3::parse_header(&data[at..]) {
            Ok(h) => h,
            Err(_) => {
                at += 1;
                continue;
            }
        };
        let end = (at + header.frame_bytes).min(data.len());
        let frame = &data[at..end];
        at = end;
        if !header.is_primary() {
            continue;
        }
        match d.decode(frame) {
            Ok(dec) => {
                if dec.channels.is_empty() {
                    continue;
                }
                let n = dec.channels[0].len();
                let planes = dec.channels.len();
                let mut inter = Vec::with_capacity(n * planes);
                for i in 0..n {
                    for p in &dec.channels {
                        inter.push(p[i]);
                    }
                }
                let roles = roles_for_ac3(header.acmod, header.lfeon);
                let roles = if roles.len() == planes { roles } else { roles_for_count(planes) };
                out.push(Ok(Pcm {
                    rate: header.sample_rate,
                    samples: mix_interleaved(&inter, &roles),
                }));
            }
            Err(e) => {
                out.push(Ok(Pcm {
                    rate: header.sample_rate,
                    samples: vec![0.0; header.samples() * OUT_CHANNELS],
                }));
                out.push(Err(e.to_string()));
            }
        }
    }
    out
}

fn decode_mpa(
    d: &mut MpaDecoder,
    carry: &mut Vec<u8>,
    data: &[u8],
) -> Vec<Result<Pcm, String>> {
    carry.extend_from_slice(data);
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        let Some(rest) = carry.get(at..) else { break };
        if rest.len() < 4 {
            break;
        }
        let Some(len) = mpeg_frame_len(rest) else {
            at += 1;
            continue;
        };
        if rest.len() < len {
            break;
        }
        let packet = Packet::new_from_slice(0, 0, 0, &rest[..len]);
        at += len;
        match d.decode(&packet) {
            Ok(buf) => {
                let spec = *buf.spec();
                let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                sb.copy_interleaved_ref(buf);
                out.push(Ok(Pcm {
                    rate: spec.rate,
                    samples: to_stereo(sb.samples(), spec.channels.count()),
                }));
            }
            Err(e) => out.push(Err(e.to_string())),
        }
    }
    carry.drain(..at.min(carry.len()));
    out
}

pub struct Resampler {
    in_rate: u32,
    adjust: f64,
    pos: f64,
    prev: [f32; 2],
}

impl Resampler {
    pub fn new(in_rate: u32) -> Resampler {
        Resampler { in_rate, adjust: 1.0, pos: 0.0, prev: [0.0; 2] }
    }

    pub fn set_input_rate(&mut self, rate: u32) {
        if rate != self.in_rate {
            self.in_rate = rate;
            self.pos = 0.0;
        }
    }

    pub fn set_adjust(&mut self, adjust: f64) {
        self.adjust = adjust;
    }

    pub fn reset(&mut self) {
        self.pos = 0.0;
        self.prev = [0.0; 2];
    }

    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.in_rate == OUT_RATE && (self.adjust - 1.0).abs() < 1e-9 {
            self.pos = 0.0;
            if let Some(last) = input.rchunks_exact(2).next() {
                self.prev = [last[0], last[1]];
            }
            return input.to_vec();
        }
        let n = input.len() / 2;
        let step = self.in_rate as f64 / OUT_RATE as f64 * self.adjust;
        let mut out = Vec::with_capacity((n as f64 / step) as usize * 2 + 4);
        let at = |i: usize, c: usize| -> f32 {
            if i == 0 { self.prev[c] } else { input[(i - 1) * 2 + c] }
        };
        while (self.pos.floor() as usize) < n {
            let i = self.pos.floor() as usize;
            let f = (self.pos - i as f64) as f32;
            for c in 0..2 {
                out.push(at(i, c) * (1.0 - f) + at(i + 1, c) * f);
            }
            self.pos += step;
        }
        if n > 0 {
            self.prev = [input[(n - 1) * 2], input[(n - 1) * 2 + 1]];
        }
        self.pos -= n as f64;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms_of_tone(samples: &[f32], rate: u32, hz: f32) -> (f32, f32) {
        let (mut re, mut im, mut energy) = (0.0f64, 0.0f64, 0.0f64);
        for (i, f) in samples.chunks_exact(2).enumerate() {
            let t = i as f64 / rate as f64;
            let a = 2.0 * std::f64::consts::PI * hz as f64 * t;
            re += f[0] as f64 * a.cos();
            im += f[0] as f64 * a.sin();
            energy += (f[0] as f64).powi(2);
        }
        let n = (samples.len() / 2) as f64;
        let tone = (2.0 * (re * re + im * im).sqrt() / n) as f32;
        let total = (2.0 * energy / n).sqrt() as f32;
        (tone, total)
    }

    #[test]
    fn mono_is_centred_and_stereo_is_untouched() {
        assert_eq!(to_stereo(&[0.5], 1), vec![0.5, 0.5]);
        assert_eq!(to_stereo(&[0.1, 0.2], 2), vec![0.1, 0.2]);
    }

    #[test]
    fn five_one_folds_to_stereo_without_the_lfe_and_without_clipping() {
        let frame = [1.0, 0.0, 1.0, 1.0, 0.0, 0.0];
        let out = to_stereo(&frame, 6);
        assert!(out[0] > 0.9 * 0.6 && out[0] <= 1.0, "{out:?}");
        assert!(out[1] > 0.0 && out[1] < out[0]);
        let loud = to_stereo(&[1.0; 6], 6);
        assert!(loud.iter().all(|v| v.abs() <= 1.0));
        let lfe_only = to_stereo(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0], 6);
        assert_eq!(lfe_only, vec![0.0, 0.0]);
    }

    #[test]
    fn ac3_roles_follow_the_coding_mode() {
        let l = roles_for_ac3(7, true);
        assert_eq!(l.len(), 6);
        assert_eq!(roles_for_ac3(2, false), [Role::L, Role::R]);
    }

    #[test]
    fn mpeg_frame_length_of_a_192k_48k_layer2_frame() {
        let h = [0xFF, 0xFD, 0xA4, 0x00];
        assert_eq!(mpeg_frame_len(&h), Some(144 * 192_000 / 48_000));
        assert_eq!(mpeg_frame_len(&[0, 0, 0, 0]), None);
    }

    #[test]
    fn resampler_keeps_a_tone_and_the_duration_from_44100_to_48000() {
        let hz = 1000.0f32;
        let input: Vec<f32> = (0..44_100)
            .flat_map(|i| {
                let v = (2.0 * std::f32::consts::PI * hz * i as f32 / 44_100.0).sin() * 0.5;
                [v, v]
            })
            .collect();
        let mut r = Resampler::new(44_100);
        let mut out = Vec::new();
        for c in input.chunks(2 * 1000) {
            out.extend(r.process(c));
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 48_000).abs() <= 2, "{frames}");
        let (tone, total) = rms_of_tone(&out, 48_000, hz);
        assert!((tone - 0.5).abs() < 0.02, "{tone}");
        assert!((total - 0.5).abs() < 0.02, "{total}");
    }

    #[test]
    fn resampler_adjust_changes_the_output_length_by_the_ratio() {
        let input = vec![0.1f32; 2 * 48_000];
        let mut r = Resampler::new(48_000);
        r.set_adjust(1.01);
        let faster = r.process(&input).len() / 2;
        assert!((faster as f64 - 48_000.0 / 1.01).abs() < 3.0, "{faster}");
    }

    #[test]
    fn codec_names_map() {
        assert_eq!(SoftCodec::from_name("AAC"), Some(SoftCodec::Aac));
        assert_eq!(SoftCodec::from_name("eac3"), Some(SoftCodec::Eac3));
        assert_eq!(SoftCodec::from_name("dts"), None);
        assert_eq!(SoftCodec::from_name("truehd"), None);
    }
}
