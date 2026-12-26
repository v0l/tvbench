use std::sync::Arc;

mod registry;

use async_trait::async_trait;
use glass_bench_core::focus::Key;
use glass_bench_core::input::{Event, Point};
use glass_bench_render::Gpu;
use tv_app::app::App;
use tv_app::data::Data;
use tv_app::layout::Layout;
use tv_app::nav::Destination;
use tv_app::stage::Stage;
use tv_core::epg::{EpgChannel, EpgEvent, EpgModel};
use tv_core::media::{MediaId, MediaItem, MediaKind};
use tv_core::provider::{
    Browse, Capability, Ctx, Details, DetailsCap, Health, HomeRow, Page, PageRequest, Provider,
    ProviderError, ProviderResult, RowRole, Search, Section,
};
use tv_core::registry::{ProviderEntry, Registry};

const SIZES: [(f32, f32); 6] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (3840.0, 2160.0),
    (390.0, 844.0),
    (412.0, 900.0),
    (2560.0, 1440.0),
];

struct Shelves {
    shelves: usize,
    per: usize,
}

impl Shelves {
    fn item(&self, shelf: usize, i: usize) -> MediaItem {
        let kind = if shelf.is_multiple_of(2) {
            MediaKind::Movie
        } else {
            MediaKind::Show
        };
        let mut m = MediaItem::new(
            MediaId::new("gen", format!("s{shelf}-i{i}")),
            kind,
            format!("Item {shelf} {i}"),
        );
        m.year = Some(2000 + (i as u16 % 20));
        m
    }

    fn shelf(&self, shelf: usize) -> Vec<MediaItem> {
        (0..self.per).map(|i| self.item(shelf, i)).collect()
    }

    fn all(&self) -> Vec<MediaItem> {
        (0..self.shelves).flat_map(|s| self.shelf(s)).collect()
    }
}

fn page(all: Vec<MediaItem>, req: &PageRequest) -> Page<MediaItem> {
    let start: usize = req
        .cursor
        .as_deref()
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let end = (start + req.limit.max(1)).min(all.len());
    Page {
        items: all.get(start..end).unwrap_or(&[]).to_vec(),
        total: Some(all.len()),
        next: (end < all.len()).then(|| end.to_string()),
    }
}

#[async_trait]
impl Provider for Shelves {
    fn id(&self) -> &str {
        "gen"
    }
    fn display_name(&self) -> &str {
        "Generated"
    }
    fn capabilities(&self) -> Vec<Capability> {
        vec![Capability::Browse, Capability::Search, Capability::Details]
    }
    async fn health(&self, _: &Ctx) -> ProviderResult<Health> {
        Ok(Health::Ok)
    }
    fn browse(&self) -> Option<&dyn Browse> {
        Some(self)
    }
    fn search(&self) -> Option<&dyn Search> {
        Some(self)
    }
    fn details(&self) -> Option<&dyn DetailsCap> {
        Some(self)
    }
}

#[async_trait]
impl Browse for Shelves {
    async fn sections(&self, _: &Ctx) -> ProviderResult<Vec<Section>> {
        Ok(Vec::new())
    }
    async fn section_items(
        &self,
        _: &Ctx,
        _: &str,
        req: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        Ok(page(self.all(), &req))
    }
    async fn home_rows(&self, _: &Ctx) -> ProviderResult<Vec<HomeRow>> {
        Ok((0..self.shelves)
            .map(|s| HomeRow {
                id: format!("shelf-{s}"),
                title: format!("Shelf {s}"),
                role: RowRole::Collection,
                kind: MediaKind::Movie,
            })
            .collect())
    }
    async fn row_items(
        &self,
        _: &Ctx,
        row: &str,
        req: PageRequest,
    ) -> ProviderResult<Page<MediaItem>> {
        let s: usize = row
            .strip_prefix("shelf-")
            .and_then(|n| n.parse().ok())
            .ok_or(ProviderError::NotFound)?;
        Ok(page(self.shelf(s), &req))
    }
}

#[async_trait]
impl Search for Shelves {
    async fn search(&self, _: &Ctx, q: &str, req: PageRequest) -> ProviderResult<Page<MediaItem>> {
        let hits = self
            .all()
            .into_iter()
            .filter(|m| m.title.to_lowercase().contains(&q.to_lowercase()))
            .collect();
        Ok(page(hits, &req))
    }
}

#[async_trait]
impl DetailsCap for Shelves {
    async fn details(&self, _: &Ctx, id: &MediaId) -> ProviderResult<Details> {
        let item = self
            .all()
            .into_iter()
            .find(|m| m.id == *id)
            .ok_or(ProviderError::NotFound)?;
        let children = (0..12)
            .map(|e| {
                let mut c = MediaItem::new(
                    MediaId::new("gen", format!("{}-e{e}", id.id)),
                    MediaKind::Episode,
                    format!("Episode {e}"),
                );
                c.parent = Some(id.clone());
                c
            })
            .collect();
        Ok(Details {
            item,
            children,
            similar: Vec::new(),
        })
    }
}

fn shelves_app(shelves: usize, per: usize) -> App {
    let mut r = Registry::new();
    r.add_instance(
        ProviderEntry {
            id: "gen".into(),
            kind: "generated".into(),
            enabled: true,
            name: Some("Generated".into()),
            url: None,
            path: None,
            credentials: None,
            options: Default::default(),
        },
        Arc::new(Shelves { shelves, per }),
    );
    let mut a = App::with_data(Data::new(r));
    a.env.settings.reduced = true;
    a.wait_loaded();
    a
}

fn on(mut a: App, d: Destination) -> App {
    a.open_tab(d.index());
    a.wait_loaded();
    a.settle(0.1);
    a
}

pub(crate) fn frames(a: &mut App, st: &mut Stage, w: f32, h: f32, n: usize) {
    for _ in 0..n {
        st.begin_frame(1.0 / 60.0);
        let _ = a.paint(st, w, h);
        a.step(1.0 / 60.0);
    }
}

#[derive(Clone, Copy, Debug)]
struct Stop {
    row: usize,
    centre: f32,
    top: f32,
    bottom: f32,
}

fn here(a: &App, w: f32, h: f32) -> Option<Stop> {
    let (row, col) = a.focused()?;
    let r = a.slot_rect(row, col)?;
    let lay = Layout::new(w, h, 0);
    Some(Stop {
        row,
        centre: r.center().1 / lay.h,
        top: r.y / lay.h,
        bottom: r.bottom() / lay.h,
    })
}

fn walk(a: &mut App, st: &mut Stage, w: f32, h: f32, key: Key, limit: usize) -> Vec<Stop> {
    let mut out = Vec::new();
    frames(a, st, w, h, 2);
    for _ in 0..limit {
        if a.menu_has_focus() {
            break;
        }
        let Some(s) = here(a, w, h) else { break };
        if out.last().map(|l: &Stop| l.row) != Some(s.row) {
            out.push(s);
        }
        let before = a.focused();
        if key == Key::Down {
            let jitter = (out.len() % 2) as f32;
            a.input(Event::PointerMoved(Point {
                x: w * 0.99 + jitter,
                y: h * 0.99,
            }));
        }
        a.press(key);
        frames(a, st, w, h, 1);
        if a.focused() == before {
            break;
        }
    }
    out
}

fn line(stops: &[Stop]) -> String {
    stops
        .iter()
        .map(|s| format!("r{}:{:.2}", s.row, s.centre))
        .collect::<Vec<_>>()
        .join(" ")
}

fn screen(name: &str) -> App {
    match name {
        "home12" => on(shelves_app(12, 20), Destination::Home),
        "home25" => on(shelves_app(25, 20), Destination::Home),
        "home100" => on(shelves_app(100, 30), Destination::Home),
        "library_big" => on(shelves_app(100, 50), Destination::Library),
        "movies_big" => on(shelves_app(100, 50), Destination::Movies),
        "home3" => on(shelves_app(3, 20), Destination::Home),
        "movies" => on(shelves_app(12, 20), Destination::Movies),
        "shows" => on(shelves_app(12, 20), Destination::Shows),
        "library" => on(shelves_app(12, 20), Destination::Library),
        "settings" => on(shelves_app(3, 20), Destination::Settings),
        "settings_long" => {
            let mut a = on(shelves_app(3, 20), Destination::Settings);
            let cats = a.settings_view().unwrap().categories().to_vec();
            let mut best = (0, cats[0]);
            for c in cats {
                if a.open_settings(&tv_app::settings_rows::category_slug(c)) {
                    a.press(Key::Right);
                    if a.settings_rows() > best.0 {
                        best = (a.settings_rows(), c);
                    }
                }
            }
            assert!(a.open_settings(&tv_app::settings_rows::category_slug(best.1)));
            a.press(Key::Right);
            a.settle(0.1);
            a
        }
        "live_list" | "live_grid" | "live_list545" | "live_grid545" => {
            let mut a = shelves_app(3, 20);
            let n = if name.ends_with("545") { 545 } else { 60 };
            a.open_live_with_model(EpgModel::new(channels(n), T0 + 600, 3 * 3600));
            if name.starts_with("live_list") {
                a.live_view_mut().unwrap().force_list = true;
            }
            a.settle(0.1);
            a
        }
        "search" => {
            let mut a = on(shelves_app(12, 20), Destination::Search);
            a.type_text("item");
            a.wait_loaded();
            a.settle(0.1);
            a
        }
        _ => {
            let mut a = on(shelves_app(3, 20), Destination::Home);
            let id = if name == "details_short" {
                "s0-i0"
            } else {
                "s1-i0"
            };
            a.open_details(&MediaId::new("gen", id));
            a.wait_loaded();
            a.settle(0.1);
            a
        }
    }
}

const T0: i64 = 1_800_000_000;

fn channels(n: usize) -> Vec<EpgChannel> {
    (1..=n)
        .map(|i| {
            let mut c = EpgChannel::new(
                MediaId::new("gen", format!("channel-{i}")),
                i as u32,
                &format!("Channel {i}"),
            );
            c.events.push(EpgEvent::new(
                T0 - 3600,
                T0 + 3 * 3600,
                &format!("Programme {i}"),
            ));
            c.guide_loaded = true;
            c
        })
        .collect()
}

const SCREENS: [&str; 18] = [
    "home100",
    "library_big",
    "movies_big",
    "live_list545",
    "live_grid545",
    "home12",
    "home25",
    "home3",
    "movies",
    "shows",
    "library",
    "settings",
    "settings_long",
    "live_list",
    "live_grid",
    "search",
    "details",
    "details_short",
];

#[test]
fn measure_every_row_down_and_up() {
    if std::env::var("SCROLL_TABLE").is_err() {
        return;
    }
    for (w, h) in SIZES {
        let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        for name in SCREENS {
            let mut a = screen(name);
            let down = walk(&mut a, &mut st, w, h, Key::Down, 200);
            let up = walk(&mut a, &mut st, w, h, Key::Up, 200);
            println!("TABLE {w}x{h} {name} down {}", line(&down));
            println!("TABLE {w}x{h} {name} up   {}", line(&up));
        }
    }
}

fn steady_line(stops: &[Stop]) -> Option<(usize, f32)> {
    stops
        .windows(2)
        .position(|p| (p[0].centre - p[1].centre).abs() < 0.01)
        .map(|i| (i, stops[i].centre))
}

fn line_tolerance(name: &str) -> Result<f32, &'static str> {
    match name {
        "settings" => Err("the shortest settings page fits the view and never scrolls"),
        "details" | "details_short" => {
            Err("only the rail row scrolls, it is held to the line on its own")
        }
        "settings_long" | "search" => Ok(0.05),
        "library" | "movies" | "shows" | "library_big" | "movies_big" => Ok(0.07),
        _ => Ok(0.03),
    }
}

fn check(name: &str, w: f32, h: f32, down: &[Stop], up: &[Stop]) {
    let anchor = tv_core::scroll::ANCHOR;
    let at = |s: &Stop| {
        format!(
            "{name} {w}x{h} row {}: centre {:.2} (down {})",
            s.row,
            s.centre,
            line(down)
        )
    };
    for s in down.iter().chain(up) {
        assert!(
            s.top >= -0.01 && s.bottom <= 1.01,
            "{} outside the view",
            at(s)
        );
    }
    for u in up {
        let Some(d) = down.iter().find(|d| d.row == u.row) else {
            continue;
        };
        assert!(
            (u.centre - d.centre).abs() < 0.03,
            "{} differs going up: {:.2}",
            at(d),
            u.centre
        );
    }
    if let Some((from, centre)) = steady_line(down) {
        for s in &down[from..] {
            assert!(
                (s.centre - centre).abs() < 0.03,
                "{} leaves the line at {centre:.2}",
                at(s)
            );
        }
    }
    if name.starts_with("details") && w >= 1280.0 {
        let last = down.last().unwrap();
        assert!(
            (last.centre - anchor).abs() <= 0.03,
            "{} the details rail is off the line",
            at(last)
        );
    }
    if let Ok(cap) = line_tolerance(name) {
        let Some((from, centre)) = steady_line(down) else {
            assert!(
                name == "settings_long",
                "{name} {w}x{h}: no steady line (down {})",
                line(down)
            );
            return;
        };
        let half_row = (down[from].bottom - down[from].top) / 2.0;
        let tol = cap.min(half_row + 0.003);
        assert!(
            (centre - anchor).abs() <= tol,
            "{name} {w}x{h}: line at {centre:.2}, want {anchor} within {tol}"
        );
    }
    if name.starts_with("home") {
        for s in down.iter().chain(up).filter(|s| s.row >= 2) {
            assert!(
                s.centre < 0.6,
                "{} the focused rail sits at the bottom",
                at(s)
            );
        }
        let last = down.last().unwrap();
        assert!(
            (last.centre - anchor).abs() < 0.03,
            "{} the last shelf sits low",
            at(last)
        );
    }
}

#[test]
fn write_stills_of_home_after_two_and_five_downs() {
    let dir = std::env::var("SCROLL_STILLS").unwrap_or_default();
    if dir.is_empty() {
        return;
    }
    let (w, h) = (2560.0, 1440.0);
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    let mut a = screen("home12");
    frames(&mut a, &mut st, w, h, 30);
    for n in 1..=5 {
        a.press(Key::Down);
        frames(&mut a, &mut st, w, h, 60);
        if n == 2 || n == 5 {
            let p = a.paint(&mut st, w, h);
            st.r.render(&p).unwrap();
            let (fw, fh, rgba) = st.r.read_rgba().unwrap();
            let path = std::path::Path::new(&dir).join(format!("home_{w}x{h}_down{n}.png"));
            glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
        }
    }
}

#[test]
fn write_stills_of_the_last_home_shelf() {
    let dir = std::env::var("SCROLL_STILLS").unwrap_or_default();
    if dir.is_empty() {
        return;
    }
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (390.0, 844.0)] {
        let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
        let mut a = screen("home12");
        walk(&mut a, &mut st, w, h, Key::Down, 120);
        frames(&mut a, &mut st, w, h, 2);
        let p = a.paint(&mut st, w, h);
        st.r.render(&p).unwrap();
        let (fw, fh, rgba) = st.r.read_rgba().unwrap();
        let path = std::path::Path::new(&dir).join(format!("home_last_{w}x{h}.png"));
        glass_bench_render::image_out::write_png(&path, fw, fh, &rgba).unwrap();
    }
}

#[test]
fn every_registered_destination_is_walked_on_the_line() {
    fn walked(d: Destination) -> &'static [&'static str] {
        match d {
            Destination::Search => &["search"],
            Destination::Home => &["home12", "home100"],
            Destination::Movies => &["movies", "movies_big"],
            Destination::Shows => &["shows"],
            Destination::Library => &["library", "library_big"],
            Destination::Live => &["live_list545", "live_grid545"],
            Destination::Settings => &["settings", "settings_long"],
        }
    }
    let table: Vec<(String, &str)> = Destination::ALL
        .iter()
        .flat_map(|d| walked(*d).iter().map(move |n| (d.name().to_string(), *n)))
        .collect();
    for (d, name) in &table {
        assert!(SCREENS.contains(name), "{d}: {name} is not in the walk");
    }
    let members = Destination::ALL.iter().map(|d| d.name().to_string());
    let covered = table.iter().map(|(d, _)| d.clone());
    let n = registry::assert_covered("scroll walk destinations", members, covered);
    assert_eq!(n, 7);
    assert!(SCREENS.contains(&"details"));
}

const LONG_LISTS: usize = 5;

fn conform(w: f32, h: f32, screens: &[&str]) {
    let mut st = Stage::with_gpu(Arc::new(Gpu::headless().unwrap())).unwrap();
    for name in screens {
        let mut a = screen(name);
        let down = walk(&mut a, &mut st, w, h, Key::Down, 120);
        let up = walk(&mut a, &mut st, w, h, Key::Up, 120);
        assert!(down.len() >= 2, "{name} {w}x{h}: {}", line(&down));
        check(name, w, h, &down, &up);
    }
}

macro_rules! walked_at {
    ($at:ident, $size:expr, $($long:ident $screen:literal),+) => {
        mod $at {
            use super::*;

            $(
                #[test]
                fn $long() {
                    let (w, h) = SIZES[$size];
                    conform(w, h, &SCREENS[$screen..=$screen]);
                }
            )+

            #[test]
            fn every_row_reaches_the_anchor_line_down_to_the_last() {
                let (w, h) = SIZES[$size];
                conform(w, h, &SCREENS[LONG_LISTS..]);
            }

            const _: () = assert!([$($screen),+].len() == LONG_LISTS);
        }
    };
}

macro_rules! walked_at_each_size {
    ($($at:ident $size:literal),+) => {
        $(
            walked_at!(
                $at,
                $size,
                home100_reaches_the_anchor_line 0,
                library_big_reaches_the_anchor_line 1,
                movies_big_reaches_the_anchor_line 2,
                live_list545_reaches_the_anchor_line 3,
                live_grid545_reaches_the_anchor_line 4
            );
        )+
        const _: () = assert!([$($size),+].len() == SIZES.len());
    };
}

walked_at_each_size!(
    at_1280x720 0,
    at_1920x1080 1,
    at_3840x2160 2,
    at_390x844 3,
    at_412x900 4,
    at_2560x1440 5
);
