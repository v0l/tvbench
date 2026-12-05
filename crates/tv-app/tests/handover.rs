use std::time::{Duration, Instant};

use tv_app::data::{Data, base_registry};
use tv_app::playback::Playback;
use tv_app::player::PlayerEvent;
use tv_core::media::MediaId;
use tv_core::registry::{Config, CredentialStore, MemoryCredentials};

fn env(n: &str) -> Option<String> {
    std::env::var(n).ok().filter(|v| !v.is_empty())
}

fn user_data(url: &str, token: &str, user_id: &str, id: &str) -> (bool, u64, u64) {
    let auth = format!("MediaBrowser Token=\"{token}\"");
    let mut res = ureq::get(&format!("{url}/Users/{user_id}/Items/{id}"))
        .header("Authorization", &auth)
        .call()
        .unwrap();
    let v: serde_json::Value = res.body_mut().read_json().unwrap();
    let u = &v["UserData"];
    (
        u["Played"].as_bool().unwrap_or(false),
        u["PlayCount"].as_u64().unwrap_or(0),
        u["PlaybackPositionTicks"].as_u64().unwrap_or(0),
    )
}

fn until_started(pb: &mut Playback, d: &Data) {
    let t = Instant::now();
    while (pb.is_resolving() || pb.extras_pending()) && t.elapsed() < Duration::from_secs(20) {
        pb.tick(d);
        std::thread::sleep(Duration::from_millis(10));
    }
    pb.tick(d);
}

#[test]
fn an_episode_that_hands_over_to_the_next_is_played_on_the_real_server() {
    let (Some(url), Some(user), Some(pw)) = (
        env("TVBENCH_JELLYFIN_URL"),
        env("TVBENCH_JELLYFIN_USER"),
        env("TVBENCH_JELLYFIN_PASSWORD"),
    ) else {
        return;
    };
    let j =
        tv_providers::jellyfin::Jellyfin::new("jf", "Jellyfin test", &url, "tvbench-test-played");
    let s = j.login(&user, &pw).unwrap();
    let creds = MemoryCredentials::default();
    creds
        .set("jf", &format!("{}:{}", s.user_id, s.token))
        .unwrap();
    let mut r = base_registry();
    let cfg = Config::parse(&format!(
        "[[provider]]\nid='jf'\ntype='jellyfin'\nname='Jellyfin test'\nurl='{url}'\ncredentials='jf'\n"
    ))
    .unwrap();
    assert!(r.build(&cfg, &creds).is_empty());
    let d = Data::new(r);

    let eps = {
        let auth = format!("MediaBrowser Token=\"{}\"", s.token);
        let mut res = ureq::get(&format!(
            "{url}/Items?Recursive=true&IncludeItemTypes=Episode&SortBy=SortName"
        ))
        .header("Authorization", &auth)
        .call()
        .unwrap();
        let v: serde_json::Value = res.body_mut().read_json().unwrap();
        v["Items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["Id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(eps.len(), 2);
    let auth = format!("MediaBrowser Token=\"{}\"", s.token);
    for id in &eps {
        let _ = ureq::delete(&format!("{url}/Users/{}/PlayedItems/{id}", s.user_id))
            .header("Authorization", &auth)
            .call();
    }
    let before = user_data(&url, &s.token, &s.user_id, &eps[0]);
    assert_eq!(before.0, false);

    let mut pb = Playback::with_fake();
    pb.play(&d, &MediaId::new("jf", &eps[0]));
    until_started(&mut pb, &d);
    let duration = pb.session.as_ref().unwrap().duration;
    assert!(duration > 30.0, "episode duration {duration}");
    let t0 = Instant::now();
    pb.push_event(PlayerEvent::Position(duration - 12.0));
    pb.tick_at(&d, t0);
    assert!(
        pb.session.as_ref().unwrap().countdown.is_some(),
        "the next episode countdown should start in the last seconds"
    );
    assert!(pb.play_next(&d));
    until_started(&mut pb, &d);
    d.reporter.flush();
    let first = user_data(&url, &s.token, &s.user_id, &eps[0]);
    assert!(first.0, "episode 1 Played is {} after handover", first.0);
    assert!(first.1 >= 1, "PlayCount {}", first.1);
    assert_eq!(first.2, 0, "episode 1 kept a resume position");
    pb.stop(&d);
    d.reporter.flush();
}
