use std::sync::Arc;

use hwmedia::{Backend, Codec, Media};
use lumina_video_core::audio_passthrough::{
    PassthroughRoute, PlatformOutput, Support, platform_route_to,
};
use lumina_video_core::media_backend::{
    AudioDecoderProvider, ContainerInfo, DemuxerProvider, StreamInfo, StreamKind,
};
use lumina_video_core::packet_audio::OUTPUT_CHANNELS;
use tv_core::media_policy::audio_policy::{
    AudioCodec, Candidate, Decoders, OutputPreference, SinkCaps, TrackDesc, plan_audio,
    route_refusals,
};
use tv_core::media_policy::playback_plan::{
    OptionState, PlanOption, RANKED_BELOW, audio_route_name,
};

use super::platform_pcm::{PLATFORM_ROUTE, offered_audio};
use super::seam::hw_codec;
use crate::playback_options::{PlanRequest, Planner};

pub struct AudioPlanning {
    pub tracks: Vec<TrackDesc>,
    pub sink: SinkCaps,
    pub route: PassthroughRoute,
    pub candidates: Vec<Candidate>,
    pub undecodable: Vec<(TrackDesc, String)>,
}

pub fn plan_tracks(
    backend: &Arc<dyn Backend>,
    decoders: &dyn AudioDecoderProvider,
    info: &ContainerInfo,
    preference: OutputPreference,
    sound: &PlatformOutput,
) -> Option<AudioPlanning> {
    let best = info.best(StreamKind::Audio)?;
    let tracks = info.audio_track_descs();
    let offered = offered_audio(backend);
    let pcm_channels = offered
        .iter()
        .filter(|o| {
            o.codec.name() == super::platform_pcm::PLATFORM_PCM_CODEC && o.unverified.is_none()
        })
        .map(|o| u32::from(o.max_channels))
        .find(|c| *c != 0)
        .unwrap_or(u32::from(OUTPUT_CHANNELS));
    let mut sink = SinkCaps::pcm(pcm_channels.min(u32::from(OUTPUT_CHANNELS)));
    let route = platform_route_to(PLATFORM_ROUTE, &offered, sound);
    sink.accept_route_with(&route, preference);
    let native = |t: &TrackDesc| {
        info.streams_of(StreamKind::Audio)
            .find(|s| s.index as u32 == t.index)
            .is_some_and(|s| decoders.supports(s).is_ok())
    };
    let none = |_: &TrackDesc| false;
    let table = Decoders {
        native: &native,
        other: &none,
    };
    let candidates = plan_audio(&tracks, &sink, &table, preference, best.language.as_deref());
    let undecodable = tracks
        .iter()
        .filter(|t| !candidates.iter().any(|c| c.track == t.index))
        .flat_map(|t| {
            route_refusals(t, &sink, &table)
                .into_iter()
                .map(|(route, reason)| {
                    let what = match route {
                        tv_core::media_policy::audio_policy::Route::Passthrough => "passthrough",
                        _ => "decode",
                    };
                    (
                        t.clone(),
                        format!("{} {what}: {reason}", crate::audio_plan::track_label(t)),
                    )
                })
        })
        .collect();
    Some(AudioPlanning {
        tracks,
        sink,
        route,
        candidates,
        undecodable,
    })
}

pub fn video_codec_or_refusal(
    backend: &Arc<dyn Backend>,
    video: Option<&StreamInfo>,
    has_audio: bool,
) -> Result<Option<Codec>, String> {
    match video {
        Some(v) => {
            let codec = hw_codec(&v.codec);
            if !backend.capabilities().can_present(Media::Video, &codec) {
                return Err(format!(
                    "This TV cannot decode {} video itself, and the app does not decode video on this TV",
                    crate::playback_info::video_codec_name(&v.codec)
                ));
            }
            Ok(Some(codec))
        }
        None if has_audio => Ok(None),
        None => Err("This file has no video or audio the app can play".into()),
    }
}

fn option(stage: &str, name: String, state: OptionState, reason: String) -> PlanOption {
    PlanOption {
        stage: stage.into(),
        name,
        state,
        reason,
    }
}

fn unread_sound_option(sound: &PlatformOutput) -> Option<PlanOption> {
    match sound {
        hwmedia::sink::Reading::Unread(why) => Some(option(
            "audio passthrough",
            "TV sound output".into(),
            OptionState::Refused,
            format!(
                "the TV does not let the app read its sound output ({why}), so audio is always decoded by the app"
            ),
        )),
        hwmedia::sink::Reading::Read(_) => None,
    }
}

pub fn options_for(
    backend: &Arc<dyn Backend>,
    decoders: &dyn AudioDecoderProvider,
    info: &ContainerInfo,
    preference: OutputPreference,
    sound: &PlatformOutput,
) -> Vec<PlanOption> {
    let mut out = Vec::new();
    let video = info.best(StreamKind::Video);
    let has_audio = info.best(StreamKind::Audio).is_some();
    match (video_codec_or_refusal(backend, video, has_audio), video) {
        (Ok(Some(_)), Some(v)) => {
            out.push(option(
                "decoder",
                format!(
                    "{} on the TV's hardware decoder",
                    crate::playback_info::video_codec_name(&v.codec)
                ),
                OptionState::Chosen,
                format!("{}x{}, the TV times the picture", v.width, v.height),
            ));
            if let Some(row) = super::seam::dolby_vision_option(backend, v) {
                out.push(row);
            }
        }
        (Err(why), _) => out.push(option("decoder", "video".into(), OptionState::Refused, why)),
        _ => {}
    }
    let Some(planning) = plan_tracks(backend, decoders, info, preference, sound) else {
        return out;
    };
    out.extend(unread_sound_option(sound));
    for (i, c) in planning.candidates.iter().enumerate() {
        let atmos = planning
            .tracks
            .iter()
            .any(|t| t.index == c.track && t.object_audio);
        let (state, reason) = if i == 0 {
            (
                OptionState::Chosen,
                match c.route {
                    tv_core::media_policy::audio_policy::Route::Passthrough => {
                        format!(
                            "via {}{}",
                            planning.route.name,
                            if atmos { ", flagged as Atmos" } else { "" }
                        )
                    }
                    _ => format!(
                        "decoded by the app to {} channels",
                        planning.sink.output_channels(c.channels)
                    ),
                },
            )
        } else {
            (OptionState::Alternative, RANKED_BELOW.to_string())
        };
        let name = if atmos {
            format!("{} Atmos", audio_route_name(c))
        } else {
            audio_route_name(c)
        };
        out.push(option("audio route", name, state, reason));
    }
    if planning.candidates.is_empty() {
        out.push(option(
            "audio route",
            "audio".into(),
            OptionState::Refused,
            "no track can be passed through or decoded".into(),
        ));
    }
    let mut seen: Vec<AudioCodec> = Vec::new();
    for t in &planning.tracks {
        let Some(bitstream) = t.codec.bitstream() else {
            continue;
        };
        if seen.contains(&t.codec) {
            continue;
        }
        seen.push(t.codec);
        let reason = match planning.route.core_verdict(bitstream).map(|v| &v.support) {
            Some(Support::Yes) => continue,
            Some(Support::No(why) | Support::Unknown(why)) => why.clone(),
            None => "the route has no verdict for this format".into(),
        };
        out.push(option(
            "audio passthrough",
            format!(
                "{} passthrough via {}",
                t.codec.display(),
                planning.route.name
            ),
            OptionState::Refused,
            reason,
        ));
    }
    for (_, row) in &planning.undecodable {
        let (name, reason) = row.split_once(": ").unwrap_or((row.as_str(), ""));
        out.push(option(
            "audio route",
            name.to_string(),
            OptionState::Refused,
            reason.to_string(),
        ));
    }
    out
}

pub fn presented_planner(
    backend: Arc<dyn Backend>,
    demuxer: Arc<dyn DemuxerProvider>,
    decoders: Arc<dyn AudioDecoderProvider>,
    sound: super::sound_output::SoundSource,
) -> Planner {
    Arc::new(move |request: &PlanRequest| {
        let opened = demuxer
            .open(&request.url)
            .map_err(|e| format!("This file cannot be read, the app cannot open it ({e})"))?;
        Ok(options_for(
            &backend,
            decoders.as_ref(),
            opened.info(),
            request.preference,
            &sound(),
        ))
    })
}

#[cfg(test)]
mod unread_sound_tests {
    use super::*;

    #[test]
    fn an_unreadable_sound_output_is_a_refused_row_with_the_reason() {
        let row = unread_sound_option(&hwmedia::sink::Reading::Unread(
            "luna-send: Permission denied (os error 13)".into(),
        ))
        .expect("row");
        assert_eq!(row.state, OptionState::Refused);
        assert!(row.reason.contains("Permission denied"), "{}", row.reason);
        assert!(row.reason.contains("always decoded"));
    }
}
