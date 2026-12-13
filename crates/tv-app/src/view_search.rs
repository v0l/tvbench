use tv_core::focus::{Action, Align, FocusGrid, Key, RowSpec};
use tv_core::geom::Rect;
use tv_core::media::MediaItem;
use glass_bench_core::scroll::{ScrollSource, Scroller};
use tv_core::motion::{Tween, curve, time};
use glass_bench_render::{Painter, TextStyle};

use crate::app::Env;
use crate::data::Data;
use crate::layout::Layout;
use crate::pointer::{Indicator, Pointable};
use glass_bench_core::router::Hits;
use crate::stage::Stage;
use crate::text_widget::{self, FieldLook};
use crate::ui::{self, FocusAnim};
use crate::view_home::Outcome;
use crate::view_library::{CARD, COLS, PITCH_X, poster_scroll};
use tv_core::text_field::{Edit, TextField};

const KEYS: [&str; 4] = ["abcdefg", "hijklmn", "opqrstu", "vwxyz  "];
pub const KEY_ROWS: usize = 4;
const KEY_COLS: usize = 7;
const PITCH_Y: f32 = 424.0;

fn key_span(r: usize, c: usize) -> (f32, f32) {
    let w = if r == 3 && c >= 5 { 118.0 } else { 78.0 };
    let x = c as f32 * 90.0 + if r == 3 && c == 6 { 40.0 } else { 0.0 };
    (x, x + w)
}

fn key_row(r: usize) -> RowSpec {
    RowSpec::strip(KEY_COLS).with_spans((0..KEY_COLS).map(|c| key_span(r, c)).collect())
}

fn key_grid(specs: Vec<RowSpec>) -> FocusGrid {
    FocusGrid::new(specs).aligned(Align::Column)
}
const CLIP_TOP: f32 = 150.0;
const RESULT_CAPTION: f32 = 40.0;

pub struct SearchView {
    pub query: TextField,
    pub results: Vec<(MediaItem, String)>,
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    t: f32,
    pub hide: Option<usize>,
    appear: Tween,
    pending: Option<crate::jobs::Job<crate::data::SearchOutcome>>,
    pub suggestion: Option<String>,
    pub spans: Vec<Vec<std::ops::Range<usize>>>,
    asked: String,
    dx: f32,
    dy: f32,
    cols: usize,
    view_h: f32,
    anchor: f32,
    yscroll: Scroller,
    view_w: f32,
    side_by_side: bool,
    hits: Hits,
    pub focus_field: bool,
}

impl SearchView {
    pub fn new() -> SearchView {
        let mut specs = Vec::new();
        for r in 0..KEY_ROWS {
            specs.push(key_row(r));
        }
        specs.push(RowSpec::strip(0));
        let mut grid = key_grid(specs);
        grid.set_focus(0, 0);
        let mut anim = FocusAnim::new();
        anim.sync(&grid, true);
        SearchView {
            query: TextField::new(80),
            results: Vec::new(),
            grid,
            anim,
            t: 0.0,
            hide: None,
            appear: Tween::new(0.0),
            pending: None,
            suggestion: None,
            spans: Vec::new(),
            asked: String::new(),
            dx: 0.0,
            dy: 0.0,
            cols: COLS,
            view_h: 1080.0,
            anchor: tv_core::scroll::ANCHOR,
            yscroll: crate::ui::scroller(),
            view_w: 1920.0,
            side_by_side: true,
            hits: crate::ui::hits(),
            focus_field: false,
        }
    }

    pub fn open(&mut self, reduced: bool) {
        self.appear
            .retarget(1.0, if reduced { 0.0 } else { time::SCREEN }, curve::SCREEN);
    }

    fn key_char(row: usize, col: usize) -> Option<char> {
        KEYS.get(row)?.chars().nth(col)
    }

    fn refresh(&mut self, data: &Data) {
        self.asked = self.query.text().to_string();
        self.pending = Some(data.search_job(self.asked.clone()));
        if self.query.text().trim().is_empty() {
            self.results.clear();
            self.spans.clear();
            self.suggestion = None;
            self.rebuild_grid(self.cols);
        }
    }

    pub fn query_text(&self) -> &str {
        self.query.text()
    }

    pub fn edit(&mut self, e: Edit, data: &Data) {
        let before = self.query.text().to_string();
        self.query.apply(e);
        if self.query.text() != before {
            self.refresh(data);
        }
    }

    pub fn is_searching(&self) -> bool {
        self.pending.is_some()
    }

    pub fn type_text(&mut self, s: &str, data: &Data) {
        self.edit(Edit::Insert(s.to_string()), data);
    }

    pub fn backspace(&mut self, data: &Data) {
        self.edit(Edit::Backspace { word: false }, data);
    }

    pub fn fit(&mut self, lay: &Layout) {
        self.dx = lay.col_x() - 96.0;
        self.dy = lay.vshift() * 0.6;
        self.view_w = lay.w;
        self.view_h = lay.h;
        self.anchor = crate::ui::scroll_anchor();
        self.side_by_side = lay.col_right() - (1000.0 + self.dx) >= 520.0;
        let cols = lay.poster_cols(CARD.0, PITCH_X);
        if cols != self.cols {
            let old = self.cols;
            self.cols = cols;
            self.rebuild_grid(old);
        }
    }

    fn rebuild_grid(&mut self, old_cols: usize) {
        let before = self.grid.focus();
        let cols = self.cols;
        let n = self.results.len();
        let mut specs = Vec::new();
        for r in 0..KEY_ROWS {
            specs.push(key_row(r));
        }
        for r in 0..n.div_ceil(cols) {
            specs.push(
                RowSpec::strip((n - r * cols).min(cols)).with_spans(
                    (0..(n - r * cols).min(cols))
                        .map(|c| (c as f32 * PITCH_X, c as f32 * PITCH_X + CARD.0))
                        .collect(),
                ),
            );
        }
        self.grid = key_grid(specs);
        if before.row < KEY_ROWS {
            self.grid.set_focus(before.row, before.col);
        } else if n == 0 {
            self.grid.set_focus(KEY_ROWS - 1, 0);
        } else {
            let i = ((before.row - KEY_ROWS) * old_cols + before.col).min(n - 1);
            self.grid.set_focus(KEY_ROWS + i / cols, i % cols);
        }
        self.anim = FocusAnim::new();
        self.anim.sync(&self.grid, true);
        self.retarget(true);
        self.yscroll.restore(self.yscroll.snapshot());
    }

    pub fn slot_index(&self, row: usize, col: usize) -> usize {
        row.saturating_sub(KEY_ROWS) * self.cols + col
    }

    fn content_h(&self) -> f32 {
        let rows = self.results.len().div_ceil(self.cols);
        720.0 + self.dy + rows as f32 * PITCH_Y + 40.0
    }

    fn retarget(&mut self, reduced: bool) {
        let f = self.grid.focus();
        let target = if f.row >= KEY_ROWS {
            let top = 720.0 + self.dy + (f.row - KEY_ROWS) as f32 * PITCH_Y;
            poster_scroll(self.view_h, self.anchor, self.content_h(), top, CARD.1 + RESULT_CAPTION, CLIP_TOP + 20.0)
        } else {
            0.0
        };
        self.sync_extent(reduced);
        self.yscroll.scroll_to(target);
    }

    fn after_move(&mut self, before: tv_core::focus::Focus, env: &Env) {
        self.anim.follow(&self.grid, before);
        self.retarget(env.settings.reduced);
    }

    fn sync_extent(&mut self, reduced: bool) {
        let content = if self.results.is_empty() { 0.0 } else { self.content_h() };
        let spec = tv_core::scroll::ScrollSpec::new(content, self.view_h, self.anchor).end_at_anchor();
        self.yscroll.set_reduced(reduced);
        self.yscroll.set_extent(spec.extent(), self.view_h);
    }

    fn results_y(&self) -> f32 {
        720.0 + self.dy
    }

    pub fn result_rect(&self, index: usize) -> Rect {
        let (r, c) = (index / self.cols, index % self.cols);
        Rect::new(
            96.0 + self.dx + c as f32 * PITCH_X,
            self.results_y() + r as f32 * PITCH_Y - self.yscroll.offset(),
            CARD.0,
            CARD.1,
        )
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.fit(&env.layout);
        let before = self.grid.focus();
        match self.grid.press(key) {
            Action::Moved => {
                self.after_move(before, env);
                Outcome::None
            }
            Action::Back => Outcome::Back,
            Action::Blocked(Key::Up) => Outcome::FocusMenu,
            Action::Select => {
                let f = self.grid.focus();
                if f.row < KEY_ROWS {
                    match Self::key_char(f.row, f.col) {
                        Some(' ') if f.row == 3 && f.col == 5 => {
                            self.backspace(&env.data);
                        }
                        Some(' ') if f.row == 3 && f.col == 6 => {
                            self.query.clear();
                            self.refresh(&env.data);
                        }
                        Some(c) => {
                            self.edit(Edit::Insert(c.to_string()), &env.data);
                        }
                        None => {}
                    }
                    Outcome::None
                } else if let Some((it, _)) = self.results.get(self.slot_index(f.row, f.col)) {
                    Outcome::OpenDetails {
                        item: Box::new(it.clone()),
                        from: self.result_rect(self.slot_index(f.row, f.col)),
                        slot: (f.row, f.col),
                    }
                } else {
                    Outcome::None
                }
            }
            _ => Outcome::None,
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        if let Some(job) = &mut self.pending
            && let Some(found) = job.poll()
        {
            self.pending = None;
            self.suggestion = found.suggestion;
            let mut m = tv_core::text_match::Matcher::new(&self.asked);
            self.spans = found
                .hits
                .iter()
                .map(|b| {
                    if m.score(&b.item.title).is_some() {
                        m.spans()
                    } else {
                        Vec::new()
                    }
                })
                .collect();
            self.results = found.hits.into_iter().map(|b| (b.item, b.badge)).collect();
            self.rebuild_grid(self.cols);
        } else if self
            .pending
            .as_ref()
            .map(|j| !j.is_pending())
            .unwrap_or(false)
        {
            self.pending = None;
        }
        self.t += dt;
        self.anim.step(dt, env.settings.reduced);
        self.appear.step(dt);
        self.yscroll.step(dt);
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        let (dx, dy) = (self.dx, self.dy - self.yscroll.offset());
        let e = self.appear.value();
        p.gradient(
            lay.full,
            0.0,
            crate::ui::INK,
            tv_core::geom::Color::hex(0x1b1530),
            160.0,
        );
        p.radial(
            Rect::new(lay.w * 0.5 - 300.0, -200.0, 1400.0, 1000.0),
            0.0,
            tv_core::geom::Color::hex(0x5a3a8a).alpha(0.28),
            tv_core::geom::Color::hex(0x5a3a8a).alpha(0.0),
        );
        p.snapshot_backdrop();
        self.hits.begin();
        ui::clock(p, &st.wall, &lay);

        p.push_alpha(e);
        let clip = Rect::new(0.0, CLIP_TOP, lay.w, lay.h - CLIP_TOP);
        p.push_clip(clip);
        let box_r = Rect::new(96.0 + dx, 170.0 + dy, 800.0, 96.0);
        ui::glass(p, box_r, 48.0, 0.25);
        let geom = text_widget::paint(
            st,
            p,
            box_r,
            &self.query,
            &FieldLook {
                size: 40.0,
                pad: 40.0,
                focused: true,
                time: self.t,
                reduced,
                placeholder: "Search titles and genres",
            },
        );
        self.hits.set_field(geom);

        let letter_rows = if crate::osk::system_keyboard() {
            0
        } else {
            KEY_ROWS
        };
        for r in 0..letter_rows {
            for c in 0..KEY_COLS {
                let label = match (r, c) {
                    (3, 5) => "Del".to_string(),
                    (3, 6) => "Clear".to_string(),
                    _ => Self::key_char(r, c)
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                };
                let (x0, x1) = key_span(r, c);
                let rect = Rect::new(96.0 + dx + x0, 300.0 + dy + r as f32 * 90.0, x1 - x0, 76.0);
                let f = self.anim.amt(r, c).clamp(0.0, 1.0);
                crate::osk::paint_key(p, rect, &label, f, 34.0, false);
                self.hits.item(rect, Some(clip), r, c);
            }
        }

        let (mx, my) = if self.side_by_side {
            (1000.0 + dx, 330.0 + dy)
        } else {
            (96.0 + dx, 300.0 + dy + 4.0 * 90.0 + 4.0)
        };
        let results_y = self.results_y();
        let stacked_y = results_y;
        if self.query.text().is_empty() {
            ui::message(
                p,
                mx,
                my,
                "Search all your sources",
                "Pick letters with the arrows and press select.",
            );
        } else if self.results.is_empty() && self.pending.is_some() {
            ui::skeleton_row(p, 96.0 + dx, stacked_y, CARD.0, CARD.1, PITCH_X, self.cols, self.t);
        } else if self.results.is_empty() {
            let did_you_mean = self
                .suggestion
                .as_ref()
                .map(|s| format!("Did you mean {s}?"))
                .unwrap_or_else(|| "Try fewer letters or a genre.".to_string());
            ui::message_fit(
                st,
                p,
                mx,
                my,
                lay.right() - mx,
                &format!("No match for {}", self.query.text()),
                &did_you_mean,
            );
        } else {
            p.text(
                96.0 + dx,
                668.0 + dy + (stacked_y - results_y),
                &if self.results.len() == 1 {
                    "1 result".to_string()
                } else {
                    format!("{} results", self.results.len())
                },
                TextStyle::new(34.0, 700, crate::ui::txt(0.85)),
            );
        }
        let drift = (0.0, 0.0);
        for (i, (it, badge)) in self.results.iter().enumerate() {
            let (row, col) = (KEY_ROWS + i / self.cols, i % self.cols);
            if self.hide == Some(i) {
                continue;
            }
            let rect = self.result_rect(i);
            if rect.bottom() + 100.0 < CLIP_TOP || rect.y > lay.h + 20.0 {
                continue;
            }
            let mut look = self.anim.look(row, col, reduced, drift);
            look.title_below = false;
            ui::card_captioned(st, p, it, rect, look, Some(badge));
            let empty = Vec::new();
            let spans = self.spans.get(i).unwrap_or(&empty);
            let (cx, cy) = rect.center();
            p.push_scale_about(
                cx,
                cy,
                1.0 + ui::skin().theme.card.focus_scale_gain * look.focus.clamp(0.0, 1.25),
            );
            paint_title(st, p, &it.title, spans, rect, look.focus);
            p.pop_transform();
            self.hits.item(
                Rect::new(rect.x, rect.y, rect.w, rect.h + RESULT_CAPTION),
                Some(clip),
                KEY_ROWS + i / self.cols,
                i % self.cols,
            );
        }
        p.pop_clip();
        p.pop_alpha();
    }
}

fn text_w(st: &mut Stage, s: &str, style: &TextStyle) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    if !s.ends_with(' ') {
        return st.r.measure_text(s, style).width;
    }
    let guard = format!("{s}l");
    st.r.measure_text(&guard, style).width - st.r.measure_text("l", style).width
}

fn paint_title(
    st: &mut Stage,
    p: &mut Painter,
    title: &str,
    spans: &[std::ops::Range<usize>],
    rect: Rect,
    focus: f32,
) {
    let fc = focus.clamp(0.0, 1.0);
    let weight = if fc > 0.5 { 700 } else { 500 };
    let dim = 0.62 + 0.38 * fc;
    let y = rect.bottom() + 20.0 + 8.0 * fc;
    let x = rect.x + 2.0;
    let style = TextStyle::new(26.0, weight, crate::ui::txt(dim))
        .width(rect.w)
        .lines(1);
    p.text(x, y, title, style);
    if spans.is_empty() {
        return;
    }
    let measure = TextStyle::new(26.0, weight, crate::ui::txt(1.0));
    for r in spans {
        let start = text_w(st, &title[..r.start], &measure);
        let end = text_w(st, &title[..r.end], &measure).min(rect.w);
        if start >= rect.w || end <= start {
            continue;
        }
        p.fill(
            Rect::new(x + start, y + 32.0, end - start, 3.0),
            1.5,
            crate::ui::txt(0.95),
        );
    }
}

impl crate::nav::Screen for SearchView {
    fn grid(&self) -> &FocusGrid {
        &self.grid
    }

    fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        SearchView::press(self, key, env)
    }

    fn show_focus(&mut self, on: bool) {
        if on {
            self.anim.sync(&self.grid, false);
        } else {
            self.anim.blur(&self.grid);
        }
    }
}

impl Pointable for SearchView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool {
        if !self.grid.focus_at(row, col) {
            return false;
        }
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, false);
        if !env.pointer_focus {
            self.retarget(env.settings.reduced);
        }
        true
    }

    fn nav(&mut self, n: tv_core::focus::Nav, env: &mut Env) -> bool {
        let before = self.grid.focus();
        let moved = self.grid.navigate(n);
        if moved {
            self.after_move(before, env);
        }
        moved
    }

    fn scroll(&mut self, _at: (f32, f32), _dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        self.sync_extent(env.settings.reduced);
        if direct {
            return self.yscroll.scroll_by(ScrollSource::TouchDrag, dy);
        }
        let before = self.yscroll.target();
        self.yscroll.scroll_to_with(before + dy, crate::ui::wheel_glide());
        self.yscroll.target() != before
    }

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn indicator(&self, _env: &Env) -> Option<Indicator> {
        None
    }

    fn field(&self) -> Option<&TextField> {
        Some(&self.query)
    }

    fn edit(&mut self, e: Edit, env: &mut Env) {
        SearchView::edit(self, e, &env.data);
    }

    fn submit(&mut self, env: &mut Env) -> Outcome {
        Pointable::focus_at(self, KEY_ROWS, 0, env);
        Outcome::None
    }
}

impl Default for SearchView {
    fn default() -> Self {
        Self::new()
    }
}
