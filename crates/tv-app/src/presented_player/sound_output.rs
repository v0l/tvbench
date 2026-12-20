use std::sync::Arc;

use hwmedia::webos::device::{ArcState, SoundOutput, SoundReading};
use lumina_video_core::audio_passthrough::{Eld, PlatformOutput};

pub type SoundSource = Arc<dyn Fn() -> PlatformOutput + Send + Sync>;

pub fn platform_output(reading: &SoundReading) -> PlatformOutput {
    let output = match &reading.output {
        Ok(o) => o,
        Err(why) => return PlatformOutput::Unread(why.clone()),
    };
    match output {
        SoundOutput::TvSpeaker => PlatformOutput::Speakers("TV speakers".into()),
        SoundOutput::Bluetooth => PlatformOutput::NoBitstream("Bluetooth".into()),
        SoundOutput::Optical => PlatformOutput::Spdif("optical".into()),
        SoundOutput::Other(name) => PlatformOutput::Unread(format!("sound output {name} is not known")),
        SoundOutput::Arc => match &reading.arc {
            Ok(arc) => hdmi(arc),
            Err(why) => PlatformOutput::Unread(format!("the ARC state was not read: {why}")),
        },
    }
}

fn hdmi(arc: &ArcState) -> PlatformOutput {
    let name = if arc.activation.is_empty() {
        "ARC".to_string()
    } else {
        arc.activation.clone()
    };
    PlatformOutput::Hdmi {
        eld: Eld {
            monitor_name: name.clone(),
            connected: true,
            sads: arc.sads.concat(),
            speakers: 0,
            audio_sync_delay_ms: 0,
        },
        name,
        object_audio: arc.object_audio,
    }
}

pub fn tv_sound() -> SoundSource {
    Arc::new(|| {
        let started = std::time::Instant::now();
        let reading = hwmedia::webos::device::read_sound();
        let output = platform_output(&reading);
        log::info!(
            "presented: sound output read in {} ms: {}",
            started.elapsed().as_millis(),
            output.label()
        );
        output
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_video_core::audio_passthrough::{
        PlatformAudio, SinkFormat, Support, platform_route_to,
    };

    fn c4() -> SoundReading {
        SoundReading {
            output: Ok(SoundOutput::Arc),
            arc: Ok(ArcState {
                activation: "eARC".into(),
                sads: vec![[0x15, 0x07, 0x50], [0x57, 0x06, 0x03], [0x3d, 0x1e, 0xc0]],
                object_audio: Some(true),
            }),
        }
    }

    fn c4_pipeline() -> Vec<PlatformAudio> {
        ["pcm_s16le", "ac3", "eac3", "dts"]
            .iter()
            .map(|c| PlatformAudio {
                codec: c.to_string(),
                max_channels: 6,
                sample_rates: vec![48_000],
                unverified: None,
                object_audio: (*c == "eac3").then_some(true),
            })
            .collect()
    }

    #[test]
    fn the_c4_receiver_takes_dd_ddp_atmos_and_dts_from_the_pipeline() {
        let route = platform_route_to("tv", &c4_pipeline(), &platform_output(&c4()));
        assert_eq!(
            route.accepted(),
            vec![
                SinkFormat::DolbyDigital,
                SinkFormat::DolbyDigitalPlus,
                SinkFormat::DolbyAtmosDdPlus,
                SinkFormat::Dts
            ]
        );
    }

    #[test]
    fn speakers_and_an_unread_output_pass_nothing_for_sure() {
        let speakers = SoundReading {
            output: Ok(SoundOutput::TvSpeaker),
            arc: Err("not asked".into()),
        };
        let route = platform_route_to("tv", &c4_pipeline(), &platform_output(&speakers));
        assert!(route.accepted().is_empty());
        let unread = SoundReading {
            output: Err("no luna-send".into()),
            arc: Err("no luna-send".into()),
        };
        let route = platform_route_to("tv", &c4_pipeline(), &platform_output(&unread));
        assert!(route.accepted().is_empty());
        assert!(matches!(
            route.verdict(SinkFormat::DolbyDigital).map(|v| &v.support),
            Some(Support::Unknown(_))
        ));
    }
}
