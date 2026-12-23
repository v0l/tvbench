use glass_bench_core::Rect;
use glass_bench_core::input::Point;
use glass_bench_core::router::{Surface, Target};
use glass_bench_core::scroll::FocusVia;
use glass_bench_core::settings::{Category, Row, SettingsModel};
use glass_bench_widgets::settings::{PITCH_DP, row_id};

use super::SettingsView;
use crate::app::App;
use crate::layout::Layout;

const ROWS: usize = 40;
const STACKED: usize = 3;
const LONG: &str =
    "A setting whose name is far too long to share its line with its control on a phone";

fn page(stacked: bool) -> (App, SettingsView) {
    let mut app = App::stress();
    app.wait_loaded();
    app.env.layout = Layout::new(390.0, 844.0, 0);
    let rows = (0..ROWS)
        .map(|i| {
            let id = format!("row{i}");
            if i == STACKED && stacked {
                Row::choice(&id, LONG, &["S", "M", "L", "XL"], 1)
            } else {
                Row::toggle(&id, &format!("Row {i}"), true)
            }
        })
        .collect();
    let mut v = SettingsView::new(&app.env);
    v.screen.model = SettingsModel::new(vec![Category::new("page", "Page", rows)]);
    v.screen.open("page");
    v.feed(&app.env, Vec::new());
    v.feed(&app.env, Vec::new());
    (app, v)
}

fn drawn(v: &SettingsView, i: usize) -> Rect {
    let r = v.ui.responses.get(row_id(&format!("page/row{i}"))).rect;
    r.translate(v.list_rect.x, v.list_rect.y)
}

#[test]
fn a_stacked_row_changes_the_pitch_the_view_scrolls_by() {
    let (_, plain) = page(false);
    let (_, stacked) = page(true);
    assert_eq!(plain.nav_list().1, PITCH_DP);
    let pitch = stacked.nav_list().1;
    assert!(pitch > PITCH_DP, "{pitch}");
    let step = drawn(&stacked, 1).y - drawn(&stacked, 0).y;
    assert!(
        (step - pitch).abs() < 0.01,
        "drawn {step}, scrolled {pitch}"
    );
}

#[test]
fn every_row_of_a_stacked_page_comes_into_view_and_is_hit_where_it_is_drawn() {
    let (app, mut v) = page(true);
    v.io.env = crate::page::PageEnv::of(&app.env);
    for i in 0..ROWS {
        v.move_focus(&app.env, i, 0);
        for _ in 0..90 {
            v.frame(&app.env, 1.0 / 60.0);
        }
        v.publish_hits();
        let (r, top) = (drawn(&v, i), v.rows_top());
        let bottom = top + v.rows_viewport();
        assert!(
            r.y >= top - 0.5 && r.bottom() <= bottom + 0.5,
            "row {i} {r:?} is outside {top}..{bottom}"
        );
        let (x, y) = r.center();
        assert_eq!(v.hits.at(x, y), Some(Target::Item(i, 0)), "row {i}");
    }
    let before = v.ui.offset(v.screen.list_id());
    v.scroll(Point { x: 0.0, y: 0.0 }, 0.0, -400.0, false);
    for _ in 0..90 {
        v.frame(&app.env, 1.0 / 60.0);
    }
    v.publish_hits();
    assert_ne!(v.ui.offset(v.screen.list_id()), before);
    let hit = v.hits.shown_items().next().expect("a whole row").0;
    let (x, y) = drawn(&v, hit).center();
    assert_eq!(v.hits.at(x, y), Some(Target::Item(hit, 0)));
    v.focus_at(hit, 0, FocusVia::Tap);
    assert_eq!(v.grid.focus().row, hit);
}
