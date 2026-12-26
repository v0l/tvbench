use std::path::Path;

use tv_app::list_scroll::ListScroll;

mod registry;

const VIEW: f32 = 6.0;

fn rows_stay_on_screen(offset: f32, content: f32, view: f32) -> bool {
    offset >= 0.0 && offset + view <= content.max(view) + 0.001
}

#[test]
fn a_shared_scroller_clamps_a_kept_offset_when_the_content_shrinks_and_grows() {
    let mut s = tv_app::ui::scroller();
    s.set_reduced(true);
    s.set_extent(100.0, VIEW);
    s.scroll_to(94.0);
    assert_eq!(s.offset(), 94.0);
    s.set_extent(20.0, VIEW);
    assert_eq!(s.offset(), 14.0);
    assert!(rows_stay_on_screen(s.offset(), 20.0, VIEW));
    s.set_extent(3.0, VIEW);
    assert_eq!(s.offset(), 0.0);
    s.set_extent(200.0, VIEW);
    assert_eq!(s.offset(), 0.0, "growing keeps no stale offset");
    s.scroll_to(194.0);
    s.set_extent(250.0, VIEW);
    assert_eq!(s.offset(), 194.0);
    assert!(rows_stay_on_screen(s.offset(), 250.0, VIEW));
}

#[test]
fn a_flow_list_clamps_a_kept_offset_when_the_rows_shrink_and_grow() {
    let hits = tv_app::ui::hits();
    assert_eq!(hits.follow_rows(34.0, 40, 6, true), 34.0);
    let after_shrink = hits.follow_rows(34.0, 10, 6, true);
    assert_eq!(after_shrink, 4.0);
    assert!(rows_stay_on_screen(after_shrink, 10.0, VIEW));
    hits.scroll_rows(-2.0, true, None);
    assert_eq!(hits.row_offset(), 2.0);
    let after_grow = hits.follow_rows(0.0, 80, 6, true);
    assert_eq!(after_grow, 2.0, "a held list keeps its place when it grows");
    assert!(hits.held());
    assert!(rows_stay_on_screen(hits.row_offset(), 80.0, VIEW));
}

#[test]
fn a_followed_list_clamps_a_kept_offset_when_the_rows_shrink_and_grow() {
    let l = ListScroll::default();
    assert_eq!(l.resolve(90.0, 100.0, VIEW, true), 90.0);
    assert_eq!(l.resolve(90.0, 30.0, VIEW, true), 24.0);
    assert_eq!(l.resolve(90.0, 4.0, VIEW, true), 0.0);
    assert_eq!(l.resolve(0.0, 120.0, VIEW, true), 0.0);
    l.scroll(500.0, true);
    assert_eq!(l.offset(), 114.0);
    assert_eq!(l.resolve(0.0, 50.0, VIEW, true), 44.0);
    assert!(rows_stay_on_screen(l.offset(), 50.0, VIEW));
}

#[test]
fn the_scan_window_clamps_when_the_list_shrinks_and_grows() {
    let s = tv_app::list_scroll::ListScroll::default();
    let top = tv_app::view_scan::window_top(&s, Some(0), 5, 60);
    assert!(top < 60);
    let top = tv_app::view_scan::window_top(&s, Some(59), 5, 60);
    assert_eq!(top, 59);
    let top = tv_app::view_scan::window_top(&s, Some(59), 5, 8);
    assert_eq!(top, 7);
    assert!(s.offset() + 5.0 <= 8.0 + 0.001);
    let top = tv_app::view_scan::window_top(&s, None, 5, 200);
    assert_eq!(top, 199);
}

#[test]
fn the_licence_panel_clamps_a_kept_offset_when_the_lines_shrink_and_grow() {
    let mut st = tv_app::stage::Stage::with_gpu(std::sync::Arc::new(
        glass_bench_render::Gpu::headless().unwrap(),
    ))
    .unwrap();
    let mut a = tv_app::app::App::stress();
    a.wait_loaded();
    a.open_about(tv_app::view_about::Page::Licences);
    let mut paint = |a: &mut tv_app::app::App, w: f32, h: f32| {
        let mut boxes = Vec::new();
        for _ in 0..240 {
            st.begin_frame(1.0 / 60.0);
            boxes = a.paint(&mut st, w, h).text_boxes();
            a.step(1.0 / 60.0);
        }
        boxes
    };
    paint(&mut a, 390.0, 844.0);
    for _ in 0..4000 {
        a.press(glass_bench_core::focus::Key::Down);
    }
    for (w, h) in [(390.0, 844.0), (3840.0, 2160.0), (1280.0, 720.0)] {
        paint(&mut a, w, h);
        for _ in 0..4000 {
            a.press(glass_bench_core::focus::Key::Down);
        }
        let boxes = paint(&mut a, w, h);
        let last = a
            .panel_rows()
            .into_iter()
            .rev()
            .find(|r| !r.title.is_empty())
            .unwrap()
            .title;
        assert!(
            boxes.iter().any(|b| b.0 == last),
            "{w}x{h}: the last line {last:?} is not on screen: {:?}",
            boxes
                .iter()
                .map(|b| (&b.0[..b.0.len().min(20)], b.2))
                .collect::<Vec<_>>()
        );
    }
}

fn owners_in_source() -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                let owns = [
                    "ui::scroller()",
                    "Scroller::new(",
                    "ListScroll",
                    "follow_rows(",
                    "set_end_anchor(",
                ]
                .iter()
                .any(|t| text.contains(t));
                if owns {
                    out.push(
                        p.strip_prefix(root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&src, &src, &mut out);
    out.sort();
    out
}

#[test]
fn every_file_that_owns_a_scroller_is_covered_by_a_clamp_test() {
    let shared = "a_shared_scroller_clamps_a_kept_offset_when_the_content_shrinks_and_grows";
    let flow = "a_flow_list_clamps_a_kept_offset_when_the_rows_shrink_and_grow";
    let followed = "a_followed_list_clamps_a_kept_offset_when_the_rows_shrink_and_grow";
    let scan = "the_scan_window_clamps_when_the_list_shrinks_and_grows";
    let settings = "a_kept_offset_is_clamped_when_the_settings_page_changes_to_a_shorter_one";
    let table: Vec<(String, &str)> = [
        ("phone_page.rs", shared),
        ("controls.rs", followed),
        ("info_panel.rs", followed),
        ("list_scroll.rs", followed),
        ("overlay_view.rs", followed),
        ("panel_list.rs", flow),
        ("ui.rs", shared),
        ("view_details/mod.rs", shared),
        ("view_home/mod.rs", shared),
        ("view_library.rs", shared),
        ("view_live/mod.rs", shared),
        ("view_live/phone.rs", shared),
        ("view_network/paint.rs", flow),
        ("view_scan/mod.rs", scan),
        ("view_search.rs", shared),
        ("view_settings/frame.rs", settings),
        ("view_setup/mod.rs", flow),
        (
            "about_panes.rs",
            "the_licence_panel_clamps_a_kept_offset_when_the_lines_shrink_and_grow",
        ),
        ("view_sources/rows.rs", flow),
    ]
    .iter()
    .map(|(f, t)| (f.to_string(), *t))
    .collect();
    let source = format!(
        "{}\n{}",
        include_str!("scroll_clamp.rs"),
        include_str!("hover_scroll.rs")
    );
    let n =
        registry::assert_covered_by_tests("scroller owners", owners_in_source(), &table, &source);
    assert_eq!(n, 19);
}
