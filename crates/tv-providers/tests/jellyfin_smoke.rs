use tv_core::media::MediaId;
use tv_core::playback::*;
use tv_core::provider::*;
use tv_providers::jellyfin::Jellyfin;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

#[test]
fn a_play_session_on_a_real_server_saves_the_position_and_marks_a_finished_episode_played() {
    let (Some(url), Some(user), Some(pw)) = (
        env("TVBENCH_JELLYFIN_URL"),
        env("TVBENCH_JELLYFIN_USER"),
        env("TVBENCH_JELLYFIN_PASSWORD"),
    ) else {
        return;
    };
    let j = Jellyfin::new("jf", "Jellyfin test", &url, "tvbench-test-smoke");
    j.login(&user, &pw).expect("login");
    let ctx = Ctx::default();
    let shows = pollster::block_on(Provider::browse(&j).unwrap().row_items(
        &ctx,
        "shows",
        PageRequest::first(50),
    ))
    .unwrap();
    let show = shows.items.first().expect("a show").id.clone();
    let seasons = pollster::block_on(Provider::details(&j).unwrap().details(&ctx, &show))
        .unwrap()
        .children;
    let season = seasons.first().expect("a season").id.clone();
    let eps = pollster::block_on(Provider::details(&j).unwrap().details(&ctx, &season))
        .unwrap()
        .children;
    let episode: MediaId = eps.first().expect("an episode").id.clone();

    let progress = Provider::progress(&j).unwrap();
    pollster::block_on(progress.set_watched(&ctx, &episode, false)).unwrap();
    pollster::block_on(progress.report(
        &ctx,
        &episode,
        ProgressReport {
            position_secs: 8,
            finished: false,
        },
    ))
    .unwrap();
    let item = |id: &MediaId| {
        pollster::block_on(Provider::details(&j).unwrap().details(&ctx, id))
            .unwrap()
            .item
    };
    let mid = item(&episode);
    assert_eq!(mid.resume_secs, Some(8));
    assert!(!mid.watched);

    pollster::block_on(progress.report(
        &ctx,
        &episode,
        ProgressReport {
            position_secs: 8,
            finished: true,
        },
    ))
    .unwrap();
    let done = item(&episode);
    assert!(done.watched, "a finished report must mark the item played");
    assert_eq!(done.resume_secs, None);
}
