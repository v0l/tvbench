use std::path::Path;

use lumina_video_core::audio_outlook::{AudioAbility, TrackFacts};
use lumina_video_core::audio_policy::OutputPreference;
use lumina_video_core::report::{AudioSwitch, Report};
use tv_core::badges::AudioInfo;

pub const USAGE: &str = crate::cli::PLAY_USAGE;

#[derive(Debug, PartialEq)]
pub struct Request {
    pub action: Action,
    pub json: bool,
    pub seconds: f64,
    pub null_audio: bool,
    pub software: bool,
    pub hardware: bool,
    pub mask_16bit: bool,
    pub pause_for: Option<f64>,
    pub start_secs: u64,
    pub switch_audio: Option<AudioSwitch>,
    pub prefer: Option<OutputPreference>,
    pub then_prefer: Option<OutputPreference>,
    pub quality: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Caps,
    Tv,
    Display,
    MeasureAudio,
    Plan(String),
    Check(String),
    Read(String),
}

fn preference_word(preference: OutputPreference) -> String {
    let label = preference.label().to_lowercase();
    label.rsplit(' ').next().unwrap_or_default().to_string()
}

fn preference(word: Option<&String>) -> Result<Option<OutputPreference>, String> {
    OutputPreference::ALL
        .into_iter()
        .find(|p| word.is_some_and(|w| *w == preference_word(*p)))
        .map(Some)
        .ok_or_else(|| {
            let words = OutputPreference::ALL.map(preference_word).join(", ");
            format!("PREFERENCE is one of: {words}")
        })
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
        hardware: false,
        mask_16bit: false,
        pause_for: None,
        start_secs: 0,
        switch_audio: None,
        prefer: None,
        then_prefer: None,
        quality: None,
    };
    let mut switch_after = None;
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => r.json = true,
            "--null-audio" => r.null_audio = true,
            "--software" => r.software = true,
            "--hardware" => r.hardware = true,
            "--mask-16bit" => r.mask_16bit = true,
            "--prefer" => r.prefer = preference(it.next())?,
            "--then-prefer" => r.then_prefer = preference(it.next())?,
            "--quality" => {
                r.quality = Some(
                    it.next()
                        .filter(|v| !v.starts_with("--"))
                        .ok_or("--quality needs a quality id such as 20 or direct")?
                        .clone(),
                )
            }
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
    if r.software && r.hardware {
        return Err("--software and --hardware cannot both be given".into());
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
        ("display", None) => Action::Display,
        ("measure-audio", None) => Action::MeasureAudio,
        ("plan", Some(s)) => Action::Plan(s),
        ("check", Some(s)) => Action::Check(s),
        ("read", Some(s)) => Action::Read(s),
        _ => return Err(USAGE.into()),
    };
    Ok(r)
}

fn is_media_path(source: &str) -> bool {
    source.contains("://") || source.starts_with('/') || source.starts_with("./")
}

#[derive(Debug, PartialEq)]
pub struct Source {
    pub url: String,
    pub start_secs: u32,
    pub listed: Option<Vec<AudioInfo>>,
    pub server: Option<serde_json::Value>,
}

impl Source {
    pub(crate) fn file(url: &str) -> Source {
        Source {
            url: url.to_string(),
            start_secs: 0,
            listed: None,
            server: None,
        }
    }
}

pub fn resolve_source(source: &str, quality: Option<&str>) -> Result<Source, String> {
    if is_media_path(source) {
        return match quality {
            Some(_) => Err("--quality needs a provider:id item".into()),
            None => Ok(Source::file(source)),
        };
    }
    let mut app = crate::app::App::from_config();
    app.wait_loaded_within(std::time::Duration::from_secs(20));
    let (stream, server) = match quality {
        Some(option) => {
            let (stream, info) = quality_stream(&app, source, option)?;
            let asked = server_answer(option, &stream.url, &info);
            (stream, Some(asked))
        }
        None => (item_stream(&app, source)?, None),
    };
    let listed = tv_core::media::MediaId::parse(source).and_then(|id| {
        let ctx = tv_core::provider::Ctx::default();
        app.env.data.details_blocking(&ctx, &id).ok()
    });
    Ok(Source {
        url: stream.url,
        start_secs: stream.resume_secs,
        listed: listed.map(|d| d.item.media.audio),
        server,
    })
}

pub fn quality_stream(
    app: &crate::app::App,
    source: &str,
    option: &str,
) -> Result<(tv_core::media::Stream, tv_core::playback::StreamInfo), String> {
    let id = tv_core::media::MediaId::parse(source)
        .ok_or_else(|| format!("{source} is not a provider:id item"))?;
    let ctx = tv_core::provider::Ctx::default();
    let provider = app
        .env
        .data
        .registry
        .get(&id.provider)
        .ok_or_else(|| format!("{source}: no such source"))?;
    let quality = provider
        .quality()
        .ok_or_else(|| format!("{source}: this source has no quality choice"))?;
    pollster::block_on(quality.stream_with(&ctx, &id, option, 0))
        .map_err(|e| tv_core::redact::hide_urls(&format!("{source}: {e}")))
}

fn server_answer(
    option: &str,
    url: &str,
    info: &tv_core::playback::StreamInfo,
) -> serde_json::Value {
    let path = url.split('?').next().unwrap_or_default();
    let query = url.split_once('?').map_or("", |(_, q)| q);
    let sent: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            [
                "static=",
                "VideoCodec=",
                "AudioCodec=",
                "AudioStreamIndex=",
                "VideoBitrate=",
            ]
            .iter()
            .any(|key| pair.starts_with(key))
        })
        .collect();
    serde_json::json!({
        "quality": option,
        "method": format!("{:?}", info.method),
        "opens": path.rsplit('/').next().unwrap_or_default(),
        "asks": sent,
        "reason": info.reason,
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

pub fn stored_preference(dir: &Path) -> OutputPreference {
    tv_core::store::config_store(dir)
        .ok()
        .and_then(|s| {
            OutputPreference::from_label(&s.setting(&tv_store::settings::AUDIO_OUTPUT_PREFERENCE))
        })
        .unwrap_or_default()
}

pub fn print(report: &Report, json: bool) -> Result<String, String> {
    Ok(if json {
        serde_json::to_string_pretty(&report.json).map_err(|e| e.to_string())? + "\n"
    } else {
        report.text()
    })
}
