use hwmedia::{Capabilities, Codec, Media};

use crate::demux::hw_codec;
use crate::playback_info::audio_codec_name;
use crate::soft_audio::SoftCodec;

#[derive(Clone, Debug, PartialEq)]
pub enum AudioRoute {
    Presented(Codec),
    Soft(SoftCodec),
}

pub fn audio_route(
    caps: &Capabilities,
    codec: &str,
    app_decoding: bool,
) -> Result<AudioRoute, String> {
    let hw = hw_codec(codec);
    if caps.can_present(Media::Audio, &hw) {
        return Ok(AudioRoute::Presented(hw));
    }
    let name = audio_codec_name(codec);
    match SoftCodec::from_name(codec) {
        Some(soft) if app_decoding => Ok(AudioRoute::Soft(soft)),
        Some(_) => Err(format!(
            "This TV cannot play {name} audio itself and the app has no audio output here"
        )),
        None => Err(format!(
            "No decoder for {name} audio on this TV, pick another audio track"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwmedia::{
        ClockOwner, CodecCaps, Direction, Implementation, OutputModes, PresentCaps,
        PresentTargetKind,
    };

    fn caps_with(presented: &[Codec]) -> Capabilities {
        let mut caps = Capabilities::empty("table");
        for c in presented {
            let mut e = CodecCaps::new(Media::Audio, Direction::Decode, c.clone(), Implementation::Hardware);
            e.output = OutputModes::present_only(PresentCaps {
                targets: vec![PresentTargetKind::Default],
                clocks: vec![ClockOwner::Platform],
            });
            caps.entries.push(e);
        }
        caps
    }

    #[test]
    fn every_codec_against_a_table_that_only_presents_opus() {
        let caps = caps_with(&[Codec::Opus]);
        for (codec, app, want) in [
            ("opus", true, Ok(AudioRoute::Presented(Codec::Opus))),
            ("opus", false, Ok(AudioRoute::Presented(Codec::Opus))),
            ("aac", true, Ok(AudioRoute::Soft(SoftCodec::Aac))),
            ("ac3", true, Ok(AudioRoute::Soft(SoftCodec::Ac3))),
            ("eac3", true, Ok(AudioRoute::Soft(SoftCodec::Eac3))),
            ("mp2", true, Ok(AudioRoute::Soft(SoftCodec::Mp2))),
            ("mp3", true, Ok(AudioRoute::Soft(SoftCodec::Mp3))),
        ] {
            assert_eq!(audio_route(&caps, codec, app), want, "{codec} {app}");
        }
        for codec in ["aac", "ac3", "eac3", "mp2", "mp3"] {
            let err = audio_route(&caps, codec, false).unwrap_err();
            assert!(err.contains(&codec.to_uppercase()), "{err}");
        }
        for codec in ["dts", "truehd", "flac", "vorbis"] {
            let err = audio_route(&caps, codec, true).unwrap_err();
            assert!(err.contains(&codec.to_uppercase()), "{err}");
            assert!(err.contains("No decoder"), "{err}");
        }
    }

    #[test]
    fn a_codec_the_tv_presents_stays_on_the_tv() {
        let caps = caps_with(&[Codec::Opus, Codec::Aac]);
        assert_eq!(
            audio_route(&caps, "aac", true),
            Ok(AudioRoute::Presented(Codec::Aac))
        );
        assert_eq!(
            audio_route(&caps, "ac3", true),
            Ok(AudioRoute::Soft(SoftCodec::Ac3))
        );
    }
}
