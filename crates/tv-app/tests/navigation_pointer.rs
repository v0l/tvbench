use std::sync::Arc;

use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::nav::{Destination, Region};
use tv_app::stage::Stage;
use tv_core::focus::Key;
use tv_core::input::{Event, Point};
use tv_core::network::{NetworkState, SharedProbe};

fn unplugged() -> NetworkState {
    let mut s = NetworkState::up();
    s.ifaces[0].carrier = false;
    s.ifaces[0].up = false;
    s.addresses.clear();
    s.default_via.clear();
    s
}

fn on(d: Destination) -> App {
    let mut a = App::new();
    a.wait_loaded();
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.5);
    a
}

fn paint(a: &mut App, st: &mut Stage) {
    for _ in 0..3 {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, 1920.0, 1080.0);
        a.step(1.0 / 60.0);
    }
}

fn stage() -> Stage {
    Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap()
}

fn press(a: &mut App, k: Key) {
    a.press(k);
    a.settle(0.2);
}

fn hover(a: &mut App, p: Point) {
    a.input(Event::PointerMoved(p));
    a.settle(0.1);
}

#[test]
fn with_the_network_down_the_banner_shows_and_up_from_the_series_filter_reaches_the_menu() {
    let mut a = App::new();
    let probe = SharedProbe::new(unplugged());
    a.set_network_probe(Box::new(probe.clone()));
    a.wait_loaded();
    a.open_tab(Destination::Shows.index());
    a.wait_loaded();
    a.settle(2.0);
    assert!(!a.network_status().is_up());
    let mut st = stage();
    paint(&mut a, &mut st);
    let banner = a.banner_rect().expect("banner drawn with the network down");
    let menu = a.menu_rect().unwrap();
    assert!(
        banner.y >= menu.bottom() - 1.0,
        "banner sits under the menu"
    );
    press(&mut a, Key::Up);
    assert_eq!(a.focused(), Some((0, 0)));
    press(&mut a, Key::Right);
    assert_eq!(a.focused(), Some((0, 1)));
    press(&mut a, Key::Up);
    assert!(a.menu_has_focus());
    assert_eq!(a.menu_tab(), Destination::Shows.index());
    for _ in 0..8 {
        press(&mut a, Key::Left);
        press(&mut a, Key::Right);
        press(&mut a, Key::Right);
        assert!(a.menu_tab() < Destination::ALL.len());
    }
    paint(&mut a, &mut st);
    let again = a.banner_rect().unwrap();
    assert_eq!((again.x, again.y), (banner.x, banner.y));
    press(&mut a, Key::Down);
    assert_eq!(a.region(), Region::Content);
    assert_eq!(a.focused(), Some((0, 1)));
    press(&mut a, Key::Up);
    press(&mut a, Key::Down);
    assert_eq!(a.focused(), Some((0, 1)));
}

#[test]
fn the_banner_is_in_the_same_place_on_every_top_level_screen() {
    let mut st = stage();
    let mut seen = Vec::new();
    for d in Destination::ALL {
        let mut a = App::new();
        a.set_network_probe(Box::new(SharedProbe::new(unplugged())));
        a.wait_loaded();
        a.open_tab(d.index());
        a.wait_loaded();
        a.settle(2.0);
        paint(&mut a, &mut st);
        if let Some(b) = a.banner_rect() {
            seen.push((d, (b.x, b.y, b.h)));
        }
    }
    assert!(seen.len() >= 4, "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0].1 == w[1].1), "{seen:?}");
}

#[test]
fn pointer_over_a_card_then_a_key_moves_from_that_card_in_the_content() {
    let mut a = on(Destination::Movies);
    let mut st = stage();
    paint(&mut a, &mut st);
    press(&mut a, Key::Up);
    press(&mut a, Key::Up);
    assert!(a.menu_has_focus());
    let p = a.slot_center(1, 2).expect("card drawn");
    hover(&mut a, p);
    assert_eq!(a.region(), Region::Content);
    assert_eq!(a.focused(), Some((1, 2)));
    press(&mut a, Key::Right);
    assert_eq!(a.region(), Region::Content);
    assert_eq!(a.focused(), Some((1, 3)));
}

#[test]
fn pointer_over_a_tab_then_a_key_moves_from_that_tab_in_the_menu() {
    let mut a = on(Destination::Movies);
    let mut st = stage();
    paint(&mut a, &mut st);
    assert_eq!(a.region(), Region::Content);
    let p = a
        .menu_center(Destination::Settings.index())
        .expect("tab drawn");
    hover(&mut a, p);
    assert!(a.menu_has_focus());
    assert_eq!(a.menu_tab(), Destination::Settings.index());
    press(&mut a, Key::Left);
    assert!(a.menu_has_focus());
    assert_eq!(a.menu_tab(), Destination::Library.index());
    assert_eq!(a.destination(), Destination::Movies);
}
