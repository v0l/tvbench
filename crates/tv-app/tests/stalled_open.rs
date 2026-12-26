use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use glass_bench_core::focus::Key;
use tv_app::app::App;
use tv_app::data::{Data, base_registry};
use tv_app::wake::{Wake, next_wake};
use tv_core::demo::Demo;
use tv_core::media::{MediaId, Stream};
use tv_core::provider::*;
use tv_core::registry::ProviderEntry;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

static HELD: AtomicBool = AtomicBool::new(false);

struct SlowOpen {
    inner: Demo,
    finished: Arc<AtomicBool>,
}

#[async_trait]
impl Provider for SlowOpen {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn display_name(&self) -> &str {
        "Slow"
    }
    fn capabilities(&self) -> Vec<Capability> {
        vec![
            Capability::Browse,
            Capability::Details,
            Capability::Playable,
        ]
    }
    async fn health(&self, _ctx: &Ctx) -> ProviderResult<Health> {
        Ok(Health::Ok)
    }
    fn browse(&self) -> Option<&dyn Browse> {
        Provider::browse(&self.inner)
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        Provider::details(&self.inner)
    }
    fn playable(&self) -> Option<&dyn Playable> {
        Some(self)
    }
}

#[async_trait]
impl Playable for SlowOpen {
    async fn streams(&self, ctx: &Ctx, id: &MediaId) -> ProviderResult<Vec<Stream>> {
        while HELD.load(Ordering::SeqCst) {
            ctx.cancel.check()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        let out = Provider::playable(&self.inner)
            .unwrap()
            .streams(ctx, id)
            .await;
        self.finished.store(true, Ordering::SeqCst);
        out
    }
}

fn slow_app() -> (App, Arc<AtomicBool>) {
    let finished = Arc::new(AtomicBool::new(false));
    let mut r = base_registry();
    r.add_instance(
        ProviderEntry {
            id: "slow".into(),
            kind: "demo".into(),
            enabled: true,
            name: Some("Slow".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(SlowOpen {
            inner: Demo::with_id("slow"),
            finished: finished.clone(),
        }),
    );
    let mut a = App::with_data(Data::new(r));
    a.wait_loaded();
    a.use_fake_player();
    (a, finished)
}

struct Loop {
    rx: std::sync::mpsc::Receiver<()>,
    last_step: Instant,
    last_redraw: Instant,
    asked: Vec<Duration>,
}

impl Loop {
    fn new() -> Loop {
        let (tx, rx): (Sender<()>, _) = channel();
        let tx = Mutex::new(tx);
        tv_app::wake::install(move || {
            let _ = tx.lock().unwrap().send(());
        });
        let now = Instant::now();
        Loop {
            rx,
            last_step: now,
            last_redraw: now,
            asked: Vec::new(),
        }
    }

    fn run(&mut self, app: &mut App, iterations: usize, mut each: impl FnMut(&mut App, usize)) {
        for i in 0..iterations {
            let now = Instant::now();
            let _ = tv_app::wake::take();
            let sources = app.wake_sources(0, false);
            let until = match next_wake(&sources, self.last_redraw, now, app.frame_interval()) {
                Wake::Sleep(until) => until,
                Wake::Redraw => now,
            };
            let wait = until.saturating_duration_since(now);
            self.asked.push(
                match next_wake(&sources, self.last_redraw, now, app.frame_interval()) {
                    Wake::Sleep(until) => until.saturating_duration_since(self.last_redraw),
                    Wake::Redraw => Duration::ZERO,
                },
            );
            let _ = self.rx.recv_timeout(wait);
            let now = Instant::now();
            app.step(now.duration_since(self.last_step).as_secs_f32().min(0.1));
            self.last_step = now;
            self.last_redraw = now;
            each(app, i);
        }
    }

    fn max_asked(&self) -> Duration {
        self.asked.iter().copied().max().unwrap_or_default()
    }
}

fn release_and_show_the_player(a: &mut App, finished: &AtomicBool) {
    let woke = tv_app::wake::notify_count();
    HELD.store(false, Ordering::SeqCst);
    tv_wait::until("the player to appear", || {
        a.step(1.0 / 60.0);
        !a.is_busy()
    });
    assert!(finished.load(Ordering::SeqCst), "the open never finished");
    assert!(
        tv_app::wake::notify_count() > woke,
        "the finished open did not wake the loop"
    );
    assert!(a.playback_phase().is_some());
}

fn select_play(a: &mut App) {
    a.open_details(&MediaId::new("slow", "movie-1"));
    a.settle(0.6);
    HELD.store(true, Ordering::SeqCst);
    a.press(Key::Select);
}

#[test]
fn the_loop_keeps_turning_and_keys_answer_while_an_open_is_stalled() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, finished) = slow_app();
    let frame = a.frame_interval();
    let mut lp = Loop::new();
    select_play(&mut a);
    assert!(a.is_busy(), "the open did not start");
    lp.run(&mut a, 90, |app, i| {
        if i % 30 == 29 {
            app.press(Key::Down);
        }
        assert!(app.is_busy(), "the open was not held");
    });
    assert!(lp.max_asked() <= frame, "asked {:?}", lp.max_asked());
    assert!(!finished.load(Ordering::SeqCst));
    release_and_show_the_player(&mut a, &finished);
}

#[test]
fn back_cancels_a_stalled_open() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, finished) = slow_app();
    let mut lp = Loop::new();
    select_play(&mut a);
    assert!(a.is_busy());
    lp.run(&mut a, 10, |_, _| {});
    a.press(Key::Back);
    tv_wait::until("Back to end the open", || {
        a.step(1.0 / 60.0);
        !a.is_busy() && a.playback_phase().is_none()
    });
    assert!(!finished.load(Ordering::SeqCst));
    HELD.store(false, Ordering::SeqCst);
}

#[test]
fn the_loading_state_animates_at_the_refresh_rate_with_no_key_pressed() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, finished) = slow_app();
    let frame = a.frame_interval();
    let mut lp = Loop::new();
    select_play(&mut a);
    lp.run(&mut a, 60, |_, _| {});
    lp.asked.clear();
    lp.run(&mut a, 30, |app, _| {
        assert!(app.is_busy(), "the open was not held")
    });
    assert!(lp.max_asked() <= frame, "asked {:?}", lp.max_asked());
    release_and_show_the_player(&mut a, &finished);
}

fn plain_app() -> App {
    HELD.store(false, Ordering::SeqCst);
    slow_app().0
}

fn notifies_after(a: &mut App, what: impl FnOnce(&mut App)) -> u64 {
    let before = tv_app::wake::notify_count();
    what(a);
    a.step(1.0 / 60.0);
    tv_app::wake::notify_count() - before
}

#[test]
fn player_state_changes_wake_the_loop_outside_player_active() {
    use lumina_video_core::player_api::PlayerEvent;
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = plain_app();
    a.start_playback_for_scene(MediaId::new("slow", "movie-1"));
    let table: Vec<(&str, PlayerEvent)> = vec![
        ("first frame", PlayerEvent::Position(1.0)),
        ("buffering", PlayerEvent::Buffering(40)),
        ("paused", PlayerEvent::Paused(true)),
        ("tracks", PlayerEvent::Tracks(Vec::new())),
        ("error", PlayerEvent::Failed("boom".into())),
    ];
    for (name, ev) in table {
        let n = notifies_after(&mut a, |a| a.fake_event(ev));
        println!("{name}: {n} notifies");
        assert!(n >= 1, "{name} did not wake the loop");
    }
    let mut a = plain_app();
    a.start_playback_for_scene(MediaId::new("slow", "movie-1"));
    let n = notifies_after(&mut a, |a| {
        a.fake_event(PlayerEvent::Ended { finished: true })
    });
    println!("ended: {n} notifies");
    assert!(n >= 1, "ended did not wake the loop");
}

#[test]
fn a_network_status_change_wakes_the_loop() {
    use tv_core::network::{NetworkState, SharedProbe};
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = plain_app();
    let probe = SharedProbe::new(NetworkState::up());
    a.set_network_probe(Box::new(probe.clone()));
    a.settle(0.2);
    let mut down = NetworkState::up();
    down.ifaces[0].carrier = false;
    down.ifaces[0].up = false;
    down.addresses.clear();
    down.default_via.clear();
    probe.set(down);
    let n = notifies_after(&mut a, |a| a.settle(1.5));
    println!("network change: {n} notifies");
    assert!(n >= 1);
}

#[test]
fn select_to_playback_and_back_wakes_on_each_change() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (mut a, finished) = slow_app();
    let frame = a.frame_interval();
    let mut lp = Loop::new();
    select_play(&mut a);
    assert!(a.is_busy());
    lp.run(&mut a, 36, |app, _| {
        assert!(app.is_busy(), "the open was not held")
    });
    assert!(lp.max_asked() <= frame, "asked {:?}", lp.max_asked());
    release_and_show_the_player(&mut a, &finished);
    a.press(Key::Back);
    tv_wait::until("Back to leave the player", || {
        a.step(1.0 / 60.0);
        a.playback_phase().is_none()
    });
}
