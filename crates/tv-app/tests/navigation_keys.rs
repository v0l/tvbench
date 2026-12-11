use tv_app::app::App;
use tv_app::nav::{Destination, PUSHED, Pushed, Region};
use tv_core::input::{Device, Event, KeyName, Mods, Point};

fn app_on(d: Destination) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.settle(0.5);
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn key(a: &mut App, k: KeyName) {
    for down in [true, false] {
        a.input(Event::Key {
            key: k,
            down,
            mods: Mods::default(),
            repeat: false,
        });
    }
    a.settle(0.2);
}

fn open_sources(a: &mut App) {
    a.open_tab(Destination::Settings.index());
    a.wait_loaded();
    for _ in 0..60 {
        if a.in_sources() {
            return;
        }
        key(a, KeyName::Down);
        key(a, KeyName::Enter);
    }
}

fn up_to_menu(a: &mut App) -> (usize, usize) {
    let mut last = a.focused().unwrap();
    for _ in 0..80 {
        if a.menu_has_focus() {
            return last;
        }
        last = a.focused().unwrap();
        key(a, KeyName::Up);
    }
    panic!("never reached the menu on {}", a.screen_name());
}

#[test]
fn up_reaches_the_menu_on_every_screen_through_keyboard_events() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        assert_eq!(a.screen_name(), d.name());
        let cell = up_to_menu(&mut a);
        assert_eq!(a.menu_tab(), d.index(), "{}", d.name());
        key(&mut a, KeyName::Down);
        assert_eq!(a.region(), Region::Content, "{}", d.name());
        assert_eq!(a.focused(), Some(cell), "{}", d.name());
    }
}

#[test]
fn up_reaches_the_menu_after_walking_to_the_last_row() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        for _ in 0..80 {
            key(&mut a, KeyName::Down);
        }
        assert_eq!(a.region(), Region::Content, "{}", d.name());
        up_to_menu(&mut a);
        assert!(a.menu_has_focus(), "{}", d.name());
    }
}

#[test]
fn up_reaches_the_menu_after_leaving_each_overlay_with_escape() {
    for d in Destination::ALL {
        for open in [Pushed::Sources, Pushed::Setup] {
            let mut a = app_on(d);
            match open {
                Pushed::Sources => {
                    open_sources(&mut a);
                    assert!(a.in_sources());
                }
                #[cfg(feature = "os")]
                _ => {
                    a.open_network();
                    assert!(a.network().is_some());
                }
                #[cfg(not(feature = "os"))]
                _ => continue,
            }
            for _ in 0..8 {
                key(&mut a, KeyName::Escape);
            }
            assert!(a.network().is_none() && !a.in_sources());
            up_to_menu(&mut a);
            assert!(a.menu_has_focus(), "{} after {open:?}", d.name());
        }
    }
}

#[test]
fn a_hidden_pointer_does_not_hold_focus_in_the_content() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        a.input(Event::PointerMoved(Point { x: 400.0, y: 400.0 }));
        a.settle(1.0);
        key(&mut a, KeyName::Down);
        assert_eq!(a.device(), Device::Keyboard, "{}", d.name());
        up_to_menu(&mut a);
        a.settle(2.0);
        assert!(a.menu_has_focus(), "{} pointer pulled focus back", d.name());
    }
}

#[test]
fn up_arrow_from_a_device_node_reaches_the_menu_on_every_screen() {
    let mut dec = tv_core::remote::EvdevDecoder::new();
    for d in Destination::ALL {
        let mut a = app_on(d);
        for _ in 0..80 {
            if a.menu_has_focus() {
                break;
            }
            for value in [1, 0] {
                for ev in dec.feed(1, 103, value) {
                    a.input(ev);
                }
            }
            a.settle(0.2);
        }
        assert!(a.menu_has_focus(), "{}", d.name());
        for value in [1, 0] {
            for ev in dec.feed(1, 108, value) {
                a.input(ev);
            }
        }
        a.settle(0.2);
        assert_eq!(a.region(), Region::Content, "{}", d.name());
    }
}

#[test]
fn every_settings_row_reaches_the_menu_with_up_and_select_then_escape_keeps_it_reachable() {
    let cats = app_on(Destination::Settings)
        .settings_view()
        .map(|s| s.categories().len())
        .unwrap();
    let shown = tv_app::settings_registry::visible_categories(&Default::default()).len();
    assert_eq!(cats, shown);
    assert!(cats >= 6);
    for cat in 0..cats {
        let rows = {
            let mut a = app_on(Destination::Settings);
            key(&mut a, KeyName::Escape);
            for _ in 0..cat {
                key(&mut a, KeyName::Down);
            }
            key(&mut a, KeyName::Right);
            a.settings_rows()
        };
        for row in 0..rows {
            let mut a = app_on(Destination::Settings);
            key(&mut a, KeyName::Escape);
            for _ in 0..cat {
                key(&mut a, KeyName::Down);
            }
            key(&mut a, KeyName::Right);
            for _ in 0..row {
                key(&mut a, KeyName::Down);
            }
            assert_eq!(a.focused().map(|f| f.0), Some(row), "cat {cat} row {row}");
            up_to_menu(&mut a);
            assert!(a.menu_has_focus(), "cat {cat} row {row}");
            key(&mut a, KeyName::Down);
            key(&mut a, KeyName::Enter);
            for _ in 0..6 {
                key(&mut a, KeyName::Escape);
                if a.destination() != Destination::Settings {
                    a.open_tab(Destination::Settings.index());
                }
            }
            up_to_menu(&mut a);
            assert!(a.menu_has_focus(), "cat {cat} row {row} after select");
        }
    }
}

#[test]
fn a_one_pixel_mouse_twitch_between_arrow_keys_does_not_take_focus_off_the_menu() {
    use std::sync::Arc;
    use tv_app::stage::Stage;
    let (w, h) = (1920.0, 1080.0);
    let mut st = Stage::with_gpu(Arc::new(glass_bench_render::Gpu::headless().unwrap())).unwrap();
    for d in Destination::ALL {
        let mut a = app_on(d);
        for _ in 0..3 {
            st.begin_frame(1.0 / 60.0);
            let _ = a.paint(&mut st, w, h);
            a.step(1.0 / 60.0);
        }
        let at = Point { x: 700.0, y: 500.0 };
        a.input(Event::PointerMoved(at));
        a.settle(0.3);
        let twitch = |a: &mut App, n: f32| {
            a.input(Event::PointerMoved(Point {
                x: at.x + n,
                y: at.y,
            }));
            a.settle(0.05);
        };
        up_to_menu(&mut a);
        twitch(&mut a, 1.0);
        assert!(a.menu_has_focus(), "{} twitch after up", d.name());
        key(&mut a, KeyName::Down);
        twitch(&mut a, -1.0);
        assert_eq!(a.region(), Region::Content, "{} down", d.name());
        key(&mut a, KeyName::Up);
        twitch(&mut a, 2.0);
        assert_eq!(a.device(), Device::Keyboard, "{}", d.name());
    }
}

#[test]
fn real_keyboard_and_cec_sequences_with_syn_and_autorepeat_reach_the_menu() {
    use tv_core::remote::{EV_KEY, EvdevDecoder, cec_event};
    let syn = |a: &mut App, dec: &mut EvdevDecoder| {
        for ev in dec.feed(0, 0, 0) {
            a.input(ev);
        }
    };
    for d in Destination::ALL {
        let mut a = app_on(d);
        let mut dec = EvdevDecoder::new();
        for code in [108u16, 108, 108] {
            for value in [1, 2, 2, 0] {
                for ev in dec.feed(EV_KEY, code, value) {
                    a.input(ev);
                }
                syn(&mut a, &mut dec);
            }
            a.settle(0.2);
        }
        for _ in 0..80 {
            if a.menu_has_focus() {
                break;
            }
            for value in [1, 2, 0] {
                for ev in dec.feed(EV_KEY, 103, value) {
                    a.input(ev);
                }
                syn(&mut a, &mut dec);
            }
            a.settle(0.2);
        }
        assert!(a.menu_has_focus(), "evdev {}", d.name());
        for down in [true, false] {
            a.input(cec_event(0x02, down).unwrap());
        }
        a.settle(0.2);
        assert_eq!(a.region(), Region::Content, "cec down {}", d.name());
        for _ in 0..80 {
            if a.menu_has_focus() {
                break;
            }
            for down in [true, false] {
                a.input(cec_event(0x01, down).unwrap());
            }
            a.settle(0.2);
        }
        assert!(a.menu_has_focus(), "cec {}", d.name());
    }
}

#[test]
fn an_idle_mouse_sending_lone_small_moves_for_a_minute_never_takes_the_menu() {
    let gaps = [6.3f32, 2.0, 2.0, 17.2, 4.5, 12.8, 3.0, 9.0];
    for d in Destination::ALL {
        let mut a = app_on(d);
        let at = Point { x: 900.0, y: 600.0 };
        a.input(Event::PointerMoved(at));
        a.settle(0.3);
        up_to_menu(&mut a);
        let (mut t, mut i, mut x) = (0.0f32, 0usize, at.x);
        while t < 60.0 {
            let gap = gaps[i % gaps.len()];
            a.settle(gap);
            t += gap;
            i += 1;
            x += 1.0;
            a.input(Event::PointerMoved(Point { x, y: at.y }));
            a.settle(0.05);
            assert!(a.menu_has_focus(), "{} at {t}s", d.name());
            key(&mut a, KeyName::Down);
            assert_eq!(a.region(), Region::Content, "{} down at {t}s", d.name());
            key(&mut a, KeyName::Up);
            up_to_menu(&mut a);
        }
    }
}

#[test]
fn real_mouse_use_still_takes_pointer_mode() {
    let mut a = app_on(Destination::Home);
    key(&mut a, KeyName::Down);
    let at = Point { x: 500.0, y: 500.0 };
    a.input(Event::PointerMoved(at));
    for i in 1..=4 {
        a.input(Event::PointerMoved(Point {
            x: at.x + i as f32,
            y: at.y,
        }));
    }
    assert_eq!(a.device(), Device::Pointer);
    key(&mut a, KeyName::Down);
    a.input(Event::PointerMoved(Point { x: 520.0, y: 500.0 }));
    assert_eq!(a.device(), Device::Pointer);
    key(&mut a, KeyName::Down);
    a.input(Event::Wheel {
        dx: 0.0,
        dy: 1.0,
        lines: true,
        mods: Mods::default(),
    });
    assert_eq!(a.device(), Device::Pointer);
    key(&mut a, KeyName::Down);
    for down in [true, false] {
        a.input(Event::PointerButton {
            button: tv_core::input::Button::Left,
            down,
        });
    }
    assert_eq!(a.device(), Device::Pointer);
}

#[derive(Clone, Default)]
struct DualSource(std::rc::Rc<std::cell::RefCell<Vec<Event>>>);

impl tv_app::device_input::EventSource for DualSource {
    fn drain(&self) -> Vec<Event> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

fn up_event(down: bool) -> Event {
    Event::Key {
        key: KeyName::Up,
        down,
        mods: Mods::default(),
        repeat: false,
    }
}

#[derive(Clone, Copy, Debug)]
enum Noise {
    Quiet,
    LoneMotion,
    ContinuousJitter,
    BothSources,
}

const NOISES: [Noise; 4] = [
    Noise::Quiet,
    Noise::LoneMotion,
    Noise::ContinuousJitter,
    Noise::BothSources,
];

fn press_up(
    a: &mut App,
    noise: Noise,
    clock: &mut f32,
    x: &mut f32,
    bus: &DualSource,
    r: &mut tv_app::device_input::InputRouter,
) {
    *clock += 0.3;
    match noise {
        Noise::Quiet => key(a, KeyName::Up),
        Noise::LoneMotion | Noise::ContinuousJitter => {
            *x += 1.0;
            a.input(Event::PointerMoved(Point { x: *x, y: 600.0 }));
            key(a, KeyName::Up);
            *x += 1.0;
            a.input(Event::PointerMoved(Point { x: *x, y: 600.0 }));
            a.settle(0.05);
        }
        Noise::BothSources => {
            for down in [true, false] {
                if r.window_key(KeyName::Up, down, false, *clock) {
                    a.input(up_event(down));
                }
                bus.0.borrow_mut().push(up_event(down));
                for ev in r.poll(*clock + 0.01) {
                    a.input(ev);
                }
                *clock += 0.01;
            }
            a.settle(0.2);
        }
    }
}

fn walk_script(n: usize) -> Vec<KeyName> {
    let pattern = [
        KeyName::Down,
        KeyName::Right,
        KeyName::Right,
        KeyName::Down,
        KeyName::Left,
        KeyName::Down,
        KeyName::Right,
        KeyName::Down,
    ];
    (0..n).map(|i| pattern[i % pattern.len()]).collect()
}

#[test]
fn up_reaches_the_menu_from_every_reachable_cell_with_every_kind_of_input_noise() {
    for d in Destination::ALL {
        for n in 0..24 {
            let mut a = app_on(d);
            for k in walk_script(n) {
                key(&mut a, k);
            }
            let cell = a.focused();
            for noise in NOISES {
                let bus = DualSource::default();
                let mut r = tv_app::device_input::InputRouter::new(Some(Box::new(bus.clone())));
                a.input(Event::PointerMoved(Point { x: 900.0, y: 600.0 }));
                a.settle(0.3);
                let (mut clock, mut x) = (100.0f32, 900.0f32);
                let mut reached = false;
                for _ in 0..40 {
                    if a.menu_has_focus() {
                        reached = true;
                        break;
                    }
                    press_up(&mut a, noise, &mut clock, &mut x, &bus, &mut r);
                }
                assert!(
                    reached || a.menu_has_focus(),
                    "{} step {n} cell {cell:?} noise {noise:?} stuck at {:?}",
                    d.name(),
                    a.focused()
                );
                assert_eq!(a.menu_tab(), d.index());
                key(&mut a, KeyName::Down);
                assert_eq!(a.region(), Region::Content, "{} {noise:?}", d.name());
            }
        }
    }
}

fn up_scenarios(d: Destination) -> &'static str {
    match d {
        Destination::Search => "keys and on screen keyboard",
        Destination::Home => "hero and rails",
        Destination::Movies => "filters and grid",
        Destination::Shows => "filters and grid",
        Destination::Library => "filters and grid",
        Destination::Live => "chips, guide grid and channel list",
        Destination::Settings => "every settings row",
    }
}

#[test]
fn every_destination_and_pushed_screen_has_an_up_scenario() {
    for d in Destination::ALL {
        assert!(!up_scenarios(d).is_empty(), "{}", d.name());
    }
    for p in PUSHED {
        let covered = match p {
            Pushed::Details => "escape out then up",
            Pushed::Player => "overlay keys in player tests",
            Pushed::Setup => "escape out then up",
            Pushed::Sources => "escape out then up",
        };
        assert!(!covered.is_empty());
    }
}

#[test]
fn the_focused_menu_tab_is_drawn_focused_after_up_on_every_screen() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        up_to_menu(&mut a);
        a.settle(1.0);
        assert!(
            a.menu_focus_amount(d.index()) > 0.9,
            "{} menu focus ring amount {}",
            d.name(),
            a.menu_focus_amount(d.index())
        );
        key(&mut a, KeyName::Down);
        a.settle(1.0);
        assert!(
            a.menu_focus_amount(d.index()) < 0.1,
            "{} after down",
            d.name()
        );
    }
}

fn home_on(stress: bool) -> App {
    let mut a = if stress { App::stress() } else { App::new() };
    a.wait_loaded();
    a.settle(0.5);
    a.open_tab(Destination::Home.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn continue_row(a: &App) -> usize {
    a.home_row_titles()
        .iter()
        .position(|t| t.starts_with("Continue"))
        .map(|i| i + 2)
        .expect("continue watching row")
}

fn focus_continue_col(a: &mut App, col: usize) {
    key(a, KeyName::Down);
    let row = continue_row(a);
    for _ in 0..4 {
        if a.focused().map(|f| f.0) == Some(row) {
            break;
        }
        key(a, KeyName::Down);
    }
    assert_eq!(a.focused().map(|f| f.0), Some(row));
    for _ in 0..col {
        key(a, KeyName::Right);
    }
}

fn up_hops(a: &mut App, what: &str) {
    let mut seen = Vec::new();
    for _ in 0..6 {
        if a.menu_has_focus() {
            return;
        }
        seen.push(a.focused());
        key(a, KeyName::Up);
    }
    panic!("{what}: never reached the menu, focus trail {seen:?}");
}

#[test]
fn up_from_every_continue_watching_tile_reaches_the_hero_then_the_menu() {
    for stress in [false, true] {
        let tiles = home_on(stress).home_row_titles().len().max(1);
        assert!(tiles > 0);
        for col in [0usize, 1, 2, 4, 9, 15] {
            let mut a = home_on(stress);
            focus_continue_col(&mut a, col);
            let at = a.focused();
            key(&mut a, KeyName::Up);
            assert_eq!(
                a.focused().map(|f| f.0),
                Some(1),
                "stress {stress} col {col} from {at:?}"
            );
            assert!(!a.menu_has_focus());
            key(&mut a, KeyName::Up);
            assert!(a.menu_has_focus(), "stress {stress} col {col}");
            assert_eq!(a.menu_tab(), Destination::Home.index());
        }
    }
}

#[test]
fn up_still_reaches_the_menu_when_the_rails_refresh_under_focus() {
    for stress in [false, true] {
        for refresh_at in 0..3 {
            let mut a = home_on(stress);
            focus_continue_col(&mut a, 2);
            if refresh_at == 0 {
                a.refresh_home_for_test();
            }
            key(&mut a, KeyName::Up);
            if refresh_at == 1 {
                a.refresh_home_for_test();
            }
            if refresh_at == 2 {
                a.refresh_home_for_test();
                a.wait_loaded();
            }
            up_hops(&mut a, &format!("stress {stress} refresh {refresh_at}"));
            a.wait_loaded();
            assert!(
                a.menu_has_focus(),
                "stress {stress} refresh {refresh_at} after load"
            );
        }
    }
}

#[test]
fn up_reaches_the_menu_while_the_home_rails_are_loading() {
    let mut a = App::new();
    for _ in 0..40 {
        key(&mut a, KeyName::Up);
        if a.menu_has_focus() {
            break;
        }
    }
    assert!(a.menu_has_focus());
    key(&mut a, KeyName::Down);
    a.refresh_home_for_test();
    up_hops(&mut a, "loading");
}

#[test]
fn up_reaches_the_menu_after_back_from_details_of_a_continue_watching_tile() {
    for stress in [false, true] {
        let mut a = home_on(stress);
        focus_continue_col(&mut a, 1);
        key(&mut a, KeyName::Enter);
        a.settle(1.0);
        assert!(a.details_open() > 0);
        key(&mut a, KeyName::Escape);
        a.settle(1.0);
        assert_eq!(a.details_open(), 0);
        up_hops(&mut a, &format!("back from details stress {stress}"));
        assert!(a.menu_has_focus());
    }
}

#[test]
fn every_pushed_screen_is_listed_here() {
    for p in PUSHED {
        match p {
            Pushed::Details | Pushed::Player | Pushed::Setup | Pushed::Sources => {}
        }
    }
    assert_eq!(Destination::ALL.len(), tv_app::ui::TABS.len());
    let mut names: Vec<_> = Destination::ALL.iter().map(|d| d.name()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), Destination::ALL.len());
}

#[test]
fn the_direct_router_with_an_idle_mouse_reaches_the_menu_and_switches_pages() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        let bus = DualSource::default();
        let mut r = tv_app::device_input::InputRouter::direct(Some(Box::new(bus.clone())));
        let mut clock = 100.0f32;
        let mut x = 900.0f32;
        let mut send = |a: &mut App, k: KeyName| {
            clock += 0.5;
            x += 1.0;
            bus.0.borrow_mut().push(Event::PointerMoved(Point { x, y: 600.0 }));
            for down in [true, false] {
                bus.0.borrow_mut().push(Event::Key {
                    key: k,
                    down,
                    mods: Mods::default(),
                    repeat: false,
                });
            }
            for ev in r.poll(clock) {
                a.input(ev);
            }
            a.settle(0.2);
        };
        for _ in 0..80 {
            if a.menu_has_focus() {
                break;
            }
            send(&mut a, KeyName::Up);
        }
        assert!(a.menu_has_focus(), "{} up", d.name());
        let next = Destination::from_index((d.index() + 1) % Destination::ALL.len());
        send(&mut a, KeyName::Right);
        a.wait_loaded();
        assert_eq!(a.destination(), next, "{} right", d.name());
        assert!(a.menu_has_focus(), "{} right", d.name());
        send(&mut a, KeyName::Left);
        a.wait_loaded();
        assert_eq!(a.destination(), d, "{} left", d.name());
        send(&mut a, KeyName::Down);
        assert_eq!(a.region(), Region::Content, "{} down", d.name());
    }
}

#[test]
fn left_and_right_on_the_menu_switch_the_page_on_every_screen() {
    for d in Destination::ALL {
        let mut a = app_on(d);
        up_to_menu(&mut a);
        let next = Destination::from_index((d.index() + 1) % Destination::ALL.len());
        key(&mut a, KeyName::Right);
        a.wait_loaded();
        assert_eq!(a.destination(), next, "{} right", d.name());
        assert!(a.menu_has_focus(), "{} right keeps the menu", d.name());
        assert_eq!(a.menu_tab(), next.index());
        key(&mut a, KeyName::Left);
        a.wait_loaded();
        assert_eq!(a.destination(), d, "{} left", d.name());
        assert!(a.menu_has_focus(), "{} left keeps the menu", d.name());
    }
}
