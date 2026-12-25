use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::share_cli::Terminal;
use tv_app::view_settings::Pref;
use tv_app::view_share::{NO, TITLE, YES};
use tv_core::registry::{Config, ProviderEntry};
use tv_core::sources::Book;

const CANARY: &str = "canary-s3cret-share";

fn desk_with_a_server(dir: &std::path::Path) -> Book {
    let creds = tv_core::store::credentials_at(dir);
    creds.set("home", CANARY).unwrap();
    let mut book = Book::on_disk(dir.to_path_buf(), creds);
    book.replace_all(Config {
        providers: vec![ProviderEntry {
            id: "home".into(),
            kind: "jellyfin".into(),
            enabled: true,
            name: Some("Home server".into()),
            url: Some("http://nas:8096".into()),
            path: None,
            credentials: Some("home".into()),
            options: Default::default(),
        }],
    })
    .unwrap();
    book
}

fn tv(dir: &std::path::Path) -> (App, SocketAddr) {
    let mut a = App::new();
    a.wait_loaded();
    a.use_sources_in(dir.to_path_buf());
    a.open_share(tv_app::view_share::Discovery::Known(Vec::new()));
    tv_wait::until("the share page to listen", || {
        a.step(1.0 / 60.0);
        a.share_address().is_some()
    });
    let port = a.share_address().unwrap().port();
    (a, SocketAddr::from(([127, 0, 0, 1], port)))
}

fn titles(a: &App) -> Vec<String> {
    a.panel_rows().into_iter().map(|r| r.title).collect()
}

fn send_from_the_desk(
    desk: &std::path::Path,
    to: SocketAddr,
) -> std::thread::JoinHandle<Result<String, String>> {
    let desk = desk.to_path_buf();
    std::thread::spawn(move || {
        let said = Arc::new(Mutex::new(Vec::new()));
        let heard = said.clone();
        let terminal = Terminal::new(
            Arc::new(move |line| heard.lock().unwrap().push(line)),
            Arc::new(|_| true),
        );
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let to = to.to_string();
        tv_app::share_cli::run(
            &words(&["share", "pair", &to, "--name", "desk"]),
            &desk,
            terminal.clone(),
        )?;
        tv_app::share_cli::run(
            &words(&["share", "send", &to, "--name", "desk"]),
            &desk,
            terminal,
        )
    })
}

fn answer_when_asked(a: &mut App, about: &str, key_to_row: &[Key]) -> String {
    let mut asked = String::new();
    tv_wait::until(&format!("the TV to ask about {about}"), || {
        a.step(1.0 / 60.0);
        asked = a.panel_question().unwrap_or_default();
        asked.contains(about)
    });
    assert_eq!(titles(a), [YES, NO], "{asked}");
    for key in key_to_row {
        a.press(*key);
    }
    a.press(Key::Select);
    a.step(1.0 / 60.0);
    asked
}

#[test]
fn sources_sent_from_another_device_are_added_after_two_yeses_on_the_tv() {
    let (desk, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    desk_with_a_server(desk.path());
    let (mut a, at) = tv(home.path());
    assert!(
        titles(&a)[0].starts_with("This device is "),
        "{:?}",
        titles(&a)
    );
    let sending = send_from_the_desk(desk.path(), at);

    let pairing = answer_when_asked(&mut a, "Pair with", &[]);
    assert!(
        pairing.contains("\"desk\"") && pairing.contains("code"),
        "{pairing}"
    );
    let adding = answer_when_asked(&mut a, "Add 1 new source", &[]);
    assert_eq!(adding, "Add 1 new source?");

    assert_eq!(
        sending.join().unwrap().as_deref(),
        Ok("The sources were added there\n")
    );
    tv_wait::until("the app to take the new source", || {
        a.step(1.0 / 60.0);
        a.env.data.registry.entries().iter().any(|e| e.id == "home")
    });
    assert_eq!(a.toast_text(), Some("Sources added"));
    let creds = tv_core::store::credentials_at(home.path());
    assert_eq!(creds.get("home").as_deref(), Some(CANARY));
    let shown = titles(&a).join("\n");
    assert!(
        shown.contains("jellyfin") || shown.contains("Added home"),
        "{shown}"
    );
    assert!(!shown.contains(CANARY), "the sign in is never on screen");
    assert!(a.panel_open(), "the page stays open for more");
}

#[test]
fn a_no_on_the_tv_adds_nothing_and_back_answers_no() {
    for refuse_with_back in [false, true] {
        let (desk, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        desk_with_a_server(desk.path());
        let (mut a, at) = tv(home.path());
        let sending = send_from_the_desk(desk.path(), at);
        answer_when_asked(&mut a, "Pair with", &[]);
        let mut asked = String::new();
        tv_wait::until("the TV to ask about the sources", || {
            a.step(1.0 / 60.0);
            asked = a.panel_question().unwrap_or_default();
            asked.starts_with("Add ")
        });
        if refuse_with_back {
            a.press(Key::Back);
            assert!(
                a.panel_open(),
                "Back answers the question, it does not leave"
            );
        } else {
            a.press(Key::Down);
            a.press(Key::Select);
        }
        assert!(sending.join().unwrap().is_err(), "back: {refuse_with_back}");
        a.settle(0.2);
        assert!(a.env.data.registry.entries().iter().all(|e| e.id != "home"));
        assert_eq!(
            tv_core::store::credentials_at(home.path()).get("home"),
            None
        );
        assert_eq!(a.panel_question(), None);
    }
}

#[test]
fn choosing_another_device_on_the_page_pairs_with_it_and_sends_the_sources() {
    use tv_app::view_share::Discovery;
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    desk_with_a_server(from.path());
    let (mut receiver, at) = tv(to.path());
    let mut found = receiver.share_found_as().unwrap();
    found.name = "Bedroom TV".into();
    found.addrs = vec![at];

    let mut sender = App::new();
    sender.wait_loaded();
    sender.use_sources_in(from.path().to_path_buf());
    sender.open_share(Discovery::Known(vec![found]));
    tv_wait::until("the other device to be listed", || {
        sender.step(1.0 / 60.0);
        titles(&sender).iter().any(|t| t.ends_with("to Bedroom TV"))
    });
    let row = titles(&sender)
        .iter()
        .position(|t| t.ends_with("to Bedroom TV"))
        .unwrap();
    for _ in 0..row {
        sender.press(Key::Down);
    }
    sender.press(Key::Select);

    let mut codes = Vec::new();
    tv_wait::until("both devices to show the pairing code before another frame", || {
        codes = [&sender, &receiver]
            .iter()
            .filter_map(|a| a.panel_question())
            .filter(|q| q.starts_with("Pair with"))
            .filter_map(|q| q.rsplit(' ').next().map(String::from))
            .collect();
        codes.len() == 2
    });
    assert_eq!(codes[0], codes[1], "both show the same code to compare");
    for app in [&mut sender, &mut receiver] {
        assert_eq!(
            app.panel_rows()[app.panel_selected()].title,
            YES,
            "a question opens on its first answer wherever the highlight was"
        );
        app.press(Key::Select);
        assert!(
            app.panel_question().is_some(),
            "a press before the question's first frame answers nothing"
        );
        app.step(1.0 / 60.0);
        app.press(Key::Select);
    }
    tv_wait::until("the receiver to ask about the sources", || {
        sender.step(1.0 / 60.0);
        receiver.step(1.0 / 60.0);
        receiver.panel_question().as_deref() == Some("Add 1 new source?")
    });
    receiver.step(1.0 / 60.0);
    receiver.press(Key::Select);
    tv_wait::until("the sender to say it arrived", || {
        sender.step(1.0 / 60.0);
        receiver.step(1.0 / 60.0);
        titles(&sender)
            .iter()
            .any(|t| t == "The sources were added on Bedroom TV")
    });
    assert!(
        receiver
            .env
            .data
            .registry
            .entries()
            .iter()
            .any(|e| e.id == "home")
    );
    let on_screen = [titles(&sender), titles(&receiver)].concat().join("\n");
    assert!(!on_screen.contains(CANARY));
}

#[test]
fn the_settings_row_opens_the_share_page_and_closing_it_stops_listening() {
    let home = tempfile::tempdir().unwrap();
    let mut a = App::new();
    a.wait_loaded();
    a.use_sources_in(home.path().to_path_buf());
    a.open_tab(tv_app::nav::Destination::Settings.index());
    a.go_to_settings_row(Pref::ShareSources);
    a.press(Key::Select);
    assert!(a.panel_open());
    tv_wait::until("the share page to listen", || {
        a.step(1.0 / 60.0);
        a.share_address().is_some()
    });
    let port = a.share_address().unwrap().port();
    let mut st =
        tv_app::stage::Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap()))
            .unwrap();
    for (w, h) in [(1920.0, 1080.0), (390.0, 844.0)] {
        st.begin_frame(1.0 / 60.0);
        let p = a.paint(&mut st, w, h);
        let boxes = st.r.measured_text_boxes(&p);
        assert!(boxes.iter().any(|b| b.0 == TITLE), "{w}x{h}");
        for (text, x, _, w_text, _) in boxes.iter().filter(|b| b.3 > 0.0) {
            assert!(
                *x >= 0.0 && x + w_text <= w + 0.5,
                "{text:?} runs off a {w} wide window: x {x}, width {w_text}"
            );
        }
    }
    a.press(Key::Back);
    assert!(!a.panel_open());
    tv_wait::until("the listener to stop", || {
        std::net::TcpStream::connect(("127.0.0.1", port)).is_err()
    });
}
