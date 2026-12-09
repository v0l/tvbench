use crate::playback::StreamInfo;

pub const MIN_RATE_RATIO: f32 = 0.9;

#[derive(Clone, Debug, PartialEq)]
pub struct StreamFacts {
    pub codec: String,
    pub profile: Option<String>,
    pub bit_depth: Option<u8>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<f32>,
}

impl StreamFacts {
    pub fn from_info(info: &StreamInfo) -> Option<StreamFacts> {
        Some(StreamFacts {
            codec: normal_codec(info.video_codec.as_deref()?),
            profile: info.video_profile.clone(),
            bit_depth: info.bit_depth,
            width: info.width?,
            height: info.height?,
            frame_rate: info.frame_rate.filter(|f| *f > 0.0),
        })
    }

    pub fn label(&self) -> String {
        let mut out = codec_label(&self.codec);
        if let Some(d) = self.bit_depth {
            out.push_str(&format!(" {d} bit"));
        }
        out.push_str(&format!(" {}x{}", self.width, self.height));
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecoderCap {
    pub codec: String,
    pub profiles: Vec<String>,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    pub codec: String,
    pub bit_depth: Option<u8>,
    pub width: u32,
    pub height: u32,
    pub hardware: bool,
    pub decoded_fps: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DecoderCaps {
    pub known: bool,
    pub hardware: Vec<DecoderCap>,
    pub measured: Vec<Measurement>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayFacts {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f32,
}

impl Default for DisplayFacts {
    fn default() -> Self {
        DisplayFacts {
            width: 1920,
            height: 1080,
            refresh_hz: 60.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ServerFacts {
    pub can_transcode: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outlook {
    Smooth,
    HardwareDecodeMissing {
        codec: String,
        profile: Option<String>,
        bit_depth: Option<u8>,
        resolution: (u32, u32),
    },
    TooSlowForResolution {
        measured_fps: f32,
        needed_fps: f32,
    },
}

impl Outlook {
    pub fn severity(&self) -> u8 {
        match self {
            Outlook::Smooth => 0,
            Outlook::TooSlowForResolution { .. } => 1,
            Outlook::HardwareDecodeMissing { .. } => 2,
        }
    }

    pub fn warns(&self) -> bool {
        self.severity() > 0
    }
}

pub fn normal_codec(name: &str) -> String {
    match name.to_lowercase().as_str() {
        "h265" | "hevc" => "hevc".into(),
        "h264" | "avc" | "avc1" => "h264".into(),
        "mpeg2video" | "mpeg2" => "mpeg2".into(),
        other => other.to_string(),
    }
}

pub fn codec_label(codec: &str) -> String {
    match codec {
        "hevc" => "HEVC".into(),
        "h264" => "H.264".into(),
        "mpeg2" => "MPEG-2".into(),
        other => other.to_uppercase(),
    }
}

fn normal_profile(p: &str) -> String {
    p.trim().to_lowercase().replace([' ', '_'], "-")
}

fn profile_depth(p: &str) -> u8 {
    let p = normal_profile(p);
    if p.contains("12") {
        12
    } else if p.contains("10") {
        10
    } else {
        8
    }
}

impl DecoderCap {
    pub fn handles(&self, s: &StreamFacts) -> bool {
        if self.codec != s.codec {
            return false;
        }
        if self.max_width.is_some_and(|m| s.width > m)
            || self.max_height.is_some_and(|m| s.height > m)
        {
            return false;
        }
        if self.profiles.is_empty() {
            return true;
        }
        match (&s.profile, s.bit_depth) {
            (Some(p), _) => {
                let p = normal_profile(p);
                self.profiles.iter().any(|c| normal_profile(c) == p)
            }
            (None, Some(d)) => self.profiles.iter().any(|c| profile_depth(c) >= d),
            (None, None) => true,
        }
    }
}

pub fn needed_fps(s: &StreamFacts, display: &DisplayFacts) -> Option<f32> {
    let fps = s.frame_rate?;
    if display.refresh_hz > 0.0 {
        Some(fps.min(display.refresh_hz))
    } else {
        Some(fps)
    }
}

impl Measurement {
    fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    fn same_kind(&self, s: &StreamFacts, hardware: bool) -> bool {
        self.hardware == hardware
            && self.codec == s.codec
            && match (self.bit_depth, s.bit_depth) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

pub fn playback_outlook(
    stream: &StreamFacts,
    caps: &DecoderCaps,
    display: &DisplayFacts,
) -> Outlook {
    if !caps.known {
        return Outlook::Smooth;
    }
    let hardware = caps.hardware.iter().any(|c| c.handles(stream));
    let area = stream.width as u64 * stream.height as u64;
    let needed = needed_fps(stream, display);
    let floor = |n: f32| n * MIN_RATE_RATIO;
    let slow = needed.and_then(|n| {
        caps.measured
            .iter()
            .filter(|m| {
                m.same_kind(stream, hardware) && m.area() <= area && m.decoded_fps < floor(n)
            })
            .max_by_key(|m| m.area())
            .map(|m| Outlook::TooSlowForResolution {
                measured_fps: m.decoded_fps,
                needed_fps: n,
            })
    });
    if let Some(slow) = slow {
        return slow;
    }
    if hardware {
        return Outlook::Smooth;
    }
    let proven = needed.is_some_and(|n| {
        stream.bit_depth.is_some()
            && caps.measured.iter().any(|m| {
                m.bit_depth.is_some()
                    && m.same_kind(stream, false)
                    && m.area() >= area
                    && m.decoded_fps >= floor(n)
            })
    });
    if proven {
        return Outlook::Smooth;
    }
    Outlook::HardwareDecodeMissing {
        codec: stream.codec.clone(),
        profile: stream.profile.clone(),
        bit_depth: stream.bit_depth,
        resolution: (stream.width, stream.height),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Offer {
    NotNeeded,
    Available(TranscodeTarget),
    NotAllowed,
    NotOffered,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscodeTarget {
    pub codec: String,
    pub width: u32,
    pub height: u32,
}

impl TranscodeTarget {
    pub fn option_id(&self) -> String {
        format!("transcode:{}:{}x{}", self.codec, self.width, self.height)
    }

    pub fn parse(option: &str) -> Option<TranscodeTarget> {
        let rest = option.strip_prefix("transcode:")?;
        let (codec, size) = rest.split_once(':')?;
        let (w, h) = size.split_once('x')?;
        Some(TranscodeTarget {
            codec: codec.to_string(),
            width: w.parse().ok()?,
            height: h.parse().ok()?,
        })
    }
}

fn even(v: f32) -> u32 {
    ((v as u32).max(2)) & !1
}

pub fn transcode_target(
    stream: &StreamFacts,
    caps: &DecoderCaps,
    display: &DisplayFacts,
) -> TranscodeTarget {
    let handles_8bit = |codec: &str| {
        caps.hardware.iter().any(|c| {
            c.codec == codec
                && (c.profiles.is_empty() || c.profiles.iter().any(|p| profile_depth(p) == 8))
        })
    };
    let codec = ["h264", "hevc"]
        .into_iter()
        .find(|c| handles_8bit(c))
        .unwrap_or("h264");
    let mut scale = 1.0f32;
    if display.width > 0 && display.height > 0 {
        scale = scale
            .min(display.width as f32 / stream.width.max(1) as f32)
            .min(display.height as f32 / stream.height.max(1) as f32);
    }
    for c in caps.hardware.iter().filter(|c| c.codec == codec) {
        if let Some(m) = c.max_width {
            scale = scale.min(m as f32 / stream.width.max(1) as f32);
        }
        if let Some(m) = c.max_height {
            scale = scale.min(m as f32 / stream.height.max(1) as f32);
        }
    }
    let at = |s: f32| TranscodeTarget {
        codec: codec.to_string(),
        width: even(stream.width as f32 * s),
        height: even(stream.height as f32 * s),
    };
    let steps = [1.0f32, 0.75, 0.5, 0.375, 0.25];
    let mut last = at(scale);
    for step in steps {
        let t = at(scale * step);
        let probe = StreamFacts {
            codec: t.codec.clone(),
            profile: None,
            bit_depth: Some(8),
            width: t.width,
            height: t.height,
            frame_rate: stream.frame_rate,
        };
        let smooth = playback_outlook(&probe, caps, display) == Outlook::Smooth;
        last = t.clone();
        if smooth {
            return t;
        }
    }
    last
}

pub fn transcode_offer(
    outlook: &Outlook,
    stream: &StreamFacts,
    caps: &DecoderCaps,
    display: &DisplayFacts,
    server: &ServerFacts,
    allowed: bool,
) -> Offer {
    if !outlook.warns() {
        Offer::NotNeeded
    } else if !server.can_transcode {
        Offer::NotOffered
    } else if !allowed {
        Offer::NotAllowed
    } else {
        Offer::Available(transcode_target(stream, caps, display))
    }
}

pub fn warning_sentence(outlook: &Outlook) -> Option<String> {
    match outlook {
        Outlook::Smooth => None,
        Outlook::HardwareDecodeMissing { .. } => {
            Some("This video has no hardware decoder on this box, playback may stutter.".into())
        }
        Outlook::TooSlowForResolution {
            measured_fps,
            needed_fps,
        } => Some(format!(
            "This box decoded this size at {} fps and the video needs {}, playback may stutter.",
            trim(*measured_fps),
            trim(*needed_fps)
        )),
    }
}

pub fn offer_sentence(offer: &Offer) -> Option<String> {
    match offer {
        Offer::NotNeeded | Offer::Available(_) => None,
        Offer::NotAllowed => Some(
            "Transcoded playback is off for this source. Turn it on in Settings, Sources.".into(),
        ),
        Offer::NotOffered => Some("This source cannot transcode the video for this box.".into()),
    }
}

fn trim(f: f32) -> String {
    let s = format!("{f:.1}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Original,
    Transcoded { because: Outlook, label: String },
}

pub fn reason_line(
    outlook: &Outlook,
    choice: Option<&Choice>,
    stream_label: &str,
) -> Option<String> {
    match choice {
        Some(Choice::Transcoded { because, label }) => Some(format!(
            "Transcoded by your choice: {} ({label})",
            reason_short(because)
        )),
        Some(Choice::Original) if outlook.warns() => Some(format!(
            "{}, played as is by your choice ({stream_label})",
            reason_short(outlook)
        )),
        _ if outlook.warns() => Some(reason_short(outlook)),
        _ => None,
    }
}

fn reason_short(o: &Outlook) -> String {
    match o {
        Outlook::Smooth => "smooth".into(),
        Outlook::HardwareDecodeMissing { .. } => "no hardware decoder on this box".into(),
        Outlook::TooSlowForResolution {
            measured_fps,
            needed_fps,
        } => format!(
            "decodes at {} fps, needs {}",
            trim(*measured_fps),
            trim(*needed_fps)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(codec: &str, depth: u8, w: u32, h: u32, fps: f32) -> StreamFacts {
        StreamFacts {
            codec: codec.into(),
            profile: None,
            bit_depth: Some(depth),
            width: w,
            height: h,
            frame_rate: Some(fps),
        }
    }

    fn cap(codec: &str, profiles: &[&str], w: u32, h: u32) -> DecoderCap {
        DecoderCap {
            codec: codec.into(),
            profiles: profiles.iter().map(|p| p.to_string()).collect(),
            max_width: Some(w),
            max_height: Some(h),
        }
    }

    fn pi5() -> DecoderCaps {
        DecoderCaps {
            known: true,
            hardware: vec![cap("hevc", &["main", "main-10"], 4096, 4096)],
            measured: vec![
                Measurement {
                    codec: "hevc".into(),
                    bit_depth: Some(8),
                    width: 3840,
                    height: 1600,
                    hardware: true,
                    decoded_fps: 19.6,
                },
                Measurement {
                    codec: "hevc".into(),
                    bit_depth: Some(10),
                    width: 3840,
                    height: 1600,
                    hardware: true,
                    decoded_fps: 12.0,
                },
                Measurement {
                    codec: "hevc".into(),
                    bit_depth: Some(8),
                    width: 1920,
                    height: 1080,
                    hardware: true,
                    decoded_fps: 24.0,
                },
                Measurement {
                    codec: "hevc".into(),
                    bit_depth: Some(8),
                    width: 3840,
                    height: 1600,
                    hardware: false,
                    decoded_fps: 23.5,
                },
                Measurement {
                    codec: "hevc".into(),
                    bit_depth: Some(10),
                    width: 3840,
                    height: 1600,
                    hardware: false,
                    decoded_fps: 17.5,
                },
            ],
        }
    }

    fn display() -> DisplayFacts {
        DisplayFacts {
            width: 3840,
            height: 2160,
            refresh_hz: 60.0,
        }
    }

    #[test]
    fn the_pi_readings_give_the_expected_outlooks() {
        let caps = pi5();
        let d = display();
        let slow8 = playback_outlook(&stream("hevc", 8, 3840, 1600, 24.0), &caps, &d);
        assert_eq!(
            slow8,
            Outlook::TooSlowForResolution {
                measured_fps: 19.6,
                needed_fps: 24.0
            }
        );
        let slow10 = playback_outlook(&stream("hevc", 10, 3840, 1600, 24.0), &caps, &d);
        assert_eq!(
            slow10,
            Outlook::TooSlowForResolution {
                measured_fps: 12.0,
                needed_fps: 24.0
            }
        );
        assert_eq!(
            playback_outlook(&stream("hevc", 8, 1920, 1080, 24.0), &caps, &d),
            Outlook::Smooth
        );
        assert_eq!(
            playback_outlook(&stream("hevc", 8, 1280, 720, 24.0), &caps, &d),
            Outlook::Smooth
        );
        let av1 = playback_outlook(&stream("av1", 8, 1920, 1080, 24.0), &caps, &d);
        assert_eq!(
            av1,
            Outlook::HardwareDecodeMissing {
                codec: "av1".into(),
                profile: None,
                bit_depth: Some(8),
                resolution: (1920, 1080)
            }
        );
        let h264_10 = playback_outlook(&stream("h264", 10, 1920, 1080, 24.0), &caps, &d);
        assert!(matches!(h264_10, Outlook::HardwareDecodeMissing { .. }));
    }

    #[test]
    fn h264_1080p_is_smooth_where_the_decoder_reports_h264() {
        let mut caps = pi5();
        caps.hardware
            .push(cap("h264", &["main", "high"], 1920, 1088));
        let d = display();
        assert_eq!(
            playback_outlook(&stream("h264", 8, 1920, 1080, 30.0), &caps, &d),
            Outlook::Smooth
        );
    }

    #[test]
    fn a_hevc_10_bit_stream_needs_a_decoder_that_reports_a_10_bit_profile() {
        let mut caps = pi5();
        caps.measured.clear();
        caps.hardware = vec![cap("hevc", &["main"], 4096, 4096)];
        let o = playback_outlook(&stream("hevc", 10, 1920, 1080, 24.0), &caps, &display());
        assert!(matches!(o, Outlook::HardwareDecodeMissing { .. }));
        let mut s = stream("hevc", 8, 1920, 1080, 24.0);
        s.profile = Some("Main 10".into());
        let o = playback_outlook(&s, &caps, &display());
        assert!(matches!(o, Outlook::HardwareDecodeMissing { .. }));
    }

    #[test]
    fn a_decoder_size_limit_counts_as_missing() {
        let mut caps = pi5();
        caps.measured.clear();
        caps.hardware = vec![cap("hevc", &[], 1920, 1088)];
        let o = playback_outlook(&stream("hevc", 8, 3840, 2160, 24.0), &caps, &display());
        assert!(matches!(o, Outlook::HardwareDecodeMissing { .. }));
    }

    #[test]
    fn unknown_decoders_never_warn() {
        let caps = DecoderCaps::default();
        assert_eq!(
            playback_outlook(&stream("av1", 10, 3840, 2160, 60.0), &caps, &display()),
            Outlook::Smooth
        );
    }

    #[test]
    fn the_needed_rate_is_the_stream_rate_capped_by_the_display() {
        let s = stream("hevc", 8, 3840, 2160, 60.0);
        let d = DisplayFacts {
            width: 3840,
            height: 2160,
            refresh_hz: 30.0,
        };
        assert_eq!(needed_fps(&s, &d), Some(30.0));
        let mut s = s;
        s.frame_rate = None;
        assert_eq!(needed_fps(&s, &d), None);
    }

    #[test]
    fn a_measurement_without_a_bit_depth_can_flag_but_never_clear() {
        let mut caps = pi5();
        caps.hardware.clear();
        caps.measured = vec![Measurement {
            codec: "av1".into(),
            bit_depth: None,
            width: 1920,
            height: 1080,
            hardware: false,
            decoded_fps: 30.0,
        }];
        let o = playback_outlook(&stream("av1", 8, 1920, 1080, 24.0), &caps, &display());
        assert!(matches!(o, Outlook::HardwareDecodeMissing { .. }));
        caps.measured[0].decoded_fps = 10.0;
        let o = playback_outlook(&stream("av1", 8, 1920, 1080, 24.0), &caps, &display());
        assert!(matches!(o, Outlook::TooSlowForResolution { .. }));
    }

    #[test]
    fn a_software_measurement_that_passed_clears_a_missing_decoder() {
        let mut caps = pi5();
        caps.hardware.clear();
        caps.measured = vec![Measurement {
            codec: "h264".into(),
            bit_depth: Some(8),
            width: 1920,
            height: 1080,
            hardware: false,
            decoded_fps: 30.0,
        }];
        let o = playback_outlook(&stream("h264", 8, 1920, 1080, 24.0), &caps, &display());
        assert_eq!(o, Outlook::Smooth);
    }

    fn streams() -> Vec<StreamFacts> {
        let mut out = Vec::new();
        for codec in ["hevc", "h264", "av1"] {
            for depth in [8u8, 10] {
                for (w, h) in [(1280, 720), (1920, 1080), (3840, 2160)] {
                    for fps in [24.0, 60.0] {
                        out.push(stream(codec, depth, w, h, fps));
                    }
                }
            }
        }
        out
    }

    fn candidate_caps() -> Vec<DecoderCap> {
        vec![
            cap("hevc", &["main"], 4096, 4096),
            cap("hevc", &["main", "main-10"], 4096, 4096),
            cap("h264", &["main", "high"], 1920, 1088),
            cap("h264", &[], 4096, 4096),
            cap("av1", &[], 4096, 4096),
        ]
    }

    fn measurements(hardware: bool) -> Vec<Vec<Measurement>> {
        let mut sets = vec![Vec::new()];
        for codec in ["hevc", "h264", "av1"] {
            for depth in [None, Some(8u8), Some(10)] {
                for (w, h) in [(1920, 1080), (3840, 2160)] {
                    for fps in [10.0, 30.0, 70.0] {
                        sets.push(vec![Measurement {
                            codec: codec.into(),
                            bit_depth: depth,
                            width: w,
                            height: h,
                            hardware,
                            decoded_fps: fps,
                        }]);
                    }
                }
            }
        }
        sets
    }

    #[test]
    fn a_more_capable_decoder_never_makes_the_outlook_worse() {
        let all = candidate_caps();
        let d = display();
        let mut checked = 0u32;
        for hardware in [true, false] {
            for measured in measurements(hardware) {
                for mask in 0u32..(1 << all.len()) {
                    for extra in 0..all.len() {
                        if mask & (1 << extra) != 0 {
                            continue;
                        }
                        let pick = |m: u32| DecoderCaps {
                            known: true,
                            hardware: all
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| m & (1 << i) != 0)
                                .map(|(_, c)| c.clone())
                                .collect(),
                            measured: measured.clone(),
                        };
                        let (less, more) = (pick(mask), pick(mask | (1 << extra)));
                        for s in streams() {
                            let a = playback_outlook(&s, &less, &d).severity();
                            let b = playback_outlook(&s, &more, &d).severity();
                            assert!(b <= a, "{s:?} {less:?} {more:?}");
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 100_000);
    }

    #[test]
    fn a_faster_measurement_never_makes_the_outlook_worse() {
        let d = display();
        let all = candidate_caps();
        let caps = DecoderCaps {
            known: true,
            hardware: all.clone(),
            measured: Vec::new(),
        };
        for s in streams() {
            let mut last = u8::MAX;
            for fps in [5.0, 15.0, 23.0, 25.0, 61.0] {
                let mut c = caps.clone();
                c.measured = vec![Measurement {
                    codec: s.codec.clone(),
                    bit_depth: s.bit_depth,
                    width: s.width,
                    height: s.height,
                    hardware: true,
                    decoded_fps: fps,
                }];
                let sev = playback_outlook(&s, &c, &d).severity();
                assert!(sev <= last, "{s:?} at {fps}");
                last = sev;
            }
        }
    }

    #[test]
    fn the_transcode_target_is_hardware_decodable_and_fits_the_display() {
        let caps = pi5();
        let s = stream("hevc", 10, 3840, 2160, 24.0);
        let d = DisplayFacts {
            width: 1920,
            height: 1080,
            refresh_hz: 60.0,
        };
        let t = transcode_target(&s, &caps, &d);
        assert_eq!(t.codec, "hevc");
        assert_eq!((t.width, t.height), (1920, 1080));
        assert_eq!(t.option_id(), "transcode:hevc:1920x1080");
        assert_eq!(TranscodeTarget::parse(&t.option_id()), Some(t));
        let mut with_h264 = pi5();
        with_h264.hardware.push(cap("h264", &["high"], 1920, 1088));
        assert_eq!(transcode_target(&s, &with_h264, &d).codec, "h264");
        let small = transcode_target(&stream("av1", 8, 1280, 720, 24.0), &caps, &display());
        assert_eq!((small.width, small.height), (1280, 720));
    }

    #[test]
    fn the_transcode_target_steps_down_until_the_measured_rate_is_enough() {
        let caps = pi5();
        let s = stream("av1", 10, 3840, 2160, 24.0);
        let t = transcode_target(&s, &caps, &display());
        assert_eq!(t.codec, "hevc");
        assert!(t.width < 3840, "{t:?}");
        let probe = stream("hevc", 8, t.width, t.height, 24.0);
        assert_eq!(playback_outlook(&probe, &caps, &display()), Outlook::Smooth);
    }

    #[test]
    fn the_offer_follows_the_server_and_the_setting() {
        let caps = pi5();
        let d = display();
        let s = stream("av1", 8, 1920, 1080, 24.0);
        let o = playback_outlook(&s, &caps, &d);
        let on = ServerFacts {
            can_transcode: true,
        };
        assert!(matches!(
            transcode_offer(&o, &s, &caps, &d, &on, true),
            Offer::Available(_)
        ));
        assert_eq!(
            transcode_offer(&o, &s, &caps, &d, &on, false),
            Offer::NotAllowed
        );
        assert_eq!(
            transcode_offer(&o, &s, &caps, &d, &ServerFacts::default(), true),
            Offer::NotOffered
        );
        assert_eq!(
            transcode_offer(&Outlook::Smooth, &s, &caps, &d, &on, true),
            Offer::NotNeeded
        );
    }

    #[test]
    fn the_warning_text_says_what_is_wrong() {
        let o = Outlook::HardwareDecodeMissing {
            codec: "av1".into(),
            profile: None,
            bit_depth: None,
            resolution: (1, 1),
        };
        assert_eq!(
            warning_sentence(&o).unwrap(),
            "This video has no hardware decoder on this box, playback may stutter."
        );
        assert_eq!(warning_sentence(&Outlook::Smooth), None);
        let slow = Outlook::TooSlowForResolution {
            measured_fps: 12.0,
            needed_fps: 23.976,
        };
        assert!(warning_sentence(&slow).unwrap().contains("12 fps"));
    }
}
