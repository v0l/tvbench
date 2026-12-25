use std::path::Path;
use std::time::Duration;

use lumina_video_core::android_play::{caps, check, plan};
use lumina_video_core::player_builder::audio_ability;

use crate::play_request::{Action, details_page, parse, print, resolve_source, stored_preference};

pub fn run(args: &[String], dir: &Path) -> Result<String, String> {
    let request = parse(args)?;
    let preference = request.prefer.unwrap_or_else(|| stored_preference(dir));
    let report = match &request.action {
        Action::Caps => caps(preference)?,
        Action::Plan(s) => {
            let source = resolve_source(s)?;
            let (mut report, tracks) = plan(&source.url, preference)?;
            report.json["details_page"] = details_page(
                &audio_ability(None, None)?,
                &tracks,
                source.listed.as_deref(),
                preference,
            );
            report
        }
        Action::Check(s) => check(
            &resolve_source(s)?.url,
            preference,
            request.then_prefer,
            Duration::from_secs_f64(request.seconds),
        )?,
        _ => return Err("on Android play knows caps, plan SOURCE and check SOURCE".into()),
    };
    print(&report, request.json)
}
