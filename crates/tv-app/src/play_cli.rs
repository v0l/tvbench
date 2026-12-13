use std::path::Path;

use lumina_video_core::audio_policy::OutputPreference;
use lumina_video_core::capabilities::GpuSelection;
use lumina_video_core::probe::{caps, check, measure_audio, plan, CheckOptions, ProbeOptions, Report};

pub const USAGE: &str = crate::cli::PLAY_USAGE;

#[derive(Debug, PartialEq)]
pub struct Request {
    pub action: Action,
    pub json: bool,
    pub seconds: f64,
    pub null_audio: bool,
    pub software: bool,
    pub mask_16bit: bool,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Caps,
    MeasureAudio,
    Plan(String),
    Check(String),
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
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => r.json = true,
            "--null-audio" => r.null_audio = true,
            "--software" => r.software = true,
            "--mask-16bit" => r.mask_16bit = true,
            "--seconds" => {
                r.seconds = it
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|s| *s > 0.0)
                    .ok_or("--seconds needs a positive number")?
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}\n{USAGE}"))
            }
            other => {
                if source.replace(other.to_string()).is_some() {
                    return Err(USAGE.into());
                }
            }
        }
    }
    r.action = match (verb, source) {
        ("caps", None) => Action::Caps,
        ("measure-audio", None) => Action::MeasureAudio,
        ("plan", Some(s)) => Action::Plan(s),
        ("check", Some(s)) => Action::Check(s),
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

pub fn resolve_source(source: &str) -> Result<String, String> {
    if is_media_path(source) {
        return Ok(source.to_string());
    }
    let mut app = crate::app::App::from_config();
    app.wait_loaded();
    item_stream_url(&app, source)
}

pub fn item_stream_url(app: &crate::app::App, source: &str) -> Result<String, String> {
    let id = tv_core::media::MediaId::parse(source)
        .ok_or_else(|| format!("{source} is not a file, a URL or a provider:id item"))?;
    let ctx = tv_core::provider::Ctx::default();
    app.env
        .data
        .first_stream_blocking(&ctx, &id)
        .map(|s| s.url)
        .map_err(|e| format!("{source}: no stream: {e:?}"))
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

pub fn run(args: &[String], dir: &Path) -> Result<String, String> {
    let request = parse(&args[1..])?;
    let probe = probe_options(dir, request.mask_16bit);
    let report: Report = match &request.action {
        Action::Caps => caps(&probe),
        Action::MeasureAudio => measure_audio(
            request.seconds as u64,
            Some(&crate::config::audio_buffer_history_file(dir)),
        )?,
        Action::Plan(s) => plan(&resolve_source(s)?, &probe)?,
        Action::Check(s) => check(
            &resolve_source(s)?,
            &CheckOptions {
                probe,
                seconds: request.seconds,
                null_audio: request.null_audio,
                software: request.software,
            },
        )?,
    };
    Ok(if request.json {
        serde_json::to_string_pretty(&report.json).map_err(|e| e.to_string())? + "\n"
    } else {
        report.text()
    })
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
        assert_eq!(
            parse(&a(&["measure-audio", "--seconds", "30"])).unwrap().action,
            Action::MeasureAudio
        );
        assert_eq!(
            parse(&a(&["plan", "/x.mkv"])).unwrap().action,
            Action::Plan("/x.mkv".into())
        );
        let r = parse(&a(&["check", "jf:1", "--seconds", "5", "--null-audio", "--software"])).unwrap();
        assert_eq!(r.action, Action::Check("jf:1".into()));
        assert_eq!((r.seconds, r.null_audio, r.software), (5.0, true, true));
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
        let id = crate::bench::source::resolve_item(&mut app, file.to_str().unwrap(), dir.path()).unwrap();
        let url = item_stream_url(&app, &format!("{}:{}", id.provider, id.id)).unwrap();
        assert!(url.ends_with("Clip (2020).mp4"), "{url}");
        assert!(item_stream_url(&app, "nobody:movie-1").is_err());
        assert!(item_stream_url(&app, "junk").is_err());
    }

    #[test]
    fn paths_and_urls_pass_through_and_junk_is_refused() {
        assert_eq!(resolve_source("/a/b.mkv").unwrap(), "/a/b.mkv");
        assert_eq!(resolve_source("http://h/x").unwrap(), "http://h/x");
        assert!(resolve_source("nothing").is_err());
    }
}
