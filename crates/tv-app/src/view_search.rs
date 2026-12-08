use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::Rect;
use tv_core::media::MediaItem;
use tv_core::motion::{Tween, curve, time};
use glass_bench_render::{Painter, TextStyle};

use crate::app::Env;
use crate::data::Data;
use crate::layout::Layout;
use crate::pointer::{Hits, Indicator, Pointable};
use crate::stage::Stage;
use crate::text_widget::{self, FieldLook};
use crate::ui::{self, FocusAnim};
use crate::view_home::Outcome;
use tv_core::text_field::{Edit, TextField};

const KEYS: [&str; 4] = ["abcdefg", "hijklmn", "opqrstu", "vwxyz  "];
pub const KEY_ROWS: usize = 4;
const KEY_COLS: usize = 7;

pub struct SearchView {
    pub query: TextField,
    pub results: Vec<(MediaItem, String)>,
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    t: f32,
    pub hide: Option<usize>,
    appear: Tween,
    pending: Option<crate::jobs::Job<Vec<tv_core::registry::BadgedItem>>>,
    dx: f32,
    dy: f32,
    view_w: f32,
    side_by_side: bool,
    hits: Hits,
    pub focus_field: bool,
}

impl SearchView {
    pub fn new() -> SearchView {
        let mut specs = Vec::new();
        for _ in 0..KEY_ROWS {
            specs.push(RowSpec::strip(KEY_COLS));
        }
        specs.push(RowSpec::strip(0));
        let mut grid = FocusGrid::new(specs);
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
            dx: 0.0,
            dy: 0.0,
            view_w: 1920.0,
            side_by_side: true,
            hits: Hits::default(),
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
        self.pending = Some(data.search_job(self.query.text().to_string()));
        if self.query.text().trim().is_empty() {
            self.results.clear();
            self.grid.set_row_len(KEY_ROWS, 0);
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
        self.side_by_side = lay.col_right() - (1000.0 + self.dx) >= 520.0;
    }

    fn results_y(&self) -> f32 {
        720.0 + self.dy
    }

    pub fn result_rect(&self, col: usize) -> Rect {
        Rect::new(
            96.0 + self.dx + col as f32 * 208.0,
            self.results_y(),
            176.0,
            264.0,
        )
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.fit(&env.layout);
        let before = self.grid.focus();
        match self.grid.press(key) {
            Action::Moved => {
                let f = self.grid.focus();
                if f != before {
                    self.anim.moved_to(f);
                    self.anim.sync(&self.grid, false);
                }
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
                } else if let Some((it, _)) = self.results.get(f.col) {
                    Outcome::OpenDetails {
                        item: Box::new(it.clone()),
                        from: self.result_rect(f.col),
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
            self.results = found.into_iter().map(|b| (b.item, b.badge)).collect();
            self.grid.set_row_len(KEY_ROWS, self.results.len());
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
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        let (dx, dy) = (self.dx, self.dy);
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

        for r in 0..KEY_ROWS {
            for c in 0..KEY_COLS {
                let label = match (r, c) {
                    (3, 5) => "Del".to_string(),
                    (3, 6) => "Clear".to_string(),
                    _ => Self::key_char(r, c)
                        .map(|c| c.to_string())
                        .unwrap_or_default(),
                };
                let w = if r == 3 && c >= 5 { 118.0 } else { 78.0 };
                let x = 96.0 + dx + c as f32 * 90.0 + if r == 3 && c == 6 { 40.0 } else { 0.0 };
                let rect = Rect::new(x, 300.0 + dy + r as f32 * 90.0, w, 76.0);
                let f = self.anim.amt(r, c).clamp(0.0, 1.0);
                crate::osk::paint_key(p, rect, &label, f, 34.0, false);
                self.hits.item(rect, None, r, c);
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
            ui::skeleton_row(p, 96.0 + dx, stacked_y, 176.0, 264.0, 208.0, 6, self.t);
        } else if self.results.is_empty() {
            ui::message_fit(
                st,
                p,
                mx,
                my,
                lay.right() - mx,
                &format!("Nothing matches {}.", self.query.text()),
                "Try fewer letters or a genre.",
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
            if self.hide == Some(i) {
                continue;
            }
            let mut rect = self.result_rect(i);
            rect.y = stacked_y;
            if rect.x > lay.w {
                break;
            }
            let look = self.anim.look(KEY_ROWS, i, reduced, drift);
            ui::card(st, p, it, rect, look);
            self.hits.item(
                Rect::new(rect.x, rect.y, rect.w, rect.h + 40.0),
                None,
                KEY_ROWS,
                i,
            );
            p.text(
                rect.x + 4.0,
                rect.bottom() + 54.0,
                badge,
                TextStyle::new(22.0, 500, crate::ui::txt(0.5))
                    .width(rect.w)
                    .lines(1),
            );
        }
        p.pop_alpha();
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

    fn focus_at(&mut self, row: usize, col: usize, _env: &mut Env) -> bool {
        if !self.grid.focus_at(row, col) {
            return false;
        }
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, false);
        true
    }

    fn nav(&mut self, n: tv_core::focus::Nav, _env: &mut Env) -> bool {
        let before = self.grid.focus();
        let moved = self.grid.navigate(n);
        if moved {
            let f = self.grid.focus();
            if f != before {
                self.anim.moved_to(f);
                self.anim.sync(&self.grid, false);
            }
        }
        moved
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
}

impl Default for SearchView {
    fn default() -> Self {
        Self::new()
    }
}
