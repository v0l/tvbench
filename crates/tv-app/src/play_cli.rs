use std::path::Path;

use lumina_video_core::audio_outlook::{AudioAbility, TrackFacts};
use lumina_video_core::audio_policy::OutputPreference;
use lumina_video_core::capabilities::GpuSelection;
use lumina_video_core::player_builder::{
    PlayerBuilder, PlayerRoute, PresentedLayer, audio_ability,
};
use lumina_video_core::probe::{
    AudioSwitch, CheckOptions, ProbeOptions, RefreshPolicy, Report, caps, check, measure_audio,
    options_json, plan, read_rate,
};
use tv_core::audio::outputs::{AudioOutputs, ProcOutputs};
use tv_core::badges::AudioInfo;

use crate::audio_control::AudioControl;

pub const USAGE: &str = crate::cli::PLAY_USAGE;

#[derive(Debug, PartialEq)]
pub struct Request {
    pub action: Action,
    pub json: bool,
    pub seconds: f64,
    pub null_audio: bool,
    pub software: bool,
    pub mask_16bit: bool,
    pub pause_for: Option<f64>,
    pub start_secs: u64,
    pub switch_audio: Option<AudioSwitch>,
}

pub type LayerSource<'a> = &'a dyn Fn() -> Result<Option<PresentedLayer>, String>;

#[derive(Debug, PartialEq)]
pub enum Action {
    Caps,
    Tv,
    MeasureAudio,
    Plan(String),
    Check(String),
    Read(String),
}

pub fn parse(args: &[String]) -> Result<Request, String> {
    let mut it = args.iter();
    let verb = it.next().map(String::as_str).ok_or(USAGE)?;
    let mut source: Option<String> = None;
    let mut r = Request {
        action: Action::Caps,
        json: false,
        seconds: 3.0,
        null_audio: false,
        software: false,
        mask_16bit: false,
        pause_for: None,
        start_secs: 0,
        switch_audio: None,
    };
    let mut switch_after = None;
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => r.json = true,
            "--null-audio" => r.null_audio = true,
            "--software" => r.software = true,
            "--mask-16bit" => r.mask_16bit = true,
            "--pause-for" => {
                r.pause_for = Some(
                    it.next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|s| *s > 0.0)
                        .ok_or("--pause-for needs a positive number")?,
                )
            }
            "--switch-audio" => {
                let track = it
                    .next()
                    .and_then(|v| match v.as_str() {
                        "next" => Some(None),
                        id => id.parse::<i64>().ok().map(Some),
                    })
                    .ok_or("--switch-audio needs next or a track number")?;
                r.switch_audio = Some(AudioSwitch {
                    after_secs: 0.0,
                    track,
                });
            }
            "--switch-after" => {
                switch_after = Some(
                    it.next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|s| *s > 0.0)
                        .ok_or("--switch-after needs a positive number")?,
                )
            }
            "--start" => {
                r.start_secs = it
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .ok_or("--start needs a position in whole seconds")?
            }
            "--seconds" => {
                r.seconds = it
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|s| *s > 0.0)
                    .ok_or("--seconds needs a positive number")?
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}\n{USAGE}"));
            }
            other => {
                if source.replace(other.to_string()).is_some() {
                    return Err(USAGE.into());
                }
            }
        }
    }
    match (r.switch_audio.as_mut(), switch_after) {
        (Some(s), after) => {
            s.after_secs = after.unwrap_or(r.seconds / 2.0);
            if s.after_secs >= r.seconds {
                return Err("--switch-after must be shorter than --seconds".into());
            }
        }
        (None, Some(_)) => return Err("--switch-after needs --switch-audio".into()),
        (None, None) => {}
    }
    r.action = match (verb, source) {
        ("caps", None) => Action::Caps,
        ("tv", None) => Action::Tv,
        ("measure-audio", None) => Action::MeasureAudio,
        ("plan", Some(s)) => Action::Plan(s),
        ("check", Some(s)) => Action::Check(s),
        ("read", Some(s)) => Action::Read(s),
        _ => return Err(USAGE.into()),
    };
    Ok(r)
}

pub fn is_play(args: &[String]) -> bool {
    args.first().is_some_and(|a| a == "play")
}

fn is_media_path(source: &str) -> bool {
    source.contains("://") || source.starts_with('/') || source.starts_with("./")
}

#[derive(Debug, PartialEq)]
pub struct Source {
    pub url: String,
    pub start_secs: u32,
    pub listed: Option<Vec<AudioInfo>>,
}

impl Source {
    fn file(url: &str) -> Source {
        Source {
            url: url.to_string(),
            start_secs: 0,
            listed: None,
        }
    }
}

pub fn resolve_source(source: &str) -> Result<Source, String> {
    if is_media_path(source) {
        return Ok(Source::file(source));
    }
    let mut app = crate::app::App::from_config();
    app.wait_loaded_within(std::time::Duration::from_secs(20));
    let stream = item_stream(&app, source)?;
    let listed = tv_core::media::MediaId::parse(source).and_then(|id| {
        let ctx = tv_core::provider::Ctx::default();
        app.env.data.details_blocking(&ctx, &id).ok()
    });
    Ok(Source {
        url: stream.url,
        start_secs: stream.resume_secs,
        listed: listed.map(|d| d.item.media.audio),
    })
}

fn plan_report(
    source: &Source,
    probe: &ProbeOptions,
    speaker_limit: Option<u32>,
) -> Result<Report, String> {
    let layer = PresentedLayer::platform(WINDOW_CHECK_SIZE);
    let mut builder = PlayerBuilder::new(&source.url)
        .start_at(probe.start_secs as u32)
        .audio_preference(probe.preference);
    if let Some(layer) = layer.clone() {
        builder = builder.with_presented_layer(layer);
    }
    let config = builder.negotiate();
    let mut report = match config.route() {
        PlayerRoute::Frames => plan(&source.url, probe)?,
        PlayerRoute::Presented => Report {
            json: serde_json::json!({
                "source": tv_core::redact::place(&source.url),
                "plan": { "options": options_json(&config.plan()?) },
            }),
        },
    };
    let ability = audio_ability(layer.as_ref(), speaker_limit)?;
    report.json["route"] = config.route().name().into();
    report.json["details_page"] = details_page(
        &ability,
        &config.audio_tracks()?,
        source.listed.as_deref(),
        probe.preference,
    );
    Ok(report)
}

pub fn details_page(
    ability: &AudioAbility,
    tracks: &[TrackFacts],
    listed: Option<&[AudioInfo]>,
    preference: OutputPreference,
) -> serde_json::Value {
    let read: Vec<AudioInfo> = tracks.iter().map(crate::audio_outlook::info_of).collect();
    let audio = listed.unwrap_or(&read);
    let facts: Vec<TrackFacts> = audio.iter().map(crate::audio_outlook::facts_of).collect();
    let name = |a: &AudioInfo| {
        a.choice()
            .map_or_else(|| a.codec.clone().unwrap_or_default(), |c| c.text())
    };
    serde_json::json!({
        "tracks_from": if listed.is_some() { "the source" } else { "the file" },
        "tracks": audio.iter().map(name).collect::<Vec<_>>(),
        "plays": match ability.outlook(&facts, preference) {
            Ok(o) => o.out.display(),
            Err(why) => why,
        },
        "note": crate::audio_outlook::note(ability, audio, preference),
    })
}

pub fn item_stream(app: &crate::app::App, source: &str) -> Result<tv_core::media::Stream, String> {
    let id = tv_core::media::MediaId::parse(source)
        .ok_or_else(|| format!("{source} is not a file, a URL or a provider:id item"))?;
    let ctx = tv_core::provider::Ctx::default();
    app.env
        .data
        .first_stream_blocking(&ctx, &id)
        .map_err(|e| format!("{source}: no stream: {e:?}"))
}

pub fn refresh_policy(
    policy: tv_core::refresh::Match,
    modes: Vec<tv_core::refresh::Mode>,
    desktop: tv_core::refresh::Mode,
) -> RefreshPolicy {
    RefreshPolicy(std::sync::Arc::new(move |fps, height| {
        let want = tv_core::refresh::Want::Content(tv_core::refresh::Content { fps, height });
        let mode = tv_core::refresh::target(policy, want, &modes, desktop).unwrap_or(desktop);
        vec![mode.refresh_mhz]
    }))
}

pub fn audio_route(
    dir: &Path,
    outputs: std::sync::Arc<dyn AudioOutputs>,
    host: tv_core::audio::host::Host,
) -> AudioControl {
    let server: std::sync::Arc<dyn crate::audio_control::SoundServer> =
        std::sync::Arc::new(crate::audio_control::FakeServer::default());
    let mut audio = AudioControl::with_host(outputs, host, server);
    audio.load_from(dir);
    audio
}

pub fn use_app_sink(audio: &AudioControl) {
    use tv_core::audio::settings::SinkTarget;
    let id = match &audio.resolved.target {
        SinkTarget::SystemDefault | SinkTarget::Unset => None,
        SinkTarget::Named(n) => lumina_video_core::audio_output::find_output_id(n),
        SinkTarget::Alsa(d) => Some(lumina_video_core::audio_output::alsa_output_id(d)),
    };
    lumina_video_core::audio_output::set_preferred_output(id);
}

#[cfg(all(feature = "os", target_os = "linux"))]
fn connector_refresh(dir: &Path) -> Option<RefreshPolicy> {
    let policy = tv_core::store::config_store(dir)
        .ok()
        .and_then(|s| {
            serde_json::from_value(serde_json::Value::String(
                s.setting(&tv_store::settings::REFRESH_MATCH),
            ))
            .ok()
        })
        .unwrap_or_default();
    let mut cards: Vec<_> = std::fs::read_dir("/dev/dri")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("card"))
        })
        .collect();
    cards.sort();
    cards.iter().find_map(|card| {
        let read = crate::kms_scanout::read_connector_modes(card).ok()?;
        Some(refresh_policy(policy, read.modes, read.desktop))
    })
}

#[cfg(not(all(feature = "os", target_os = "linux")))]
fn connector_refresh(_dir: &Path) -> Option<RefreshPolicy> {
    None
}

pub fn app_probe_options(
    dir: &Path,
    mask_16bit: bool,
    audio: &AudioControl,
    refresh_for: Option<RefreshPolicy>,
    start_secs: u32,
) -> ProbeOptions {
    ProbeOptions {
        sink_max_channels: audio.speaker_limit(),
        refresh_for,
        start_secs: f64::from(start_secs),
        ..probe_options(dir, mask_16bit)
    }
}

fn probe_options(dir: &Path, mask_16bit: bool) -> ProbeOptions {
    let preference = tv_core::store::config_store(dir)
        .ok()
        .and_then(|s| {
            OutputPreference::from_label(&s.setting(&tv_store::settings::AUDIO_OUTPUT_PREFERENCE))
        })
        .unwrap_or_default();
    ProbeOptions {
        selection: GpuSelection {
            pci_bus: std::env::var("TVBENCH_GPU_BUS").ok(),
            masked: if mask_16bit {
                wgpu::Features::TEXTURE_FORMAT_16BIT_NORM
            } else {
                wgpu::Features::empty()
            },
        },
        preference,
        audio_history: Some(crate::config::audio_buffer_history_file(dir)),
        ..ProbeOptions::default()
    }
}

pub fn run(args: &[String], dir: &Path, layer: LayerSource) -> Result<String, String> {
    let request = parse(&args[1..])?;
    let report_for = |source: &str| -> Result<(Source, ProbeOptions, Option<u32>), String> {
        let source = resolve_source(source)?;
        let audio = audio_route(
            dir,
            std::sync::Arc::new(ProcOutputs::system()),
            tv_core::audio::host::Host::detect(),
        );
        use_app_sink(&audio);
        let probe = app_probe_options(
            dir,
            request.mask_16bit,
            &audio,
            connector_refresh(dir),
            source
                .start_secs
                .max(u32::try_from(request.start_secs).unwrap_or(u32::MAX)),
        );
        Ok((source, probe, audio.speaker_limit()))
    };
    let probe = probe_options(dir, request.mask_16bit);
    let report: Report = match &request.action {
        Action::Caps => caps(&probe),
        Action::Tv => tv_report(),
        Action::MeasureAudio => measure_audio(
            request.seconds as u64,
            Some(&crate::config::audio_buffer_history_file(dir)),
        )?,
        Action::Read(s) => {
            let source = resolve_source(s)?;
            read_rate(
                &source.url,
                request.start_secs.max(u64::from(source.start_secs)),
                request.seconds,
            )?
        }
        Action::Plan(s) => {
            let (source, probe, speaker_limit) = report_for(s)?;
            plan_report(&source, &probe, speaker_limit)?
        }
        Action::Check(s) => {
            let (Source { url, .. }, probe, _) = report_for(s)?;
            let selection = probe.selection.clone();
            let start_secs = probe.start_secs as u32;
            if let Some(layer) = layer()? {
                return print(
                    &lumina_video_core::presented::check_presented(
                        &url,
                        &probe,
                        request.seconds,
                        request.switch_audio.as_ref(),
                        layer,
                    )?,
                    request.json,
                );
            }
            let mut report = check(
                &url,
                &CheckOptions {
                    probe,
                    seconds: request.seconds,
                    null_audio: request.null_audio,
                    software: request.software,
                    pause_for: request.pause_for,
                    prepared: false,
                    switch_audio: request.switch_audio,
                },
            )?;
            if cfg!(feature = "desktop") && report.json.get("video").is_some() {
                lumina_video_core::decode_open::force_software(request.software);
                report.json["window"] =
                    window_pictures(&url, start_secs, &selection, request.seconds)
                        .unwrap_or_else(|why| serde_json::json!({ "error": why }));
            }
            report
        }
    };
    print(&report, request.json)
}

fn print(report: &Report, json: bool) -> Result<String, String> {
    Ok(if json {
        serde_json::to_string_pretty(&report.json).map_err(|e| e.to_string())? + "\n"
    } else {
        report.text()
    })
}

const WINDOW_CHECK_SIZE: (u32, u32) = (640, 360);
const WINDOW_CHECK_OPEN: std::time::Duration = std::time::Duration::from_secs(60);
const WINDOW_CHECK_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

fn window_pictures(
    url: &str,
    start_secs: u32,
    selection: &GpuSelection,
    seconds: f64,
) -> Result<serde_json::Value, String> {
    use crate::player::Player;
    use lumina_video_core::player_api::PlayerEvent;
    use std::time::Instant;

    let instance = wgpu::Instance::default();
    let (adapter, device, queue) =
        lumina_video_core::capabilities::open_gpu(&instance, None, selection)?;
    let gpu = std::sync::Arc::new(glass_bench_render::Gpu {
        instance,
        adapter,
        device,
        queue,
    });
    let peak =
        lumina_video_core::display_probe::read_window_display(Path::new("/sys/class/drm"), None)
            .and_then(|(_, hdr)| hdr?.max_nits)
            .unwrap_or(glass_bench_render::tonemap::DEFAULT_DISPLAY_PEAK_NITS as f32);
    let mut player =
        crate::lumina_player::LuminaPlayer::new(gpu.clone(), glass_bench_render::SCENE_FORMAT);
    let layer = player.layer();
    let mut window =
        crate::picture_watch::OffscreenWindow::new(gpu, layer.clone(), WINDOW_CHECK_SIZE)?;
    let mut tallies: Vec<_> = crate::surface_plan::window_plans()
        .into_iter()
        .map(|plan| (plan, crate::picture_watch::Tally::default()))
        .collect();
    player.start(url, start_secs)?;
    let opened = Instant::now();
    let mut first: Option<Instant> = None;
    let mut sampled = opened;
    while first.is_none_or(|at| at.elapsed().as_secs_f64() < seconds) {
        for event in player.poll() {
            if let PlayerEvent::Failed(why) = event {
                return Err(why);
            }
        }
        if !player.is_running() {
            break;
        }
        if player.has_frame() {
            first.get_or_insert_with(Instant::now);
            if sampled.elapsed() >= WINDOW_CHECK_EVERY {
                sampled = Instant::now();
                for (plan, tally) in &mut tallies {
                    tally.add(window.picture(*plan, peak)?);
                }
            }
        } else if opened.elapsed() > WINDOW_CHECK_OPEN {
            return Err("the app player showed no frame".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    let tone = layer.tone();
    let colour = player.colour();
    player.stop();
    let surfaces: Vec<_> = tallies
        .iter()
        .map(|(plan, tally)| {
            serde_json::json!({
                "format": format!("{:?}", plan.format),
                "color_space": format!("{:?}", plan.color_space),
                "samples": tally.samples,
                "black_samples": tally.black,
                "mean_picture_luma": tally.presented_mean(),
                "mean_decoded_luma": tally.source_mean(),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "colour": colour.map(|c| format!("{c:?}")),
        "tone": tone.map(|t| format!("{t:?}")),
        "display_peak_nits": peak,
        "surfaces": surfaces,
    }))
}

fn tv_report() -> Report {
    let device = hwmedia::webos::device::read_device();
    let sound = hwmedia::webos::device::read_sound();
    tv_report_of(&device, &sound)
}

pub fn tv_report_of(
    device: &hwmedia::webos::device::DeviceReading,
    sound: &hwmedia::webos::device::SoundReading,
) -> Report {
    use hwmedia::webos::offer;
    use lumina_video_core::audio_passthrough::platform_route_to;
    let output = hwmedia::webos::device::sink_from(sound);
    let audio = offer::starfish_audio_entries(device);
    let route = platform_route_to("tv", &audio, &output);
    let video: Vec<serde_json::Value> = offer::starfish_video_entries(device)
        .iter()
        .map(|e| {
            serde_json::json!({
                "codec": e.codec.name(),
                "max": format!("{}x{}@{}", e.max_width, e.max_height, e.max_frame_rate),
                "hdr": e.hdr.iter().map(|h| format!("{h:?}")).collect::<Vec<_>>(),
                "unverified": e.unverified,
            })
        })
        .collect();
    let formats: Vec<serde_json::Value> = route
        .formats
        .iter()
        .map(|v| {
            serde_json::json!({
                "format": v.format.label(),
                "support": v.support.word(),
                "reason": v.support.reason(),
                "max_channels": v.max_channels,
            })
        })
        .collect();
    Report {
        json: serde_json::json!({
            "read": offer::summary(device),
            "sound_output": lumina_video_core::presented::sound_output::label(&output),
            "video": video,
            "passthrough": formats,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_three_verbs_parse_with_their_options() {
        assert_eq!(parse(&a(&["caps", "--json"])).unwrap().action, Action::Caps);
        assert_eq!(parse(&a(&["tv"])).unwrap().action, Action::Tv);
        assert_eq!(
            parse(&a(&["measure-audio", "--seconds", "30"]))
                .unwrap()
                .action,
            Action::MeasureAudio
        );
        assert_eq!(
            parse(&a(&["plan", "/x.mkv"])).unwrap().action,
            Action::Plan("/x.mkv".into())
        );
        let r = parse(&a(&[
            "check",
            "jf:1",
            "--seconds",
            "5",
            "--null-audio",
            "--software",
        ]))
        .unwrap();
        assert_eq!(r.action, Action::Check("jf:1".into()));
        assert_eq!((r.seconds, r.null_audio, r.software), (5.0, true, true));
        let r = parse(&a(&["check", "/x.mkv", "--pause-for", "12"])).unwrap();
        assert_eq!(r.pause_for, Some(12.0));
        assert!(parse(&a(&["check", "/x.mkv", "--pause-for", "0"])).is_err());
        let switch = |extra: &[&str]| {
            let mut args = vec!["check", "/x.mkv", "--seconds", "20"];
            args.extend(extra);
            parse(&a(&args)).map(|r| r.switch_audio)
        };
        let asked = |after_secs, track| Ok(Some(AudioSwitch { after_secs, track }));
        assert_eq!(switch(&[]), Ok(None));
        assert_eq!(switch(&["--switch-audio", "next"]), asked(10.0, None));
        assert_eq!(
            switch(&["--switch-after", "5", "--switch-audio", "2"]),
            asked(5.0, Some(2))
        );
        assert!(switch(&["--switch-audio", "loud"]).is_err());
        assert!(switch(&["--switch-after", "5"]).is_err());
        assert!(switch(&["--switch-audio", "next", "--switch-after", "20"]).is_err());
        let r = parse(&a(&["read", "jf:1", "--start", "1200", "--seconds", "6"])).unwrap();
        assert_eq!(r.action, Action::Read("jf:1".into()));
        assert_eq!((r.start_secs, r.seconds), (1200, 6.0));
        assert!(parse(&a(&["read", "/x.mkv", "--start", "soon"])).is_err());
        assert!(parse(&a(&["read"])).is_err());
    }

    fn c4_reading() -> (
        hwmedia::webos::device::DeviceReading,
        hwmedia::webos::device::SoundReading,
    ) {
        use hwmedia::webos::device::*;
        let audio = |name: &str, channels| AudioLimit {
            name: name.into(),
            channels,
        };
        (
            DeviceReading {
                codec_file: Ok(CodecFile {
                    video: vec![VideoLimit {
                        name: "HEVC".into(),
                        codec: Some(hwmedia::Codec::Hevc),
                        max_width: 4096,
                        max_height: 2304,
                        max_frame_rate: 120,
                    }],
                    audio: vec![
                        audio("PCM", 2),
                        audio("AC3", 6),
                        audio("EAC3", 8),
                        audio("DTS", 6),
                    ],
                }),
                display: Ok(DisplayConfig {
                    hdr: Some(true),
                    dolby_vision: Some(true),
                    dolby_atmos: Some(true),
                }),
            },
            SoundReading {
                output: Ok(SoundOutput::Arc),
                arc: Ok(ArcState {
                    activation: "eARC".into(),
                    sads: vec![[0x15, 0x07, 0x50], [0x57, 0x06, 0x03], [0x3d, 0x1e, 0xc0]],
                    object_audio: Some(true),
                }),
                route: None,
            },
        )
    }

    #[test]
    fn play_tv_prints_what_the_c4_said_and_both_verdicts_per_format() {
        let (device, sound) = c4_reading();
        let text = tv_report_of(&device, &sound).text();
        assert!(text.contains("EAC3 8"), "{text}");
        assert!(text.contains("dolby vision Some(true)"), "{text}");
        assert!(text.contains("sound_output: eARC"), "{text}");
        assert!(text.contains("DolbyVision"), "{text}");
        let json = tv_report_of(&device, &sound).json;
        let word = |label: &str| {
            json["passthrough"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["format"] == label)
                .map(|f| f["support"].as_str().unwrap().to_string())
        };
        assert_eq!(
            word("Dolby Atmos (Dolby Digital Plus)").as_deref(),
            Some("yes")
        );
        assert_eq!(word("DTS").as_deref(), Some("yes"));
        assert_eq!(word("Dolby TrueHD").as_deref(), Some("no"));
        let unread = hwmedia::webos::device::DeviceReading {
            codec_file: Err("no file".into()),
            display: Err("no luna-send".into()),
        };
        let text = tv_report_of(&unread, &sound).text();
        assert!(text.contains("codec list not read: no file"), "{text}");
    }

    #[test]
    fn missing_sources_unknown_options_and_bad_numbers_print_usage() {
        for bad in [
            &["plan"][..],
            &["check"],
            &["caps", "extra"],
            &["nope"],
            &["check", "/x", "--seconds", "0"],
            &["check", "/x", "--wat"],
            &[],
        ] {
            assert!(parse(&a(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_provider_item_resolves_to_its_first_stream_url_and_an_unknown_one_is_refused() {
        let mut app = crate::app::App::stress();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Clip (2020).mp4");
        std::fs::write(&file, b"x").unwrap();
        let id = crate::bench::source::resolve_item(&mut app, file.to_str().unwrap(), dir.path())
            .unwrap();
        let stream = item_stream(&app, &format!("{}:{}", id.provider, id.id)).unwrap();
        assert!(stream.url.ends_with("Clip (2020).mp4"), "{}", stream.url);
        assert!(item_stream(&app, "nobody:movie-1").is_err());
        assert!(item_stream(&app, "junk").is_err());
    }

    #[test]
    fn paths_and_urls_pass_through_and_junk_is_refused() {
        assert_eq!(
            resolve_source("/a/b.mkv").unwrap(),
            Source::file("/a/b.mkv")
        );
        assert_eq!(
            resolve_source("http://h/x").unwrap(),
            Source::file("http://h/x")
        );
        assert!(resolve_source("nothing").is_err());
    }

    fn mode(width: u32, height: u32, refresh_mhz: u32) -> tv_core::refresh::Mode {
        tv_core::refresh::Mode {
            width,
            height,
            refresh_mhz,
        }
    }

    #[test]
    fn a_25_fps_film_plans_1080p50_from_a_connector_that_offers_it_in_another_mode() {
        let desktop = mode(2560, 1440, 59_950);
        let modes = vec![
            desktop,
            mode(1920, 1080, 60_000),
            mode(1920, 1080, 50_000),
            mode(1280, 720, 50_000),
        ];
        let policy = refresh_policy(tv_core::refresh::Match::Auto, modes.clone(), desktop);
        assert_eq!((policy.0)(25.0, 1080), vec![50_000]);
        let off = refresh_policy(tv_core::refresh::Match::Off, modes, desktop);
        assert_eq!((off.0)(25.0, 1080), vec![59_950]);
    }

    fn stereo_only_hdmi(root: &Path) {
        let write = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write(
            "cards",
            " 0 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0\n                      vc4-hdmi-0\n",
        );
        write(
            "card0/pcm0p/info",
            "card: 0\ndevice: 0\nsubdevice: 0\nid: MAI PCM i2s-hifi-0\nname: MAI PCM i2s-hifi-0\nsubname: subdevice #0\n",
        );
        write(
            "card0/eld#0.0",
            "monitor_present\t\t1\neld_valid\t\t1\nmonitor_name\t\tBenQ LCD\nspeakers\t\t[0x1] FL/FR\nsad_count\t\t1\nsad0_coding_type\t[0x1] LPCM\nsad0_channels\t\t2\nsad0_rates\t\t[0x07] 32000 44100 48000\n",
        );
    }

    #[test]
    fn a_stereo_only_receiver_limits_the_probe_to_two_channels_on_the_apps_own_sink() {
        let dir = tempfile::tempdir().unwrap();
        let asound = tempfile::tempdir().unwrap();
        stereo_only_hdmi(asound.path());
        let audio = audio_route(
            dir.path(),
            std::sync::Arc::new(ProcOutputs::new(asound.path())),
            tv_core::audio::host::Host::kiosk(),
        );
        assert_eq!(
            audio.resolved.target,
            tv_core::audio::settings::SinkTarget::Alsa("hw:CARD=vc4hdmi0,DEV=0".into())
        );
        let options = app_probe_options(dir.path(), false, &audio, None, 3395);
        assert_eq!(options.sink_max_channels, None);
        assert_eq!(options.start_secs, 3395.0);
    }
}
