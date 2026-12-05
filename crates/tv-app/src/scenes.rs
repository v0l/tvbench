use tv_core::input::{Event, KeyName, Mods, Point};
use tv_core::media::MediaId;
use tv_core::provider::Ctx;

use crate::app::App;

pub const SIZES: [(f32, f32); 8] = [
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
    (5120.0, 1440.0),
    (1080.0, 1920.0),
    (1280.0, 800.0),
];

pub const LONG_MOVIE: &str = "The Extraordinarily Long and Winding Chronicle";
pub const NO_SPACES: &str = "Supercalifragilisticexpialidocious";
pub const CJK_MOVIE: &str = "千と千尋";
pub const ACCENT_MOVIE: &str = "Amélie à Zürich";
pub const ARABIC_MOVIE: &str = "الرجل الذي";
pub const HEBREW_MOVIE: &str = "הסיפור הארוך";
pub const THAI_MOVIE: &str = "ต้มยำกุ้ง";
pub const HINDI_MOVIE: &str = "दंगल और";
pub const KOREAN_MOVIE: &str = "기생충과";
pub const BARE_MOVIE: &str = "No artwork, no year";
pub const MANY_SEASONS: &str = "Thirty Seasons of Harbour Lights";
pub const LONG_SEARCH: &str =
    "the extraordinarily long and winding chronicle of a lighthouse keeper's daughter";

#[derive(Clone, Debug)]
pub enum Step {
    Home(usize),
    Tab(usize),
    Search(&'static str),
    Details(&'static str),
    Child {
        parent: &'static str,
        index: usize,
        grandchild: Option<usize>,
    },
    KeyHintsHome,
    KeyHintsSearch(&'static str),
    HoverCard {
        row: usize,
        col: usize,
    },
    ScrollIndicator(usize),
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub name: &'static str,
    pub step: Step,
    pub region_clipped: bool,
}

pub fn scenes() -> Vec<Scene> {
    let s = |name, step, region_clipped| Scene {
        name,
        step,
        region_clipped,
    };
    vec![
        s("home", Step::Home(0), true),
        s("home_row2", Step::Home(1), true),
        s("home_row4", Step::Home(3), true),
        s("movies", Step::Tab(2), false),
        s("shows", Step::Tab(3), false),
        s("library", Step::Tab(4), false),
        s("settings", Step::Tab(5), false),
        s("search_empty", Step::Search(""), false),
        s("search_results", Step::Search("the"), false),
        s("search_long_query", Step::Search(LONG_SEARCH), false),
        s("hints_home", Step::KeyHintsHome, true),
        s("hints_search_cjk", Step::KeyHintsSearch(CJK_MOVIE), false),
        s("hover_card", Step::HoverCard { row: 2, col: 0 }, true),
        s("scroll_indicator_library", Step::ScrollIndicator(4), false),
        s("scroll_indicator_home", Step::ScrollIndicator(1), true),
        s("details_long_movie", Step::Details(LONG_MOVIE), false),
        s("details_no_spaces", Step::Details(NO_SPACES), false),
        s("details_cjk", Step::Details(CJK_MOVIE), false),
        s("details_accent", Step::Details(ACCENT_MOVIE), false),
        s("details_arabic", Step::Details(ARABIC_MOVIE), false),
        s("details_hebrew", Step::Details(HEBREW_MOVIE), false),
        s("details_thai", Step::Details(THAI_MOVIE), false),
        s("details_hindi", Step::Details(HINDI_MOVIE), false),
        s("details_korean", Step::Details(KOREAN_MOVIE), false),
        s("details_bare", Step::Details(BARE_MOVIE), false),
        s(
            "details_show_30_seasons",
            Step::Details(MANY_SEASONS),
            false,
        ),
        s(
            "details_season_100_episodes",
            Step::Child {
                parent: MANY_SEASONS,
                index: 0,
                grandchild: None,
            },
            false,
        ),
        s(
            "details_episode",
            Step::Child {
                parent: MANY_SEASONS,
                index: 0,
                grandchild: Some(0),
            },
            false,
        ),
    ]
}

pub fn find(app: &App, title: &str) -> Option<MediaId> {
    let ctx = Ctx::default();
    let hits = pollster::block_on(app.env.data.registry.search(&ctx, title, 40));
    hits.into_iter()
        .find(|h| h.item.title.starts_with(title))
        .map(|h| h.item.id)
}

pub fn child(app: &App, parent: &MediaId, index: usize) -> Option<MediaId> {
    let d = app
        .env
        .data
        .details_blocking(&Ctx::default(), parent)
        .ok()?;
    d.children.get(index).map(|c| c.id.clone())
}

pub fn enter(app: &mut App, scene: &Scene) -> Result<(), String> {
    match &scene.step {
        Step::Home(downs) => {
            app.open_tab(1);
            app.wait_loaded();
            for _ in 0..*downs {
                app.press(tv_core::focus::Key::Down);
                app.settle(0.3);
            }
        }
        Step::Tab(i) => {
            app.open_tab(*i);
        }
        Step::KeyHintsHome => {
            app.open_tab(1);
            app.wait_loaded();
            app.input(Event::Key {
                key: KeyName::Down,
                down: true,
                mods: Mods::default(),
                repeat: false,
            });
            app.input(Event::Key {
                key: KeyName::Down,
                down: false,
                mods: Mods::default(),
                repeat: false,
            });
            app.hold_input_overlays();
        }
        Step::KeyHintsSearch(q) => {
            app.open_tab(0);
            app.input(Event::Text(q.to_string()));
            app.input(Event::Text(LONG_SEARCH.to_string()));
            app.hold_input_overlays();
        }
        Step::HoverCard { row, col } => {
            app.open_tab(1);
            app.wait_loaded();
            app.settle(0.5);
            for _ in 0..*row - 1 {
                app.press(tv_core::focus::Key::Down);
            }
            for _ in 0..*col {
                app.press(tv_core::focus::Key::Right);
            }
            app.input(Event::PointerMoved(Point { x: 5.0, y: 5.0 }));
        }
        Step::ScrollIndicator(tab) => {
            app.open_tab(*tab);
            app.wait_loaded();
            app.settle(0.5);
            app.input(Event::PointerMoved(Point { x: 600.0, y: 500.0 }));
            app.input(Event::Wheel {
                dx: 0.0,
                dy: -0.04,
                lines: true,
                mods: Mods::default(),
            });
            app.hold_input_overlays();
        }
        Step::Search(q) => {
            app.open_tab(0);
            if !q.is_empty() {
                app.type_text(q);
            }
        }
        Step::Details(t) => {
            let id = find(app, t).ok_or_else(|| format!("{t} not found"))?;
            app.open_tab(1);
            app.open_details(&id);
        }
        Step::Child {
            parent,
            index,
            grandchild,
        } => {
            let p = find(app, parent).ok_or_else(|| format!("{parent} not found"))?;
            let mut id = child(app, &p, *index).ok_or("no child")?;
            if let Some(g) = grandchild {
                id = child(app, &id, *g).ok_or("no grandchild")?;
            }
            app.open_tab(1);
            app.open_details(&id);
        }
    }
    app.wait_loaded();
    Ok(())
}

pub type TextBox = (String, f32, f32, f32, f32);

fn overlaps(a: &TextBox, b: &TextBox) -> bool {
    let x = a.1 < b.1 + b.3 - 1.0 && b.1 < a.1 + a.3 - 1.0;
    let y = a.2 < b.2 + b.4 - 1.0 && b.2 < a.2 + a.4 - 1.0;
    x && y
}

pub fn rows_from(scene: &Scene, boxes: &[TextBox], h: f32) -> f32 {
    if scene.region_clipped {
        return h * 0.4;
    }
    boxes
        .iter()
        .filter(|b| matches!(b.0.as_str(), "Seasons" | "Episodes" | "Tracks" | "Contents"))
        .map(|b| b.2)
        .fold(h, f32::min)
}

pub fn rect_violations(
    boxes: &[TextBox],
    rects: &[tv_core::geom::Rect],
    w: f32,
    h: f32,
    rows_from: f32,
) -> Vec<String> {
    let mut out = Vec::new();
    let live: Vec<&tv_core::geom::Rect> = rects
        .iter()
        .filter(|r| r.y >= 0.0 && r.bottom() <= h && r.right() > 0.0 && r.x < w)
        .collect();
    for r in &live {
        if r.y < rows_from && (r.x < -1.0 || r.right() > w + 1.0) {
            out.push(format!(
                "button or panel at ({:.0},{:.0}) {:.0}x{:.0} leaves the window",
                r.x, r.y, r.w, r.h
            ));
        }
        for b in boxes {
            let tb = tv_core::geom::Rect::new(b.1, b.2, b.3, b.4);
            let Some(i) = tb.intersect(r) else { continue };
            let covered = i.w * i.h;
            let own = tb.w * tb.h;
            let inside = covered >= own - 1.0;
            if !inside && i.w > 2.0 && i.h > 2.0 && covered > own * 0.02 {
                out.push(format!(
                    "button or panel at ({:.0},{:.0}) {:.0}x{:.0} covers part of {:?}",
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    short(&b.0)
                ));
            }
        }
    }
    for (i, a) in live.iter().enumerate() {
        for b in &live[i + 1..] {
            let Some(x) = a.intersect(b) else { continue };
            let inside = x.w * x.h >= (a.w * a.h).min(b.w * b.h) - 1.0;
            if !inside && x.w > 3.0 && x.h > 3.0 {
                out.push(format!(
                    "buttons or panels at ({:.0},{:.0}) and ({:.0},{:.0}) overlap",
                    a.x, a.y, b.x, b.y
                ));
            }
        }
    }
    out
}

pub fn violations(boxes: &[TextBox], w: f32, h: f32, rows_from: f32) -> Vec<String> {
    let mut out = Vec::new();
    for b in boxes {
        if b.1 < -1.0 || b.2 < -1.0 {
            out.push(format!("{:?} starts outside the window", short(&b.0)));
        }
        if b.2 < rows_from && b.1 + b.3 > w + 1.0 {
            out.push(format!(
                "{:?} runs past the right edge ({:.0} > {w})",
                short(&b.0),
                b.1 + b.3
            ));
        }
    }
    let shown: Vec<&TextBox> = boxes
        .iter()
        .filter(|b| b.1 + b.3 > 0.0 && b.1 < w && b.2 >= 0.0 && b.2 + b.4 <= h)
        .collect();
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[i + 1..] {
            if overlaps(a, b) {
                out.push(format!(
                    "{:?} at ({:.0},{:.0}) overlaps {:?} at ({:.0},{:.0})",
                    short(&a.0),
                    a.1,
                    a.2,
                    short(&b.0),
                    b.1,
                    b.2
                ));
            }
        }
    }
    out
}

fn short(s: &str) -> String {
    s.chars().take(32).collect()
}
