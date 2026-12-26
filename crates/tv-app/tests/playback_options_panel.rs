use std::sync::Arc;

use glass_bench_core::focus::Key;
use lumina_video_core::playback_plan::{OptionState, PlanOption};
use tv_app::app::App;
use tv_app::nav::Destination;
use tv_app::playback_options::{PlanRequest, Planner};
use tv_app::view_playback_options::{LOADING, RETRY, TITLE};

fn option(stage: &str, name: &str, state: OptionState, reason: &str) -> PlanOption {
    PlanOption {
        stage: stage.into(),
        name: name.into(),
        state,
        reason: reason.into(),
        cost: None,
    }
}

pub fn sample_options() -> Vec<PlanOption> {
    vec![
        option(
            "decoder",
            "HEVC on the TV's hardware decoder",
            OptionState::Chosen,
            "3840x2160, the TV times the picture",
        ),
        option(
            "audio route",
            "Dolby Digital Plus, 6 channels, passthrough",
            OptionState::Chosen,
            "via the TV media pipeline",
        ),
        option(
            "audio route",
            "Dolby Digital Plus, 6 channels, decode and downmix",
            OptionState::Alternative,
            "ranked below the chosen route",
        ),
        option(
            "audio route",
            "Dolby Digital, 6 channels, passthrough",
            OptionState::Alternative,
            "ranked below the chosen route",
        ),
        option(
            "audio passthrough",
            "DTS passthrough via the TV media pipeline",
            OptionState::Refused,
            "the platform pipeline takes only: opus, pcm_s16le, ac3, eac3",
        ),
        option(
            "audio passthrough",
            "TrueHD passthrough via the TV media pipeline",
            OptionState::Refused,
            "the platform pipeline takes only: opus, pcm_s16le, ac3, eac3",
        ),
    ]
}

pub fn planner_of(
    result: Result<Vec<PlanOption>, String>,
    seen: Arc<std::sync::Mutex<Vec<PlanRequest>>>,
) -> Planner {
    Arc::new(move |request: &PlanRequest| {
        seen.lock().unwrap().push(request.clone());
        result.clone()
    })
}

fn details(planner: Planner) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(1.0);
    a.use_planner(planner);
    a.open_tab(Destination::Movies.index());
    a.wait_loaded();
    a.settle(0.5);
    a.press(Key::Down);
    a.settle(0.3);
    a.press(Key::Select);
    a.wait_loaded();
    a.settle(1.0);
    assert_eq!(a.details_open(), 1);
    a
}

fn wait_for_the_plan(a: &mut App) {
    for _ in 0..400 {
        a.step(1.0 / 60.0);
        if !a.panel_busy() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the playback options never finished loading");
}

fn focus_button(a: &mut App, label: &str) {
    let at = a
        .details_buttons()
        .iter()
        .position(|b| b == label)
        .unwrap_or_else(|| panic!("no {label} button in {:?}", a.details_buttons()));
    for _ in 0..at {
        a.press(Key::Right);
        a.settle(0.2);
    }
}

#[test]
fn the_details_button_opens_the_options_the_planner_gave_for_that_item() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut a = details(planner_of(Ok(sample_options()), seen.clone()));
    let buttons = a.details_buttons();
    assert!(buttons.iter().any(|b| b == TITLE), "{buttons:?}");
    assert_eq!(buttons[0], "Play", "Play stays the first button");
    focus_button(&mut a, TITLE);
    a.press(Key::Select);
    assert!(a.panel_open());
    assert_eq!(a.panel_rows()[0].title, LOADING);
    wait_for_the_plan(&mut a);
    let rows = a.panel_rows();
    assert_eq!(rows.len(), sample_options().len());
    assert_eq!(
        rows.iter().map(|r| r.value.as_str()).collect::<Vec<_>>(),
        vec![
            "Chosen",
            "Chosen",
            "Available",
            "Available",
            "Not possible",
            "Not possible"
        ]
    );
    assert_eq!(rows[1].title, "Dolby Digital Plus, 6 channels, passthrough");
    assert_eq!(rows[1].detail, "Audio route. Via the TV media pipeline");
    assert!(
        rows[4]
            .detail
            .starts_with("Audio passthrough. The platform pipeline takes only")
    );
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 1, "one probe per open");
    assert!(requests[0].url.contains("://"), "{:?}", requests[0]);
    drop(requests);
    a.press(Key::Down);
    a.press(Key::Down);
    assert_eq!(a.panel_selected(), 2);
    a.press(Key::Back);
    a.settle(0.5);
    assert!(!a.panel_open());
    assert_eq!(a.details_open(), 1, "Back returns to the details view");
    assert!(
        a.playing.is_none(),
        "reading the options never starts playback"
    );
}

#[test]
fn a_plan_that_cannot_be_read_says_why_and_select_tries_again() {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let why = "This file cannot be read, the app cannot open it (timed out)";
    let mut a = details(planner_of(Err(why.into()), seen.clone()));
    focus_button(&mut a, TITLE);
    a.press(Key::Select);
    wait_for_the_plan(&mut a);
    let rows = a.panel_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].title.as_str(), rows[0].detail.as_str()),
        (RETRY, why)
    );
    assert!(rows[0].bad);
    a.press(Key::Select);
    wait_for_the_plan(&mut a);
    assert_eq!(
        seen.lock().unwrap().len(),
        2,
        "Select asks the planner again"
    );
    assert!(a.panel_open());
}

#[test]
fn an_item_that_cannot_be_played_has_no_options_button() {
    let mut a = App::new();
    a.wait_loaded();
    let mut item = tv_core::media::MediaItem::new(
        tv_core::media::MediaId::new("demo", "a-folder"),
        tv_core::media::MediaKind::Show,
        "A show with no episodes",
    );
    item.overview = Some("Nothing to play yet.".into());
    a.open_details_item(item);
    a.settle(0.6);
    assert!(
        !a.details_buttons().iter().any(|b| b == TITLE),
        "{:?}",
        a.details_buttons()
    );
}
