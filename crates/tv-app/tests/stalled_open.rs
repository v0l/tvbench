use std::sync::atomic::{AtomicU64, Ordering};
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

static OPEN_MS_NOW: AtomicU64 = AtomicU64::new(3000);

struct SlowOpen {
    inner: Demo,
    finished_at: Arc<Mutex<Option<Instant>>>,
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
        let until = Instant::now() + Duration::from_millis(OPEN_MS_NOW.load(Ordering::SeqCst));
        while Instant::now() < until {
            ctx.cancel.check()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        let out = Provider::playable(&self.inner)
            .unwrap()
            .streams(ctx, id)
            .await;
        *self.finished_at.lock().unwrap() = Some(Instant::now());
        out
    }
}

fn slow_app() -> (App, Arc<Mutex<Option<Instant>>>) {
    let finished_at = Arc::new(Mutex::new(None));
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
            finished_at: finished_at.clone(),
        }),
    );
    let mut a = App::with_data(Data::new(r));
    a.wait_loaded();
    a.use_fake_player();
    (a, finished_at)
}

struct Loop {
    rx: std::sync::mpsc::Receiver<()>,
    last_step: Instant,
    last_redraw: Instant,
    iterations: Vec<Instant>,
    asked: Vec<(Instant, Duration)>,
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
            iterations: Vec::new(),
            asked: Vec::new(),
        }
    }

    fn run_until(&mut self, app: &mut App, end: Instant, mut each: impl FnMut(&mut App, Instant)) {
        while Instant::now() < end {
            let now = Instant::now();
            let _ = tv_app::wake::take();
            let sources = app.wake_sources(0, false);
            let until = match next_wake(&sources, self.last_redraw, now, app.frame_interval()) {
                Wake::Sleep(until) => until,
                Wake::Redraw => now,
            };
            let wait = until.saturating_duration_since(now).min(end - now);
            self.asked.push((
                now,
                match next_wake(&sources, self.last_redraw, now, app.frame_interval()) {
                    Wake::Sleep(until) => until.saturating_duration_since(self.last_redraw),
                    Wake::Redraw => Duration::ZERO,
                },
            ));
            let _ = self.rx.recv_timeout(wait);
            let now = Instant::now();
            app.step(now.duration_since(self.last_step).as_secs_f32().min(0.1));
            self.last_step = now;
            self.last_redraw = now;
            self.iterations.push(now);
            each(app, now);
        }
    }

    fn max_asked(&self, from: Instant, to: Instant) -> Duration {
        self.asked
            .iter()
            .filter(|(t, _)| *t >= from && *t <= to)
            .map(|(_, d)| *d)
            .max()
            .unwrap_or_default()
    }

    fn max_gap(&self, from: Instant, to: Instant) -> Duration {
        self.iterations
            .windows(2)
            .filter(|w| w[0] >= from && w[1] <= to)
            .map(|w| w[1] - w[0])
            .max()
            .unwrap_or_default()
    }

    fn count(&self, from: Instant, to: Instant) -> usize {
        self.iterations
            .iter()
            .filter(|t| **t >= from && **t < to)
            .count()
    }
}

fn select_play(a: &mut App) {
    a.open_details(&MediaId::new("slow", "movie-1"));
    a.settle(0.6);
    a.press(Key::Select);
}

#[test]
fn the_loop_keeps_frame_pace_and_keys_answer_while_an_open_stalls_for_three_seconds() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    OPEN_MS_NOW.store(3000, Ordering::SeqCst);
    let (mut a, _) = slow_app();
    let frame = a.frame_interval();
    let mut lp = Loop::new();
    select_play(&mut a);
    assert!(a.is_busy(), "the open did not start");
    let pressed = Instant::now();
    let mut key_costs = Vec::new();
    let mut next_key = pressed + Duration::from_millis(500);
    lp.run_until(&mut a, pressed + Duration::from_millis(2500), |app, now| {
        if now >= next_key {
            let t = Instant::now();
            app.press(Key::Down);
            key_costs.push(t.elapsed());
            next_key += Duration::from_millis(500);
        }
    });
    let gap = lp.max_gap(pressed, pressed + Duration::from_millis(2500));
    let frames = lp.count(pressed, pressed + Duration::from_millis(2500));
    println!(
        "stalled open: max gap {gap:?}, frame {frame:?}, iterations {frames} in 2.5 s, key costs {key_costs:?}"
    );
    let open = Duration::from_millis(OPEN_MS_NOW.load(Ordering::SeqCst));
    let waited_on_the_open = open / 4;
    let asked = lp.max_asked(pressed, pressed + Duration::from_millis(2500));
    assert!(asked <= frame, "the loop asked to sleep {asked:?}");
    assert!(gap < waited_on_the_open, "the loop stalled for {gap:?}");
    assert!(
        frames as u32 >= 2500 / waited_on_the_open.as_millis() as u32,
        "{frames} frames"
    );
    assert!(!key_costs.is_empty());
    assert!(
        key_costs.iter().all(|c| *c < waited_on_the_open),
        "{key_costs:?}"
    );
}

#[test]
fn back_cancels_a_stalled_open() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    OPEN_MS_NOW.store(3000, Ordering::SeqCst);
    let (mut a, finished_at) = slow_app();
    let mut lp = Loop::new();
    select_play(&mut a);
    assert!(a.is_busy());
    let start = Instant::now();
    lp.run_until(&mut a, start + Duration::from_millis(400), |_, _| {});
    a.press(Key::Back);
    lp.run_until(
        &mut a,
        Instant::now() + Duration::from_millis(300),
        |_, _| {},
    );
    println!(
        "after Back: busy={} phase={:?}",
        a.is_busy(),
        a.playback_phase()
    );
    assert!(!a.is_busy(), "the open kept the app busy after Back");
    assert!(a.playback_phase().is_none(), "{:?}", a.playback_phase());
    assert!(finished_at.lock().unwrap().is_none());
}

#[test]
fn the_loading_state_animates_at_the_refresh_rate_with_no_key_pressed() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    OPEN_MS_NOW.store(3000, Ordering::SeqCst);
    let (mut a, _) = slow_app();
    let frame = a.frame_interval();
    let mut lp = Loop::new();
    select_play(&mut a);
    let pressed = Instant::now();
    lp.run_until(&mut a, pressed + Duration::from_millis(2900), |_, _| {});
    let from = pressed + Duration::from_millis(2300);
    let to = pressed + Duration::from_millis(2900);
    let frames = lp.count(from, to);
    let gap = lp.max_gap(from, to);
    let expected = (0.6 / frame.as_secs_f64()) as usize;
    let asked = lp.max_asked(from, to);
    let blocked = Duration::from_millis(OPEN_MS_NOW.load(Ordering::SeqCst)) / 4;
    println!(
        "no keys, open pending: {frames} frames of {expected} in 600 ms, max gap {gap:?}, longest sleep asked {asked:?}"
    );
    assert!(asked <= frame, "the loop asked to sleep {asked:?}");
    assert!(
        frames as u128 >= 600 / blocked.as_millis(),
        "{frames} frames of {expected}"
    );
    assert!(gap < blocked, "{gap:?}");
}

#[test]
fn the_player_appears_within_a_frame_of_the_open_completing_whenever_it_finishes() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut widest_gap = Duration::ZERO;
    let mut frame = Duration::ZERO;
    for open_ms in [2300u64, 2470, 2640, 2810] {
        OPEN_MS_NOW.store(open_ms, Ordering::SeqCst);
        let (mut a, finished_at) = slow_app();
        frame = a.frame_interval();
        let mut lp = Loop::new();
        select_play(&mut a);
        let pressed = Instant::now();
        let mut seen_started: Option<Instant> = None;
        lp.run_until(
            &mut a,
            pressed + Duration::from_millis(open_ms + 1500),
            |app, now| {
                if seen_started.is_none() && !app.is_busy() {
                    seen_started = Some(now);
                }
            },
        );
        let done = finished_at
            .lock()
            .unwrap()
            .expect("the open never finished");
        let seen = seen_started.expect("the player never appeared");
        let lag = seen.saturating_duration_since(done);
        let iterations_between = lp.count(done, seen);
        let pace = lp.max_gap(pressed, Instant::now());
        println!(
            "open {open_ms} ms: finished at +{:?}, player seen at +{:.0} ms, lag {lag:?}, loop iterations in between {iterations_between}",
            done.duration_since(pressed),
            seen.duration_since(pressed).as_secs_f32() * 1000.0
        );
        widest_gap = widest_gap.max(pace);
        assert!(
            iterations_between <= 1,
            "the player took {iterations_between} loop iterations to show"
        );
        assert!(
            lag <= pace,
            "the player showed {lag:?} after the open finished, the widest gap between loop iterations in the same run was {pace:?}"
        );
        assert!(a.playback_phase().is_some());
    }
    println!("widest loop gap {widest_gap:?}, frame {frame:?}");
}

fn plain_app() -> App {
    OPEN_MS_NOW.store(0, Ordering::SeqCst);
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
fn select_to_playback_and_back_keeps_frame_pace_and_wakes_on_each_change() {
    let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    OPEN_MS_NOW.store(600, Ordering::SeqCst);
    let (mut a, _) = slow_app();
    let frame = a.frame_interval();
    let mut lp = Loop::new();
    select_play(&mut a);
    let pressed = Instant::now();
    assert!(a.is_busy());
    let mut loading_frames = Vec::new();
    let mut started_at = None;
    lp.run_until(&mut a, pressed + Duration::from_millis(1500), |app, now| {
        if app.is_busy() {
            loading_frames.push(now);
        } else if started_at.is_none() {
            started_at = Some(now);
        }
    });
    let started_at = started_at.expect("playback never started");
    assert!(a.playback_phase().is_some());
    let back_at = Instant::now();
    a.press(Key::Back);
    lp.run_until(&mut a, back_at + Duration::from_millis(400), |_, _| {});
    let arrivals: Vec<String> = lp
        .iterations
        .iter()
        .filter(|t| **t >= pressed && **t <= pressed + Duration::from_millis(700))
        .map(|t| format!("{:.0}", t.duration_since(pressed).as_secs_f32() * 1000.0))
        .collect();
    println!("frame arrival ms after Select: {}", arrivals.join(" "));
    println!("player seen at +{:?}", started_at.duration_since(pressed));
    let loading_gap = loading_frames
        .windows(2)
        .map(|w| w[1] - w[0])
        .max()
        .unwrap_or_default();
    let all_gap = lp.max_gap(pressed, back_at + Duration::from_millis(400));
    let asked = lp.max_asked(pressed, started_at);
    let blocked = Duration::from_millis(OPEN_MS_NOW.load(Ordering::SeqCst)) / 4;
    println!(
        "loading max gap {loading_gap:?}, whole journey max gap {all_gap:?}, longest sleep asked {asked:?}, frame {frame:?}"
    );
    assert!(asked <= frame, "the loop asked to sleep {asked:?}");
    assert!(loading_frames.len() as u128 >= 500 / blocked.as_millis());
    assert!(loading_gap < blocked, "{loading_gap:?}");
    assert!(all_gap < blocked, "{all_gap:?}");
    assert!(a.playback_phase().is_none(), "Back did not return");
}
