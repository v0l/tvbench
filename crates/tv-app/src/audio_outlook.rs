use std::sync::Arc;

use lumina_video_core::audio_outlook::{AudioAbility, TrackFacts};
use lumina_video_core::audio_passthrough::BitstreamOutput;
use lumina_video_core::audio_policy::{AudioCodec, OutputPreference};
use lumina_video_core::media_names::channel_layout;
use lumina_video_core::player_builder::{PresentedLayer, audio_ability};
use tv_core::badges::{AudioChoice, AudioFamily, AudioInfo, CodecBase, MediaInfo, best_track};

use crate::audio_control::AudioControl;

pub type AbilityReader = Arc<dyn Fn(Option<u32>) -> Result<AudioAbility, String> + Send + Sync>;

pub fn reader_for(
    layer: Option<PresentedLayer>,
    bitstream: Option<BitstreamOutput>,
) -> AbilityReader {
    Arc::new(move |speaker_limit| audio_ability(layer.as_ref(), speaker_limit, bitstream.as_ref()))
}

pub fn no_reader() -> AbilityReader {
    Arc::new(|_| Err("no player is set up".into()))
}

pub fn facts_of(info: &AudioInfo) -> TrackFacts {
    TrackFacts {
        codec: info.codec.clone().unwrap_or_default(),
        profile: info.profile.clone(),
        channels: info.channel_count().unwrap_or_default(),
        sample_rate: None,
        language: info.language.clone(),
        default: info.default,
        object_audio: info
            .choice()
            .is_some_and(|c| c.family == AudioFamily::DolbyAtmos),
    }
}

pub fn info_of(facts: &TrackFacts) -> AudioInfo {
    AudioInfo {
        codec: Some(facts.codec.clone()),
        profile: facts.profile.clone(),
        channels: Some(facts.channels).filter(|c| *c > 0),
        language: facts.language.clone(),
        default: facts.default,
        ..AudioInfo::default()
    }
}

pub fn note(
    ability: &AudioAbility,
    audio: &[AudioInfo],
    preference: OutputPreference,
) -> Option<String> {
    let (_, best) = best_track(audio)?;
    let facts: Vec<TrackFacts> = audio.iter().map(facts_of).collect();
    let outlook = match ability.outlook(&facts, preference) {
        Ok(outlook) => outlook,
        Err(why) => return Some(format!("No sound here, {why}")),
    };
    let track = audio.get(outlook.track)?;
    let choice = track.choice();
    let core_only = outlook.out.passthrough
        && choice.is_some_and(|c| c.base == CodecBase::Dts && c.family != AudioFamily::Dts)
        && outlook.out.codec == AudioCodec::Dts.display();
    let name = choice
        .as_ref()
        .filter(|_| !core_only)
        .map_or_else(|| outlook.out.codec.clone(), AudioChoice::text);
    let source = track.channel_count();
    let lesser = !outlook.out.passthrough
        && (choice.is_some_and(|c| c.is_spatial())
            || source.is_some_and(|c| c > outlook.out.channels));
    let plays = if outlook.out.passthrough {
        format!("Plays {name} passthrough")
    } else if lesser {
        let out = match source {
            Some(_) => channel_layout(outlook.out.channels),
            None => "PCM".to_string(),
        };
        format!("Plays {name} decoded to {out}")
    } else {
        format!("Plays {name}")
    };
    if core_only || choice != Some(best) {
        Some(format!("{plays}, {} not used here", best.text()))
    } else {
        lesser.then_some(plays)
    }
}

#[derive(Default)]
pub struct Note {
    seen: Option<(u64, OutputPreference, MediaInfo)>,
    text: Option<String>,
}

impl Note {
    pub fn text(&mut self, audio: &AudioControl, media: &MediaInfo) -> Option<&str> {
        let fresh = self
            .seen
            .as_ref()
            .is_some_and(|(revision, preference, of)| {
                *revision == audio.revision() && *preference == audio.preference && of == media
            });
        if !fresh {
            self.seen = Some((audio.revision(), audio.preference, media.clone()));
            self.text = audio
                .ability()
                .and_then(|a| note(a, &media.audio, audio.preference));
            log::info!(
                "audio note: {}",
                self.text
                    .as_deref()
                    .unwrap_or("none needed or not read yet")
            );
        }
        self.text.as_deref()
    }
}
