use std::collections::HashMap;

use tv_core::demo::Demo;
use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::{Color, Rect};
use tv_core::media::{MediaItem, MediaKind};
use tv_core::motion::{self, Crossfade, Ease, Spring, Tween, curve, spring_cfg, time};
use tv_core::provider::{Ctx, PageRequest, Provider};
use tv_render::{Painter, TextAlign, TextStyle};

use crate::art;
use crate::stage::{Stage, backdrop_seed, has_poster, poster_seed};

pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;

pub const INK: Color = Color::new(0.043, 0.063, 0.086, 1.0);
pub const PAPER: Color = Color::new(0.953, 0.933, 0.902, 1.0);
pub const TABS: [&str; 6] = ["Search", "Home", "Movies", "Shows", "Library", "Settings"];

pub fn paper(a: f32) -> Color {
    PAPER.alpha(a)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    A,
    B,
    C,
}

pub struct RowData {
    pub title: String,
    pub wide: bool,
    pub items: Vec<MediaItem>,
}

pub fn load_rows() -> Vec<RowData> {
    let demo = Demo::new();
    let p: &dyn Provider = &demo;
    let b = p.browse().unwrap();
    let ctx = Ctx::default();
    let get = |id: &str| {
        pollster::block_on(b.row_items(&ctx, id, PageRequest::first(30)))
            .unwrap()
            .items
    };
    let mut movies = get("movies");
    let mut stripped = movies[3].clone();
    stripped.artwork.clear();
    stripped.title = "Paper Harbour".into();
    movies[3] = stripped;
    let mut cont = get("continue");
    let next = get("next_up");
    cont.extend(next);
    let mut more = get("shows");
    more.extend(get("anime"));
    more.extend(get("music"));
    vec![
        RowData {
            title: "Continue watching".into(),
            wide: true,
            items: cont,
        },
        RowData {
            title: "Movies".into(),
            wide: false,
            items: movies,
        },
        RowData {
            title: "Shows, anime and music".into(),
            wide: false,
            items: more,
        },
    ]
}

pub struct Proto {
    pub layout: Layout,
    pub rows: Vec<RowData>,
    pub grid: FocusGrid,
    springs: HashMap<(usize, usize), Spring>,
    shine: HashMap<(usize, usize), f32>,
    xscroll: Vec<Tween>,
    yscroll: Tween,
    pub cross: Crossfade,
    pub t: f32,
    pub reduced: bool,
    last_hero: Option<u64>,
}

fn tab_row() -> RowSpec {
    RowSpec::bar(TABS.len())
}

impl Proto {
    pub fn new(layout: Layout) -> Proto {
        let rows = load_rows();
        let specs = match layout {
            Layout::A => {
                let mut v = vec![tab_row(), RowSpec::strip(2)];
                v.extend(rows.iter().map(|r| RowSpec::strip(r.items.len())));
                v
            }
            Layout::B => {
                let n: usize = rows[0].items.len() + rows[1].items.len();
                vec![tab_row(), RowSpec::strip(n)]
            }
            Layout::C => {
                let n: usize = rows[1].items.len() + rows[2].items.len();
                let mut v = Vec::new();
                for chunk in 0..n.div_ceil(GRID_COLS) {
                    v.push(RowSpec::strip((n - chunk * GRID_COLS).min(GRID_COLS)));
                }
                v
            }
        };
        let mut grid = FocusGrid::new(specs);
        match layout {
            Layout::A => grid.set_focus(1, 0),
            Layout::B => grid.set_focus(1, 0),
            Layout::C => grid.set_focus(0, 0),
        }
        let n = grid.row_count();
        let mut p = Proto {
            layout,
            rows,
            grid,
            springs: HashMap::new(),
            shine: HashMap::new(),
            xscroll: (0..n).map(|_| Tween::new(0.0)).collect(),
            yscroll: Tween::new(0.0),
            cross: Crossfade::new(),
            t: 0.0,
            reduced: false,
            last_hero: None,
        };
        p.sync_focus(true);
        p
    }

    fn flat_b(&self) -> Vec<&MediaItem> {
        self.rows[0]
            .items
            .iter()
            .chain(self.rows[1].items.iter())
            .collect()
    }

    fn flat_c(&self) -> Vec<&MediaItem> {
        self.rows[1]
            .items
            .iter()
            .chain(self.rows[2].items.iter())
            .collect()
    }

    pub fn item_at(&self, row: usize, col: usize) -> Option<&MediaItem> {
        match self.layout {
            Layout::A => {
                if row < 2 {
                    None
                } else {
                    self.rows.get(row - 2)?.items.get(col)
                }
            }
            Layout::B => {
                if row < 1 {
                    None
                } else {
                    self.flat_b().get(col).copied()
                }
            }
            Layout::C => self.flat_c().get(row * GRID_COLS + col).copied(),
        }
    }

    pub fn hero(&self) -> &MediaItem {
        let f = self.grid.focus();
        if let Some(i) = self.item_at(f.row, f.col) {
            return i;
        }
        match self.layout {
            Layout::A => {
                &self.rows[0].items[self.grid.remembered(2).min(self.rows[0].items.len() - 1)]
            }
            Layout::B => self.flat_b()[self.grid.remembered(1)],
            Layout::C => self.flat_c()[0],
        }
    }

    fn sync_focus(&mut self, snap: bool) {
        let f = self.grid.focus();
        for r in 0..self.grid.row_count() {
            for c in 0..self.grid.rows()[r].len {
                let on = r == f.row && c == f.col;
                let key = (r, c);
                let s = self
                    .springs
                    .entry(key)
                    .or_insert_with(|| Spring::new(0.0, spring_cfg::FOCUS_SCALE));
                s.set_target(if on { 1.0 } else { 0.0 });
                if snap {
                    s.snap(if on { 1.0 } else { 0.0 });
                }
            }
        }
        let seed = backdrop_seed(self.hero());
        if self.last_hero != Some(seed) {
            self.last_hero = Some(seed);
            self.cross.show(seed, self.reduced);
        }
        let dur = if self.reduced { 0.0 } else { time::SCROLL };
        for r in 0..self.grid.row_count() {
            let spec_len = self.grid.rows()[r].len;
            let target = self.x_target(r, spec_len);
            let mut tw = self.xscroll[r];
            if tw.target() != target {
                tw.retarget(target, dur, curve::SCROLL);
                if snap {
                    tw.snap(target);
                }
                self.xscroll[r] = tw;
            }
        }
        let yt = self.y_target();
        if self.yscroll.target() != yt {
            self.yscroll.retarget(yt, dur, curve::SCROLL);
            if snap {
                self.yscroll.snap(yt);
            }
        }
    }

    fn x_target(&self, row: usize, len: usize) -> f32 {
        let col = self.grid.remembered(row) as f32;
        match self.layout {
            Layout::A => {
                if row < 2 {
                    return 0.0;
                }
                let wide = self.rows[row - 2].wide;
                let pitch = if wide { 392.0 } else { 232.0 };
                let visible = 1920.0 - 96.0 * 2.0;
                (col * pitch).min((len as f32 * pitch - 24.0 - visible).max(0.0))
            }
            Layout::B => {
                if row < 1 {
                    return 0.0;
                }
                let pitch = 370.0;
                let visible = 1920.0 - 96.0 * 2.0 - 64.0;
                ((col - 1.0).max(0.0) * pitch).min((len as f32 * pitch - 32.0 - visible).max(0.0))
            }
            Layout::C => 0.0,
        }
    }

    fn y_target(&self) -> f32 {
        let r = self.grid.focus().row;
        match self.layout {
            Layout::A => {
                if r >= 3 {
                    (r - 2) as f32 * A_ROW_PITCH
                } else {
                    0.0
                }
            }
            Layout::B => 0.0,
            Layout::C => (r.saturating_sub(1)) as f32 * C_PITCH,
        }
    }

    pub fn press(&mut self, key: Key) -> Action {
        let before = self.grid.focus();
        let a = self.grid.press(key);
        if a == Action::Moved {
            let f = self.grid.focus();
            if f != before {
                self.shine.insert((f.row, f.col), 0.0);
            }
            self.sync_focus(false);
        }
        a
    }

    pub fn step(&mut self, dt: f32) {
        self.t += dt;
        for s in self.springs.values_mut() {
            if self.reduced {
                let tgt = s.target;
                s.snap(tgt);
            } else {
                s.step(dt);
            }
        }
        for t in &mut self.xscroll {
            t.step(dt);
        }
        self.yscroll.step(dt);
        self.cross.step(dt);
        for v in self.shine.values_mut() {
            *v += dt;
        }
        self.shine.retain(|_, v| *v < time::SHINE + 0.5);
    }

    pub fn settle(&mut self, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            self.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }

    fn focus_amt(&self, r: usize, c: usize) -> f32 {
        self.springs.get(&(r, c)).map(|s| s.value).unwrap_or(0.0)
    }

    fn shine_at(&self, r: usize, c: usize) -> Option<f32> {
        if self.reduced {
            return None;
        }
        let e = *self.shine.get(&(r, c))?;
        let d = time::SHINE;
        if e < 0.12 || e > d + 0.12 {
            return None;
        }
        Some(curve::SCREEN.at(((e - 0.12) / d).clamp(0.0, 1.0)))
    }

    pub fn paint(&mut self, st: &mut Stage, w: f32, h: f32) -> Painter {
        let mut p = Painter::new(w, h);
        p.push_scale_about(0.0, 0.0, w / W);
        match self.layout {
            Layout::A => self.paint_a(st, &mut p),
            Layout::B => self.paint_b(st, &mut p),
            Layout::C => self.paint_c(st, &mut p),
        }
        p.pop_transform();
        p
    }

    fn drift(&self) -> (f32, f32) {
        if self.reduced {
            (0.0, 0.0)
        } else {
            motion::slow_drift(self.t, 38.0, 16.0)
        }
    }

    fn backdrops(&self, st: &mut Stage, p: &mut Painter, rect: Rect, tint: Color) -> Color {
        let (dx, dy) = self.drift();
        let mix = self.cross.mix();
        let mut accent = Color::new(0.5, 0.6, 0.9, 1.0);
        p.fill(rect, 0.0, INK);
        p.push_clip(rect);
        p.push_scale_about(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, 1.07);
        p.push_translate(dx, dy);
        let mut draw = |p: &mut Painter, seed: u64, a: f32| {
            let (tex, acc) = st.backdrop(seed);
            p.image(tex, rect, 0.0, Rect::new(0.0, 0.0, 1.0, 1.0), tint.alpha(a));
            acc
        };
        match (self.cross.from, self.cross.to) {
            (Some(f), Some(t)) => {
                draw(p, f, 1.0);
                accent = draw(p, t, mix);
                let (_, fa) = st.backdrop(f);
                accent = fa.mix(accent, mix);
            }
            (_, Some(t)) => {
                accent = draw(p, t, 1.0);
            }
            _ => {}
        }
        p.pop_transform();
        p.pop_transform();
        p.pop_clip();
        accent
    }

    fn glass(&self, p: &mut Painter, rect: Rect, radius: f32, dark: f32) {
        p.blurred_backdrop(rect, radius, 1.0);
        p.fill(rect, radius, INK.alpha(dark));
        p.fill(rect, radius, paper(0.055));
        p.ring(rect, radius, 1.5, paper(0.16));
    }

    fn blur_ramp(&self, p: &mut Painter, rect: Rect, bands: usize) {
        let bh = rect.h / bands as f32;
        for i in 0..bands {
            let t = (i + 1) as f32 / bands as f32;
            let a = t * t * (3.0 - 2.0 * t);
            p.blurred_backdrop(
                Rect::new(rect.x, rect.y + bh * i as f32, rect.w, bh + 0.5),
                0.0,
                a,
            );
        }
    }

    fn clock(&self, p: &mut Painter, x_right: f32, y: f32) {
        let s = TextStyle::new(30.0, 500, paper(0.75))
            .align(TextAlign::Right)
            .width(200.0);
        p.text(x_right - 200.0, y, "21:40", s);
    }

    fn tab_bar(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        x: f32,
        y: f32,
        pill_h: f32,
        selected: usize,
    ) {
        let focus = self.grid.focus();
        let mut cx = x;
        for (i, name) in TABS.iter().enumerate() {
            let style = TextStyle::new(30.0, 500, paper(0.86));
            let tw = st.r.measure_text(name, &style).width;
            let w = tw + 64.0;
            let rect = Rect::new(cx, y, w, pill_h);
            let on = focus.row == 0 && focus.col == i;
            let f = self.focus_amt(0, i);
            if on || f > 0.02 {
                p.push_scale_about(rect.x + w * 0.5, rect.y + pill_h * 0.5, 1.0 + 0.08 * f);
                p.glow(rect, pill_h * 0.5, 36.0, paper(0.30 * f));
                p.fill(rect, pill_h * 0.5, paper(0.96).fade(f.min(1.0)));
                p.text(
                    rect.x + 32.0,
                    rect.y + (pill_h - 30.0 * 1.25) * 0.5,
                    name,
                    TextStyle::new(30.0, 700, INK.alpha(f.min(1.0))).width(tw + 4.0),
                );
                p.pop_transform();
            }
            if !on || f < 0.98 {
                let a = 1.0 - f.min(1.0);
                let sel = i == selected;
                if sel {
                    p.fill(rect, pill_h * 0.5, paper(0.14 * a));
                }
                p.text(
                    rect.x + 32.0,
                    rect.y + (pill_h - 30.0 * 1.25) * 0.5,
                    name,
                    TextStyle::new(
                        30.0,
                        if sel { 700 } else { 500 },
                        paper((if sel { 0.98_f32 } else { 0.7 }) * a),
                    )
                    .width(tw + 4.0),
                );
            }
            cx += w + 12.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn button(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        label: &str,
        x: f32,
        y: f32,
        row: usize,
        col: usize,
        primary: bool,
        accent: Color,
    ) -> f32 {
        let style = TextStyle::new(32.0, 700, INK);
        let tw = st.r.measure_text(label, &style).width;
        let w = tw + 96.0;
        let hgt = 88.0;
        let rect = Rect::new(x, y, w, hgt);
        let f = self.focus_amt(row, col).clamp(0.0, 1.2);
        p.push_scale_about(x + w * 0.5, y + hgt * 0.5, 1.0 + 0.07 * f);
        if f > 0.02 {
            p.glow(rect, hgt * 0.5, 50.0, accent.alpha(0.55 * f.min(1.0)));
            p.shadow(
                rect,
                hgt * 0.5,
                40.0,
                Color::BLACK.alpha(0.45 * f.min(1.0)),
                0.0,
                10.0,
            );
        }
        if primary || f > 0.02 {
            let base = if primary { paper(0.16) } else { paper(0.0) };
            p.fill(rect, hgt * 0.5, base);
            p.fill(rect, hgt * 0.5, paper(0.96).fade(f.min(1.0)));
        } else {
            p.fill(rect, hgt * 0.5, paper(0.12));
        }
        if !primary {
            p.ring(rect, hgt * 0.5, 1.5, paper(0.2 * (1.0 - f.min(1.0))));
        }
        let c = paper(0.95).mix(INK, f.min(1.0));
        p.text(
            x + 48.0,
            y + (hgt - 32.0 * 1.25) * 0.5,
            label,
            TextStyle::new(32.0, 700, c).width(tw + 4.0),
        );
        if let Some(s) = self.shine_at(row, col) {
            p.shine(rect, hgt * 0.5, s, paper(0.35));
        }
        p.pop_transform();
        w
    }

    #[allow(clippy::too_many_arguments)]
    fn card(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        item: &MediaItem,
        rect: Rect,
        row: usize,
        col: usize,
        dim: f32,
        title_below: bool,
    ) {
        let f = self.focus_amt(row, col).clamp(0.0, 1.25);
        let fc = f.min(1.0);
        let radius = 20.0;
        let seed = poster_seed(item);
        let (tex, accent) = st.poster(seed);
        let (cx, cy) = rect.center();
        p.push_scale_about(cx, cy, 1.0 + 0.11 * f);
        if fc > 0.02 {
            p.shadow(
                rect,
                radius,
                30.0 + 70.0 * fc,
                Color::BLACK.alpha(0.55 * fc),
                0.0,
                10.0 + 26.0 * fc,
            );
            p.glow(
                rect.inflate(2.0),
                radius,
                40.0 + 36.0 * fc,
                accent.alpha(0.55 * fc),
            );
        } else {
            p.shadow(rect, radius, 22.0, Color::BLACK.alpha(0.35), 0.0, 8.0);
        }
        let (dx, dy) = self.drift();
        if has_poster(item) {
            let par = 0.028 * fc;
            let ux = 0.03 + par * (dx / 16.0) * 0.5;
            let uy = 0.03 + par * (dy / 16.0) * 0.5;
            let wide = rect.w > rect.h;
            let uv = if wide {
                Rect::new(
                    ux,
                    0.22 + uy * 0.2,
                    0.94,
                    0.94 * rect.h / rect.w * (240.0 / 360.0) * 1.0,
                )
            } else {
                Rect::new(ux, uy, 0.94, 0.94)
            };
            p.image(tex, rect, radius, uv, Color::WHITE);
        } else {
            let (a, b) = art::placeholder_colors(seed);
            p.gradient(rect, radius, a, b, 160.0);
            let initial: String = item
                .title
                .chars()
                .next()
                .map(|c| c.to_string())
                .unwrap_or_default();
            p.text(
                rect.x,
                rect.y + rect.h * 0.28,
                &initial,
                TextStyle::new(rect.h * 0.34, 700, paper(0.22))
                    .width(rect.w)
                    .align(TextAlign::Center),
            );
        }
        if dim > 0.0 {
            p.fill(rect, radius, INK.alpha(dim * (1.0 - fc)));
        }
        if let Some(pr) = item.progress() {
            let bar = Rect::new(rect.x + 18.0, rect.bottom() - 26.0, rect.w - 36.0, 8.0);
            p.gradient(
                Rect::new(rect.x, rect.bottom() - 90.0, rect.w, 90.0),
                radius,
                INK.alpha(0.0),
                INK.alpha(0.7),
                180.0,
            );
            p.fill(bar, 4.0, paper(0.25));
            p.fill(Rect::new(bar.x, bar.y, bar.w * pr, bar.h), 4.0, paper(0.95));
        }
        if let Some(tag) = self.tag(item) {
            let style = TextStyle::new(22.0, 700, paper(0.95));
            let tw = st.r.measure_text(&tag, &style).width;
            let chip = Rect::new(rect.x + 14.0, rect.y + 14.0, tw + 28.0, 40.0);
            p.fill(chip, 20.0, INK.alpha(0.55));
            p.ring(chip, 20.0, 1.0, paper(0.2));
            p.text(chip.x + 14.0, chip.y + 7.0, &tag, style.width(tw + 4.0));
        }
        if fc > 0.02 {
            p.ring(rect, radius, 4.0, paper(0.95 * fc));
        }
        if let Some(s) = self.shine_at(row, col) {
            p.shine(rect, radius, s, paper(0.34));
        }
        if title_below {
            let a = 0.62 + 0.38 * fc;
            let style = TextStyle::new(26.0, if fc > 0.5 { 700 } else { 500 }, paper(a))
                .width(rect.w)
                .lines(1);
            p.text(
                rect.x + 2.0,
                rect.bottom() + 20.0 + 8.0 * fc,
                &item.title,
                style,
            );
        }
        p.pop_transform();
    }

    fn tag(&self, item: &MediaItem) -> Option<String> {
        match item.kind {
            MediaKind::Anime => Some(format!("{} episodes", item.child_count.unwrap_or(0))),
            MediaKind::Show => item.next_up.clone().map(|n| format!("Next {n}")),
            MediaKind::Album => Some(format!("{} tracks", item.child_count.unwrap_or(0))),
            MediaKind::Movie => item.runtime_secs.map(|r| format!("{} min", r / 60)),
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn hero_text(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        x: f32,
        y: f32,
        width: f32,
        alpha: f32,
        title_size: f32,
        overview_lines: usize,
    ) -> f32 {
        let item = self.hero();
        let mut y = y;
        p.push_alpha(alpha);
        let title = TextStyle::new(title_size, 700, PAPER)
            .width(width)
            .lines(2)
            .leading(1.05);
        let m = st.r.measure_text(&item.title, &title);
        p.text(x, y, &item.title, title);
        y += m.height + 22.0;
        let mut meta = item.meta_line();
        if let Some(sub) = &item.next_up {
            meta = format!("Next up {sub}   {meta}");
        }
        p.text(
            x,
            y,
            &meta,
            TextStyle::new(28.0, 500, paper(0.8)).width(width),
        );
        y += 28.0 * 1.25 + 14.0;
        if let Some(o) = &item.overview {
            let style = TextStyle::new(30.0, 400, paper(0.78))
                .width(width.min(820.0))
                .lines(overview_lines)
                .leading(1.35);
            let m = st.r.measure_text(o, &style);
            p.text(x, y, o, style);
            y += m.height;
        }
        p.pop_alpha();
        y
    }

    fn paint_a(&mut self, st: &mut Stage, p: &mut Painter) {
        let accent = self.backdrops(st, p, Rect::new(0.0, 0.0, W, H), Color::WHITE);
        p.snapshot_backdrop();
        let y = self.yscroll.value();
        let hero_a = (1.0 - y / A_ROW_PITCH).clamp(0.0, 1.0);
        self.blur_ramp(p, Rect::new(0.0, 470.0, W, 300.0), 40);
        p.fill(
            Rect::new(0.0, 770.0, W, 310.0),
            0.0,
            Color::WHITE.alpha(0.0),
        );
        p.blurred_backdrop(Rect::new(0.0, 770.0, W, 310.0), 0.0, 1.0);
        let dim = 0.35 + 0.35 * (1.0 - hero_a);
        p.gradient(
            Rect::new(0.0, 0.0, 1180.0, H),
            0.0,
            INK.alpha(0.88),
            INK.alpha(0.0),
            90.0,
        );
        p.gradient(
            Rect::new(0.0, 420.0, W, 660.0),
            0.0,
            INK.alpha(0.0),
            INK.alpha(0.55 + dim * 0.4),
            180.0,
        );
        p.gradient(
            Rect::new(0.0, 0.0, W, 220.0),
            0.0,
            INK.alpha(0.55),
            INK.alpha(0.0),
            180.0,
        );

        self.glass(p, Rect::new(96.0, 44.0, 1180.0, 88.0), 44.0, 0.15);
        self.tab_bar(st, p, 110.0, 48.0, 80.0, 1);
        self.clock(p, W - 96.0, 70.0);

        let end = self.hero_text(st, p, 96.0, 230.0, 1000.0, hero_a, 88.0, 3);
        let by = end.max(500.0) + 26.0;
        p.push_alpha(hero_a);
        let w1 = self.button(st, p, "Play", 96.0, by.min(560.0), 1, 0, true, accent);
        self.button(
            st,
            p,
            "More info",
            96.0 + w1 + 20.0,
            by.min(560.0),
            1,
            1,
            false,
            accent,
        );
        p.pop_alpha();

        let base_y = 700.0 - y;
        for (ri, rd) in self.rows.iter().enumerate() {
            let grid_row = ri + 2;
            let ry = base_y + ri as f32 * A_ROW_PITCH;
            if ry > H + 40.0 || ry < -A_ROW_PITCH {
                continue;
            }
            let rf = self.grid.focus().row == grid_row;
            p.text(
                96.0,
                ry - 56.0,
                &rd.title,
                TextStyle::new(34.0, 700, paper(if rf { 1.0 } else { 0.72 })).width(900.0),
            );
            let (cw, ch, pitch) = if rd.wide {
                (368.0, 207.0, 392.0)
            } else {
                (208.0, 312.0, 232.0)
            };
            let sx = self.xscroll[grid_row].value();
            p.push_clip(Rect::new(0.0, ry - 70.0, W, A_ROW_PITCH + 60.0));
            for (ci, item) in rd.items.iter().enumerate() {
                let x = 96.0 + ci as f32 * pitch - sx;
                if x > W + 40.0 || x + cw < -40.0 {
                    continue;
                }
                let rect = Rect::new(x, ry, cw, ch);
                self.card(st, p, item, rect, grid_row, ci, 0.3, true);
            }
            p.pop_clip();
        }
    }

    fn paint_b(&mut self, st: &mut Stage, p: &mut Painter) {
        let accent = self.backdrops(st, p, Rect::new(0.0, 0.0, W, H), Color::WHITE);
        p.snapshot_backdrop();
        p.gradient(
            Rect::new(0.0, 0.0, W, H),
            0.0,
            INK.alpha(0.0),
            INK.alpha(0.78),
            180.0,
        );
        p.gradient(
            Rect::new(0.0, 0.0, 1300.0, H),
            0.0,
            INK.alpha(0.55),
            INK.alpha(0.0),
            90.0,
        );

        self.glass(
            p,
            Rect::new(W - 96.0 - 1100.0, 44.0, 1100.0, 88.0),
            44.0,
            0.2,
        );
        self.tab_bar(st, p, W - 96.0 - 1090.0, 48.0, 80.0, 1);
        p.text(
            96.0,
            66.0,
            "tvbench",
            TextStyle::new(36.0, 700, paper(0.92)),
        );

        self.hero_text(st, p, 96.0, 340.0, 1100.0, 1.0, 104.0, 2);

        let dock = Rect::new(64.0, 722.0, W - 128.0, 306.0);
        self.glass(p, dock, 44.0, 0.28);
        let items: Vec<MediaItem> = self.flat_b().into_iter().cloned().collect();
        let sx = self.xscroll[1].value();
        p.push_clip(Rect::new(dock.x, 0.0, dock.w, H));
        for (ci, item) in items.iter().enumerate() {
            let x = dock.x + 40.0 + ci as f32 * 370.0 - sx;
            if x > W + 60.0 || x < -400.0 {
                continue;
            }
            let rect = Rect::new(x, 758.0, 338.0, 190.0);
            self.card(st, p, item, rect, 1, ci, 0.35, true);
        }
        p.pop_clip();
        let r = self.hero();
        let _ = (r, accent);
    }

    fn paint_c(&mut self, st: &mut Stage, p: &mut Painter) {
        let accent = self.backdrops(st, p, Rect::new(0.0, 0.0, W, H), Color::WHITE);
        p.snapshot_backdrop();
        p.blurred_backdrop(Rect::new(0.0, 0.0, W, H), 0.0, 1.0);
        p.fill(Rect::new(0.0, 0.0, W, H), 0.0, INK.alpha(0.55));
        p.radial(
            Rect::new(300.0, 100.0, 1400.0, 1100.0),
            0.0,
            accent.alpha(0.16),
            accent.alpha(0.0),
        );

        let rail = Rect::new(48.0, 48.0, 264.0, 984.0);
        self.glass(p, rail, 44.0, 0.22);
        p.text(
            88.0,
            82.0,
            "tvbench",
            TextStyle::new(34.0, 700, paper(0.95)),
        );
        for (i, name) in TABS.iter().enumerate() {
            let ry = 190.0 + i as f32 * 84.0;
            let sel = i == 2;
            let item = Rect::new(68.0, ry, 224.0, 68.0);
            if sel {
                p.fill(item, 34.0, paper(0.14));
                p.fill(Rect::new(68.0, ry + 18.0, 6.0, 32.0), 3.0, paper(0.95));
            }
            p.fill(
                Rect::new(92.0, ry + 20.0, 28.0, 28.0),
                9.0,
                paper(if sel { 0.95 } else { 0.35 }),
            );
            p.text(
                136.0,
                ry + 17.0,
                name,
                TextStyle::new(
                    30.0,
                    if sel { 700 } else { 500 },
                    paper(if sel { 1.0 } else { 0.7 }),
                )
                .width(150.0),
            );
        }

        p.text(360.0, 66.0, "Movies", TextStyle::new(52.0, 700, PAPER));
        p.text(
            360.0,
            134.0,
            "Sorted by recently added",
            TextStyle::new(26.0, 400, paper(0.62)),
        );
        let ys = self.yscroll.value();
        let items: Vec<MediaItem> = self.flat_c().into_iter().cloned().collect();
        p.push_clip(Rect::new(330.0, 190.0, 1010.0, 890.0));
        for (i, item) in items.iter().enumerate() {
            let (r, c) = (i / GRID_COLS, i % GRID_COLS);
            let rect = Rect::new(
                366.0 + c as f32 * 192.0,
                230.0 + r as f32 * C_PITCH - ys,
                168.0,
                252.0,
            );
            if rect.bottom() < 150.0 || rect.y > H {
                continue;
            }
            self.card(st, p, item, rect, r, c, 0.3, true);
        }
        p.pop_clip();

        let panel = Rect::new(1372.0, 48.0, 500.0, 984.0);
        self.glass(p, panel, 44.0, 0.3);
        let item = self.hero().clone();
        let (tex, _) = st.backdrop(backdrop_seed(&item));
        let img = Rect::new(panel.x + 24.0, panel.y + 24.0, panel.w - 48.0, 254.0);
        p.shadow(img, 26.0, 30.0, Color::BLACK.alpha(0.5), 0.0, 10.0);
        p.image(tex, img, 26.0, Rect::new(0.0, 0.0, 1.0, 1.0), Color::WHITE);
        let tx = panel.x + 36.0;
        let tw = panel.w - 72.0;
        let mut y = img.bottom() + 34.0;
        let title = TextStyle::new(46.0, 700, PAPER)
            .width(tw)
            .lines(3)
            .leading(1.1);
        let m = st.r.measure_text(&item.title, &title);
        p.text(tx, y, &item.title, title);
        y += m.height + 16.0;
        p.text(
            tx,
            y,
            &item.meta_line(),
            TextStyle::new(26.0, 500, paper(0.8)).width(tw).lines(1),
        );
        y += 26.0 * 1.25 + 24.0;
        if let Some(o) = &item.overview {
            let s = TextStyle::new(27.0, 400, paper(0.76))
                .width(tw)
                .lines(6)
                .leading(1.4);
            let m = st.r.measure_text(o, &s);
            p.text(tx, y, o, s);
            y += m.height;
        }
        if !item.genres.is_empty() {
            let mut gx = tx;
            for g in item.genres.iter().take(3) {
                let s = TextStyle::new(24.0, 500, paper(0.9));
                let gw = st.r.measure_text(g, &s).width;
                let chip = Rect::new(gx, panel.bottom() - 220.0, gw + 36.0, 48.0);
                p.fill(chip, 24.0, paper(0.12));
                p.text(chip.x + 18.0, chip.y + 9.0, g, s.width(gw + 4.0));
                gx += chip.w + 10.0;
            }
        }
        let _ = y;
        let btn = Rect::new(tx, panel.bottom() - 150.0, tw, 92.0);
        p.glow(btn, 46.0, 50.0, accent.alpha(0.45));
        p.fill(btn, 46.0, paper(0.96));
        p.text(
            btn.x,
            btn.y + 29.0,
            "Play",
            TextStyle::new(34.0, 700, INK)
                .width(btn.w)
                .align(TextAlign::Center),
        );
    }
}

pub const GRID_COLS: usize = 5;
pub const A_ROW_PITCH: f32 = 380.0;
pub const C_PITCH: f32 = 360.0;

pub fn ease_for_tests() -> Ease {
    curve::FOCUS_MOVE
}
