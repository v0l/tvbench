use std::sync::{Arc, Mutex, OnceLock};

use lumina_video_core::decode_path::{DecodePath, DecodePathInfo, DecodePathReason};
use lumina_video_core::media_backend::{
    DecoderOptions, MediaError, MediaProviders, RawCodec, RawVideoDecoder, RawVideoSpec,
    StreamInfo, VideoDecode, VideoDecoderProvider,
};

use crate::player::{DecoderAttempt, DecoderPick};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub backend: &'static str,
    pub index: usize,
    pub ordinal: usize,
    pub node: String,
}

impl Device {
    pub fn label(&self) -> String {
        match self.backend {
            "nvidia" => format!("GPU {}", self.index),
            _ => self.node.clone(),
        }
    }
}

pub fn nvidia_devices(proc_dir: &std::path::Path) -> Vec<Device> {
    let mut buses: Vec<String> = std::fs::read_dir(proc_dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    buses.sort();
    buses
        .into_iter()
        .enumerate()
        .map(|(index, node)| Device {
            backend: "nvidia",
            index,
            ordinal: index,
            node,
        })
        .collect()
}

pub fn vaapi_devices_in(dri: &std::path::Path, sys_drm: &std::path::Path) -> Vec<Device> {
    let mut nodes: Vec<String> = std::fs::read_dir(dri)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with("renderD"))
                .filter(|n| !driven_by_nvidia(sys_drm, n))
                .collect()
        })
        .unwrap_or_default();
    nodes.sort();
    nodes
        .into_iter()
        .enumerate()
        .map(|(index, n)| Device {
            backend: "vaapi",
            index,
            ordinal: index,
            node: dri.join(n).display().to_string(),
        })
        .collect()
}

fn driven_by_nvidia(sys_drm: &std::path::Path, node: &str) -> bool {
    std::fs::read_link(sys_drm.join(node).join("device").join("driver"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n == "nvidia"))
        .unwrap_or(false)
}

pub fn devices() -> Vec<Device> {
    let mut out = nvidia_devices(std::path::Path::new("/proc/driver/nvidia/gpus"));
    out.extend(vaapi_devices_in(
        std::path::Path::new("/dev/dri"),
        std::path::Path::new("/sys/class/drm"),
    ));
    out
}

type BackendCache = Mutex<Vec<(String, Arc<dyn hwmedia::Backend>)>>;

fn known_backends() -> &'static BackendCache {
    static B: OnceLock<BackendCache> = OnceLock::new();
    B.get_or_init(Default::default)
}

fn backend_for(device: &Device) -> Arc<dyn hwmedia::Backend> {
    let key = format!("{}:{}:{}", device.backend, device.ordinal, device.node);
    let mut known = known_backends().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, b)) = known.iter().find(|(k, _)| *k == key) {
        return b.clone();
    }
    let b = probe_backend(device);
    known.push((key, b.clone()));
    b
}

fn probe_backend(device: &Device) -> Arc<dyn hwmedia::Backend> {
    let parts: Vec<Arc<dyn hwmedia::Backend>> = match device.backend {
        "nvidia" => match hwmedia::NvidiaBackend::probe_device(
            &hwmedia::DeviceTarget::from_pci_bus_id(&device.node),
        ) {
            Ok(b) => vec![Arc::new(b)],
            Err(e) => return Arc::new(Unavailable(e.to_string())),
        },
        _ => vec![Arc::new(hwmedia::VaapiBackend::probe_node(&device.node))],
    };
    Arc::new(hwmedia::LinuxBackend::from_parts(parts))
}

struct Unavailable(String);

impl hwmedia::Backend for Unavailable {
    fn name(&self) -> &str {
        "unavailable"
    }

    fn capabilities(&self) -> hwmedia::Capabilities {
        hwmedia::Capabilities::empty(self.0.clone())
    }
}

pub struct Candidate {
    pub device: Device,
    inner: OnceLock<Box<dyn VideoDecoderProvider>>,
    make: Option<Box<dyn Fn() -> Box<dyn VideoDecoderProvider> + Send + Sync>>,
}

impl Candidate {
    fn provider(&self) -> &dyn VideoDecoderProvider {
        self.inner
            .get_or_init(|| match &self.make {
                Some(make) => make(),
                None => Box::new(
                    lumina_video_core::hwmedia_video::HwmediaVideoProvider::with_backend(Arc::new(
                        Unavailable("no provider".into()),
                    )),
                ),
            })
            .as_ref()
    }
}

#[derive(Default)]
pub struct Attempts(Mutex<Vec<DecoderAttempt>>);

impl Attempts {
    pub fn record(&self, a: DecoderAttempt) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(a);
    }

    pub fn list(&self) -> Vec<DecoderAttempt> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

struct Recording {
    candidate: Candidate,
    attempts: Arc<Attempts>,
    known_bad: Arc<Mutex<Vec<String>>>,
}

fn attempt_key(device: &Device, stream: &StreamInfo) -> String {
    format!(
        "{}:{}:{}:{}x{}:{}",
        device.backend,
        device.node,
        stream.codec,
        stream.width,
        stream.height,
        stream.bit_depth.unwrap_or(8)
    )
}

impl VideoDecoderProvider for Recording {
    fn name(&self) -> &str {
        self.candidate.provider().name()
    }

    fn hardware_label(&self, stream: &StreamInfo) -> Option<String> {
        self.candidate
            .provider()
            .hardware_label(stream)
            .map(|l| format!("{l} on {}", self.candidate.device.label()))
    }

    fn supports(&self, stream: &StreamInfo) -> Result<(), String> {
        let key = attempt_key(&self.candidate.device, stream);
        let result = if self
            .known_bad
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&key)
        {
            Err("failed earlier this session, skipped".to_string())
        } else if stream.bit_depth.unwrap_or(8) > 8
            && !lumina_video_core::capabilities::ten_bit_native()
        {
            Err("gpu has no 16 bit textures, hardware 10 bit frames cannot be sampled".to_string())
        } else {
            self.candidate.provider().supports(stream)
        };
        if let Err(why) = &result {
            self.attempts.record(DecoderAttempt {
                decoder: format!("hwmedia {}", self.candidate.device.backend),
                device: self.candidate.device.label(),
                result: why.clone(),
                ok: false,
            });
        }
        result
    }

    fn supports_raw(&self, codec: RawCodec) -> Result<(), String> {
        self.candidate.provider().supports_raw(codec)
    }

    fn open_raw(&self, spec: &RawVideoSpec) -> Result<RawVideoDecoder, MediaError> {
        self.candidate.provider().open_raw(spec)
    }

    fn open(
        &self,
        stream: &StreamInfo,
        options: DecoderOptions,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        let result = self.candidate.provider().open(stream, options);
        let (text, ok) = match &result {
            Ok(_) => ("playing".to_string(), true),
            Err(e) => {
                self.known_bad
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(attempt_key(&self.candidate.device, stream));
                (e.to_string(), false)
            }
        };
        self.attempts.record(DecoderAttempt {
            decoder: format!("hwmedia {}", self.candidate.device.backend),
            device: self.candidate.device.label(),
            result: text,
            ok,
        });
        result
    }
}

fn known_bad() -> Arc<Mutex<Vec<String>>> {
    static BAD: OnceLock<Arc<Mutex<Vec<String>>>> = OnceLock::new();
    BAD.get_or_init(Default::default).clone()
}

pub fn forget_failures() {
    known_bad()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

pub fn hardware_candidates() -> Vec<Candidate> {
    devices()
        .into_iter()
        .map(|device| {
            let d = device.clone();
            Candidate {
                device,
                inner: OnceLock::new(),
                make: Some(Box::new(move || {
                    Box::new(
                        lumina_video_core::hwmedia_video::HwmediaVideoProvider::with_backend(
                            backend_for(&d),
                        ),
                    ) as Box<dyn VideoDecoderProvider>
                })),
            }
        })
        .collect()
}

pub fn candidate_with(device: Device, inner: Box<dyn VideoDecoderProvider>) -> Candidate {
    let cell = OnceLock::new();
    let _ = cell.set(inner);
    Candidate {
        device,
        inner: cell,
        make: None,
    }
}

pub fn providers(candidates: Vec<Candidate>, attempts: Arc<Attempts>) -> Option<MediaProviders> {
    let mut p = lumina_video_core::media_backend::default_providers()?;
    if std::env::var_os("TVBENCH_LUMINA_SOFTWARE").is_none() {
        p.software_video = Arc::new(crate::soft_nv12::Nv12Software::wrapping(
            p.software_video.clone(),
        ));
    }
    let bad = known_bad();
    p.hardware_video = candidates
        .into_iter()
        .map(|candidate| {
            Arc::new(Recording {
                candidate,
                attempts: attempts.clone(),
                known_bad: bad.clone(),
            }) as Arc<dyn VideoDecoderProvider>
        })
        .collect();
    Some(p)
}

pub struct Opened {
    pub decoder: lumina_video_core::media_decoder::MediaVideoDecoder,
    pub providers: Arc<MediaProviders>,
    pub attempts: Arc<Attempts>,
}

static FORCE_SOFTWARE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

const FORCE_NONE: u8 = 0;
const FORCE_SOFT: u8 = 1;
const FORCE_HARD: u8 = 2;

pub fn force_software(on: bool) {
    FORCE_SOFTWARE.store(
        if on { FORCE_SOFT } else { FORCE_NONE },
        std::sync::atomic::Ordering::SeqCst,
    );
}

pub fn force_hardware() {
    FORCE_SOFTWARE.store(FORCE_HARD, std::sync::atomic::Ordering::SeqCst);
}

pub fn software_forced() -> bool {
    match FORCE_SOFTWARE.load(std::sync::atomic::Ordering::SeqCst) {
        FORCE_SOFT => true,
        FORCE_HARD => false,
        _ => std::env::var("TVBENCH_DECODE").is_ok_and(|v| v.eq_ignore_ascii_case("software")),
    }
}

pub const SOFTWARE: &str = "ffmpeg software";

fn device_key(d: &Device) -> String {
    match d.backend {
        "nvidia" => format!("cuda:{}", d.index),
        _ => format!("drm:{}", d.node),
    }
}

pub fn candidate_of(d: &Device) -> tv_core::media_policy::decode_attempts::DecodeCandidate {
    use tv_core::media_policy::decode_attempts::{DecodeCandidate, DecodeDevice};
    DecodeCandidate::hardware(
        &format!("hwmedia {}", d.backend),
        Some(DecodeDevice {
            key: device_key(d),
            label: d.label(),
        }),
        if d.backend == "nvidia" { 2 } else { 1 },
    )
    .with_factory(&format!("hwmedia:{}:{}", d.backend, d.node))
}

pub fn physical_reports(
    reports: Vec<tv_core::media_policy::decode_attempts::DeviceReport>,
    visible: Option<Vec<u32>>,
) -> Vec<tv_core::media_policy::decode_attempts::DeviceReport> {
    reports
        .into_iter()
        .filter_map(|mut r| {
            let ordinal: usize = r.key.strip_prefix("cuda:")?.parse().ok()?;
            let physical = match &visible {
                Some(list) => *list.get(ordinal)?,
                None => ordinal as u32,
            };
            r.key = format!("cuda:{physical}");
            Some(r)
        })
        .collect()
}

pub fn options_for(
    need: &tv_core::media_policy::decode_attempts::StreamNeed,
) -> tv_core::media_policy::decode_attempts::DecodeOptions {
    if software_forced() {
        return tv_core::media_policy::decode_attempts::DecodeOptions::default();
    }
    let hardware = devices()
        .into_iter()
        .map(|d| {
            let caps = backend_for(&d).capabilities();
            (d, caps)
        })
        .collect();
    let mut options = options_from(
        need,
        hardware,
        &lumina_video_core::capabilities::software_decoders(),
    );
    options.devices = physical_reports(
        lumina_video_core::gpu_memory::cuda_devices(),
        lumina_video_core::gpu_memory::visible_indices(
            std::env::var("CUDA_VISIBLE_DEVICES").ok().as_deref(),
        ),
    );
    options
}

pub fn options_from(
    need: &tv_core::media_policy::decode_attempts::StreamNeed,
    hardware: Vec<(Device, hwmedia::Capabilities)>,
    software: &[lumina_video_core::playback_plan::DecoderCaps],
) -> tv_core::media_policy::decode_attempts::DecodeOptions {
    let accepts = |d: &lumina_video_core::playback_plan::DecoderCaps| {
        d.refusal_for(&need.codec, need.bit_depth, need.width, need.height)
            .is_none()
    };
    let mut candidates: Vec<_> = hardware
        .iter()
        .filter(|(_, caps)| {
            lumina_video_core::capabilities::hardware_decoders(caps)
                .iter()
                .any(accepts)
        })
        .map(|(d, _)| candidate_of(d))
        .collect();
    if software.iter().any(accepts) {
        candidates
            .push(tv_core::media_policy::decode_attempts::DecodeCandidate::software(SOFTWARE, 0));
    }
    tv_core::media_policy::decode_attempts::DecodeOptions {
        candidates,
        devices: Vec::new(),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Pin {
    #[default]
    Any,
    Software,
    Device(String),
}

pub fn pin_of(
    candidate: Option<&tv_core::media_policy::decode_attempts::DecodeCandidate>,
) -> Result<Pin, String> {
    let Some(c) = candidate else {
        return Ok(Pin::Any);
    };
    if !c.hardware {
        return Ok(Pin::Software);
    }
    let key = c
        .device
        .as_ref()
        .map(|d| d.key.clone())
        .ok_or_else(|| format!("{} names no device", c.backend))?;
    if !devices().iter().any(|d| device_key(d) == key) {
        return Err(format!("{} is not on this machine", c.name()));
    }
    Ok(Pin::Device(key))
}

pub fn open_pinned(
    url: &str,
    pin: &Pin,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> Result<Opened, String> {
    match pin {
        Pin::Any => open_video(url, false, cancel),
        Pin::Software => open_video(url, true, cancel),
        Pin::Device(key) => {
            let chosen: Vec<Candidate> = hardware_candidates()
                .into_iter()
                .filter(|c| device_key(&c.device) == *key)
                .collect();
            open_with(url, chosen, false, false, cancel)
        }
    }
}

pub fn open_video(
    url: &str,
    hardware_disabled: bool,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> Result<Opened, String> {
    let hardware_disabled = hardware_disabled || software_forced();
    let candidates = if hardware_disabled {
        Vec::new()
    } else {
        hardware_candidates()
    };
    open_with(url, candidates, hardware_disabled, true, cancel)
}

fn open_with(
    url: &str,
    candidates: Vec<Candidate>,
    hardware_disabled: bool,
    software_fallback: bool,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> Result<Opened, String> {
    let attempts = Arc::new(Attempts::default());
    let providers =
        Arc::new(providers(candidates, attempts.clone()).ok_or("this build has no media backend")?);
    let mut decoder = lumina_video_core::media_decoder::MediaVideoDecoder::open_with_cancel(
        url,
        providers.clone(),
        hardware_disabled,
        cancel,
    )
    .map_err(|e| e.to_string())?;
    let info = lumina_video_core::video::VideoDecoderBackend::decode_path(&decoder);
    if !software_fallback {
        if info.is_software() {
            let why = attempts
                .list()
                .last()
                .map(|a| a.result.clone())
                .unwrap_or_else(|| reason_text(&info.reason));
            return Err(format!("Decoder initialization failed: {why}"));
        }
        decoder = decoder.without_software_fallback();
    }
    log::info!(
        "decode path {:?} ({}), attempts: {}",
        info.path,
        reason_text(&info.reason),
        attempts
            .list()
            .iter()
            .map(|a| format!("{} {}: {}", a.decoder, a.device, a.result))
            .collect::<Vec<_>>()
            .join("; ")
    );
    Ok(Opened {
        decoder,
        providers,
        attempts,
    })
}

pub fn reason_text(reason: &DecodePathReason) -> String {
    match reason {
        DecodePathReason::CapabilityQuery(why) => why.clone(),
        DecodePathReason::HardwareOpenFailed(why) => format!("hardware failed to open: {why}"),
        DecodePathReason::HardwareFailedDuringPlayback(why) => {
            format!("hardware failed while playing: {why}")
        }
        DecodePathReason::HardwareDisabledByHost => "hardware decode is off for this play".into(),
        DecodePathReason::Requested => "software requested".into(),
    }
}

pub fn pick_of(info: &DecodePathInfo, attempts: Vec<DecoderAttempt>) -> DecoderPick {
    match &info.path {
        DecodePath::Hardware { backend } => DecoderPick {
            element: backend.clone(),
            hardware: true,
            reason: None,
            attempts,
        },
        DecodePath::Software => DecoderPick {
            element: "ffmpeg software".into(),
            hardware: false,
            reason: Some(reason_text(&info.reason)),
            attempts,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_video_core::media_backend::DecodedVideo;
    use lumina_video_core::media_backend::{Receive, StreamKind};

    struct Fake {
        support: Result<(), String>,
        open_ok: bool,
    }

    struct NoFrames;

    impl VideoDecode for NoFrames {
        fn send(&mut self, _: &lumina_video_core::media_backend::Packet) -> Result<(), MediaError> {
            Ok(())
        }
        fn drain(&mut self) {}
        fn receive(&mut self) -> Result<Receive<DecodedVideo>, MediaError> {
            Ok(Receive::NeedInput)
        }
        fn flush(&mut self) {}
    }

    impl VideoDecoderProvider for Fake {
        fn name(&self) -> &str {
            "fake"
        }
        fn hardware_label(&self, _: &StreamInfo) -> Option<String> {
            Some("hwmedia:fake".into())
        }
        fn supports(&self, _: &StreamInfo) -> Result<(), String> {
            self.support.clone()
        }
        fn supports_raw(&self, _: RawCodec) -> Result<(), String> {
            Err("no".into())
        }
        fn open_raw(&self, _: &RawVideoSpec) -> Result<RawVideoDecoder, MediaError> {
            Err(MediaError::Unsupported("no".into()))
        }
        fn open(
            &self,
            _: &StreamInfo,
            _: DecoderOptions,
        ) -> Result<Box<dyn VideoDecode>, MediaError> {
            if self.open_ok {
                Ok(Box::new(NoFrames))
            } else {
                Err(MediaError::Open("out of memory".into()))
            }
        }
    }

    fn stream() -> StreamInfo {
        StreamInfo {
            index: 0,
            kind: StreamKind::Video,
            codec: "hevc".into(),
            extradata: Vec::new(),
            native: Default::default(),
            profile: None,
            bit_depth: Some(8),
            language: None,
            title: None,
            default: true,
            forced: false,
            hearing_impaired: false,
            bitmap_subtitle: false,
            width: 3840,
            height: 1604,
            frame_rate: Some(23.976),
            pixel_aspect_ratio: None,
            channels: 0,
            sample_rate: 0,
            bit_rate: 0,
            time_base: (1, 1000),
            start_time: None,
        }
    }

    fn gpu(index: usize) -> Device {
        Device {
            backend: "nvidia",
            index,
            ordinal: index,
            node: format!("0000:{index:02}:00.0"),
        }
    }

    fn recording(
        device: Device,
        fake: Fake,
        attempts: &Arc<Attempts>,
        bad: &Arc<Mutex<Vec<String>>>,
    ) -> Recording {
        Recording {
            candidate: candidate_with(device, Box::new(fake)),
            attempts: attempts.clone(),
            known_bad: bad.clone(),
        }
    }

    #[test]
    fn a_failed_open_is_recorded_and_the_next_device_is_tried_and_named() {
        let attempts = Arc::new(Attempts::default());
        let bad = Arc::new(Mutex::new(Vec::new()));
        let first = recording(
            gpu(0),
            Fake {
                support: Ok(()),
                open_ok: false,
            },
            &attempts,
            &bad,
        );
        let second = recording(
            gpu(1),
            Fake {
                support: Ok(()),
                open_ok: true,
            },
            &attempts,
            &bad,
        );
        let s = stream();
        assert!(first.supports(&s).is_ok());
        assert!(first.open(&s, DecoderOptions::default()).is_err());
        assert!(second.supports(&s).is_ok());
        assert!(second.open(&s, DecoderOptions::default()).is_ok());
        assert_eq!(
            second.hardware_label(&s).as_deref(),
            Some("hwmedia:fake on GPU 1")
        );
        let list = attempts.list();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].device.as_str(), list[0].ok), ("GPU 0", false));
        assert!(list[0].result.contains("out of memory"));
        assert_eq!(
            (list[1].device.as_str(), list[1].result.as_str()),
            ("GPU 1", "playing")
        );
    }

    #[test]
    fn a_device_that_failed_is_skipped_on_the_next_open_of_the_same_stream() {
        let attempts = Arc::new(Attempts::default());
        let bad = Arc::new(Mutex::new(Vec::new()));
        let first = recording(
            gpu(0),
            Fake {
                support: Ok(()),
                open_ok: false,
            },
            &attempts,
            &bad,
        );
        let s = stream();
        let _ = first.open(&s, DecoderOptions::default());
        let again = first.supports(&s).unwrap_err();
        assert!(again.contains("skipped"), "{again}");
        let mut other = s.clone();
        other.codec = "h264".into();
        assert!(first.supports(&other).is_ok());
    }

    #[test]
    fn a_capability_refusal_is_an_attempt_with_its_reason() {
        let attempts = Arc::new(Attempts::default());
        let bad = Arc::new(Mutex::new(Vec::new()));
        let r = recording(
            gpu(0),
            Fake {
                support: Err("hwmedia route plays 8 bit video, this stream is 10 bit".into()),
                open_ok: true,
            },
            &attempts,
            &bad,
        );
        assert!(r.supports(&stream()).is_err());
        assert!(attempts.list()[0].result.contains("10 bit"));
    }

    #[test]
    fn a_hardware_only_hevc_device_leaves_h264_to_the_builds_software_decoder() {
        use lumina_video_core::playback_plan::DecoderCaps;
        use tv_core::media_policy::decode_attempts::StreamNeed;
        let mut caps = hwmedia::Capabilities::empty("fake");
        let mut e = hwmedia::CodecCaps::new(
            hwmedia::Media::Video,
            hwmedia::Direction::Decode,
            hwmedia::Codec::Hevc,
            hwmedia::Implementation::Hardware,
        );
        e.bit_depths = vec![8, 10];
        caps.entries.push(e);
        let software: Vec<DecoderCaps> = ["h264", "hevc"]
            .iter()
            .map(|c| DecoderCaps {
                name: format!("software {c}"),
                hardware: false,
                codec: c.to_string(),
                max_width: u32::MAX,
                max_height: u32::MAX,
                bit_depths: vec![],
                native: Vec::new(),
                pci_bus_id: None,
            })
            .collect();
        let need = |codec: &str| StreamNeed {
            codec: codec.into(),
            profile: None,
            bit_depth: 8,
            width: 1920,
            height: 1080,
            level: None,
        };
        let names = |codec: &str| -> Vec<String> {
            options_from(&need(codec), vec![(gpu(0), caps.clone())], &software)
                .candidates
                .iter()
                .map(|c| c.name())
                .collect()
        };
        assert_eq!(names("h264"), ["ffmpeg software"]);
        assert_eq!(
            names("hevc"),
            ["hwmedia nvidia on GPU 0", "ffmpeg software"]
        );
        assert!(
            options_from(&need("av1"), vec![(gpu(0), caps)], &software)
                .candidates
                .is_empty()
        );
    }

    #[test]
    fn memory_reports_follow_the_physical_gpu_not_the_cuda_ordinal() {
        use tv_core::media_policy::decode_attempts::DeviceReport;
        let report = |k: &str| DeviceReport {
            key: k.into(),
            free_bytes: Some(1),
            total_bytes: Some(2),
        };
        let mapped = physical_reports(vec![report("cuda:0")], Some(vec![1]));
        assert_eq!(mapped[0].key, "cuda:1");
        let same = physical_reports(vec![report("cuda:0"), report("cuda:1")], None);
        assert_eq!(same[1].key, "cuda:1");
    }

    #[test]
    fn pins_map_to_software_any_or_a_present_device() {
        use tv_core::media_policy::decode_attempts::{DecodeCandidate, DecodeDevice};
        assert_eq!(pin_of(None), Ok(Pin::Any));
        assert_eq!(
            pin_of(Some(&DecodeCandidate::software(SOFTWARE, 0))),
            Ok(Pin::Software)
        );
        let missing = DecodeCandidate::hardware(
            "hwmedia nvidia",
            Some(DecodeDevice {
                key: "cuda:7".into(),
                label: "GPU 7".into(),
            }),
            2,
        );
        let err = pin_of(Some(&missing)).unwrap_err();
        assert!(
            err.contains("GPU 7") && err.contains("not on this machine"),
            "{err}"
        );
    }

    #[test]
    fn devices_come_from_the_driver_listing_in_bus_order() {
        let dir = tempfile::tempdir().unwrap();
        for bus in ["0000:21:00.0", "0000:01:00.0"] {
            std::fs::create_dir(dir.path().join(bus)).unwrap();
        }
        let d = nvidia_devices(dir.path());
        assert_eq!(
            d.iter().map(|d| d.label()).collect::<Vec<_>>(),
            ["GPU 0", "GPU 1"]
        );
        assert_eq!(d[1].node, "0000:21:00.0");
        let dri = tempfile::tempdir().unwrap();
        let sys = tempfile::tempdir().unwrap();
        for n in ["renderD129", "card0", "renderD128", "renderD130"] {
            std::fs::write(dri.path().join(n), b"").unwrap();
        }
        for (node, driver) in [("renderD128", "nvidia"), ("renderD129", "i915")] {
            let dev = sys.path().join(format!("dev-{node}"));
            std::fs::create_dir_all(sys.path().join(node)).unwrap();
            std::fs::create_dir_all(&dev).unwrap();
            std::os::unix::fs::symlink(&dev, sys.path().join(node).join("device")).unwrap();
            std::os::unix::fs::symlink(format!("/drivers/{driver}"), dev.join("driver")).unwrap();
        }
        let nodes = vaapi_devices_in(dri.path(), sys.path());
        assert_eq!(nodes.len(), 2, "{nodes:?}");
        assert!(nodes[0].node.ends_with("renderD129"));
        assert!(nodes[1].node.ends_with("renderD130"));
    }

    #[test]
    fn the_software_pick_carries_the_reason() {
        let info = DecodePathInfo::software(DecodePathReason::CapabilityQuery(
            "hwmedia route plays 8 bit video, this stream is 10 bit".into(),
        ));
        let p = pick_of(&info, Vec::new());
        assert_eq!(p.element, "ffmpeg software");
        assert!(!p.hardware);
        assert!(p.reason.unwrap().contains("10 bit"));
        let hw = pick_of(
            &DecodePathInfo::hardware("hwmedia:nvidia on GPU 1"),
            Vec::new(),
        );
        assert!(hw.hardware && hw.reason.is_none());
    }
}
