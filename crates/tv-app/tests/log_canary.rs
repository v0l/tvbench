use std::time::{Duration, Instant};

use tv_app::app::App;
use tv_app::app_log::{self, FileSink, RollingFile, TeeLogger};
use tv_core::focus::Key;

const CANARIES: [&str; 5] = ["CANARYXUSER", "CANARYXPASS", "CANARYJFTOKEN", "CANARYTMDBKEY", "CANARYPLAYLIST"];

fn config_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tvb-canary-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut list = String::from("#EXTM3U\n");
    for i in 0..3 {
        list.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"c{i}\" tvg-chno=\"{i}\",Canary channel {i}\nhttp://127.0.0.1:9/live/CANARYXUSER/CANARYXPASS/{i}.ts\n"
        ));
    }
    let playlist = d.join("CANARYPLAYLIST").join("channels.m3u");
    std::fs::create_dir_all(playlist.parent().unwrap()).unwrap();
    std::fs::write(&playlist, list).unwrap();
    let toml = format!(
        "[[provider]]\nid = \"tv\"\ntype = \"iptv\"\nname = \"Canary TV\"\nurl = \"{}\"\n\n[[provider]]\nid = \"jf\"\ntype = \"jellyfin\"\nname = \"Canary JF\"\nurl = \"http://127.0.0.1:9\"\ncredentials = \"jf.login\"\n\n[secrets]\n\"jf.login\" = \"user1:CANARYJFTOKEN\"\n\"metadata.tmdb\" = \"CANARYTMDBKEY\"\n",
        playlist.display()
    );
    tv_core::store::import_toml(&d, &toml).unwrap();
    d
}

fn wait(app: &mut App, secs: f32) {
    let until = Instant::now() + Duration::from_secs_f32(secs);
    while Instant::now() < until {
        app.step(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[test]
fn a_full_journey_never_writes_a_secret_to_the_log() {
    let dir = config_dir();
    tv_app::config::override_config_dir_on_this_thread(Some(dir.clone()));
    let path = app_log::log_path(&dir);
    let sink = FileSink::spawn(Box::new(RollingFile::open(&path, app_log::ROTATE_BYTES, 2)), app_log::QUEUE_LINES);
    app_log::install(TeeLogger::file_only("trace", sink)).expect("one logger");
    app_log::log_startup(&dir, &dir.join("cache"));

    let mut app = App::from_config();
    wait(&mut app, 1.0);
    for tab in [
        tv_app::nav::Destination::Home,
        tv_app::nav::Destination::Library,
        tv_app::nav::Destination::Live,
        tv_app::nav::Destination::Settings,
    ] {
        app.open_tab(tab.index());
        wait(&mut app, 0.4);
    }
    app.start_playback_for_scene(tv_core::media::MediaId::new("tv", "c1"));
    wait(&mut app, 0.5);
    app.press(Key::Back);
    app.go_to_settings_row(tv_app::view_settings::Pref::Logs);
    app.press(Key::Select);
    app.press(Key::Down);
    app.press(Key::Down);
    app.press(Key::Select);
    let shown: Vec<String> = app.panel_rows().into_iter().flat_map(|r| [r.title, r.detail]).collect();
    log::warn!("probe https://h/x?api_key=CANARYTMDBKEY and Bearer CANARYJFTOKEN");
    app_log::flush();
    tv_app::config::override_config_dir_on_this_thread(None);

    let text = std::fs::read_to_string(&path).unwrap();
    let lines = text.lines().count();
    println!("journey wrote {lines} lines, {} bytes", text.len());
    for l in text.lines().take(40) {
        println!("{l}");
    }
    assert!(lines > 20, "the journey logged too little: {text}");
    assert!(text.contains("provider tv (iptv) created for file channels.m3u"));
    assert!(text.contains("screen live"));
    assert!(text.contains("probe https://h/x?api_key=* and Bearer *"));
    for c in CANARIES {
        assert!(!text.contains(c), "{c} reached the log:\n{}", text.lines().filter(|l| l.contains(c)).collect::<Vec<_>>().join("\n"));
        assert!(!shown.iter().any(|s| s.contains(c)), "{c} reached the Logs panel");
    }
}
