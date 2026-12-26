use std::sync::Arc;

use lumina_video_core::audio_policy::OutputPreference;
use tv_core::media::MediaId;

use crate::data::Data;
use crate::jobs::Job;
use crate::panel::PanelRow;

use lumina_video_core::playback_plan::{OptionState, PlanOption};

#[derive(Clone, Debug, PartialEq)]
pub struct PlanRequest {
    pub url: String,
    pub start_secs: u32,
    pub preference: OutputPreference,
    pub speaker_limit: Option<u32>,
}

pub type Planner = Arc<dyn Fn(&PlanRequest) -> Result<Vec<PlanOption>, String> + Send + Sync>;

pub fn planner_for(
    layer: Option<lumina_video_core::player_builder::PresentedLayer>,
    bitstream: Option<lumina_video_core::audio_passthrough::BitstreamOutput>,
) -> Planner {
    Arc::new(move |request: &PlanRequest| {
        let mut builder = lumina_video_core::player_builder::PlayerBuilder::new(&request.url)
            .start_at(request.start_secs)
            .audio_preference(request.preference)
            .audio_history(crate::config::audio_buffer_history_file(
                &crate::config::config_dir(),
            ));
        if let Some(output) = bitstream.clone() {
            builder = builder.bitstream_output(output);
        }
        if let Some(limit) = request.speaker_limit {
            builder = builder.sink_max_channels(limit);
        }
        if let Some(layer) = layer.clone() {
            builder = builder.with_presented_layer(layer);
        }
        builder.negotiate().plan()
    })
}

pub fn options_job(
    data: &Data,
    planner: Planner,
    id: MediaId,
    preference: OutputPreference,
    speaker_limit: Option<u32>,
) -> Job<Result<Vec<PlanOption>, String>> {
    let data = data.clone();
    Job::spawn(data.timeout, move |ctx| {
        let began = std::time::Instant::now();
        let stream = data
            .first_stream_blocking(&ctx, &id)
            .map_err(|e| format!("The source gave no stream for this item ({e})"))?;
        let request = PlanRequest {
            url: stream.url,
            start_secs: stream.resume_secs,
            preference,
            speaker_limit,
        };
        let result = planner(&request);
        match &result {
            Ok(options) => log::info!(
                "playback options for {id}: {} options in {} ms, chosen: {}",
                options.len(),
                began.elapsed().as_millis(),
                options
                    .iter()
                    .filter(|o| o.state == OptionState::Chosen)
                    .map(|o| format!("{} {}", o.stage, o.name))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            Err(why) => log::warn!("playback options for {id} failed: {why}"),
        }
        result
    })
}

pub(crate) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub fn rows(options: &[PlanOption]) -> Vec<PanelRow> {
    let mut ordered: Vec<&PlanOption> = options.iter().collect();
    ordered.sort_by_key(|o| match o.state {
        OptionState::Chosen => 0,
        OptionState::Alternative => 1,
        OptionState::Refused => 2,
    });
    ordered
        .into_iter()
        .map(|o| PanelRow {
            title: sentence(&o.name),
            detail: if o.reason.is_empty() {
                sentence(&o.stage)
            } else {
                format!("{}. {}", sentence(&o.stage), sentence(&o.reason))
            },
            value: o.state.label().to_string(),
            dim: o.state == OptionState::Refused,
            ..PanelRow::default()
        })
        .collect()
}

pub fn summary(options: &[PlanOption]) -> String {
    let count = |state| options.iter().filter(|o| o.state == state).count();
    format!(
        "{} chosen, {} available, {} not possible on this device",
        count(OptionState::Chosen),
        count(OptionState::Alternative),
        count(OptionState::Refused)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(stage: &str, name: &str, state: OptionState, reason: &str) -> PlanOption {
        PlanOption {
            stage: stage.into(),
            name: name.into(),
            state,
            reason: reason.into(),
            cost: None,
        }
    }

    #[test]
    fn rows_lead_with_what_was_chosen_then_what_else_works_then_what_cannot() {
        let options = vec![
            option(
                "audio passthrough",
                "DTS via hdmi",
                OptionState::Refused,
                "the sink does not list DTS",
            ),
            option(
                "audio route",
                "DTS, 6 channels, decode",
                OptionState::Alternative,
                "ranked below",
            ),
            option(
                "decoder",
                "v4l2 hevc",
                OptionState::Chosen,
                "hardware decoder",
            ),
        ];
        let got = rows(&options);
        assert_eq!(
            got.iter().map(|r| r.value.as_str()).collect::<Vec<_>>(),
            vec!["Chosen", "Available", "Not possible"]
        );
        assert_eq!(got[0].title, "V4l2 hevc");
        assert_eq!(got[0].detail, "Decoder. Hardware decoder");
        assert!(got[2].dim && !got[0].dim);
        assert_eq!(
            summary(&options),
            "1 chosen, 1 available, 1 not possible on this device"
        );
        assert!(rows(&[]).is_empty());
    }
}
