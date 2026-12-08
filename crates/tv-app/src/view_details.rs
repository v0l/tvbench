use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::{Color, Rect};
use tv_core::media::{MediaId, MediaItem, MediaKind, Programme};
use tv_core::motion::{Tween, curve, time};
use tv_core::provider::Details;
use glass_bench_render::{Painter, TextStyle};

use crate::app::Env;
use crate::data::first_children_playable;
use crate::layout::Layout;
use crate::pointer::{Hits, Indicator, Pointable};
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, INK, paper};
use crate::view_home::Outcome;

pub const POSTER: Rect = Rect::new(120.0, 220.0, 320.0, 480.0);

pub struct DetailsView {
    pub item: MediaItem,
    pub details: Option<Details>,
    pub error: Option<String>,
    pub guide: Vec<Programme>,
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    pub backdrop: Backdrop,
    pub enter: Tween,
    pub from: Rect,
    pub t: f32,
    pub closing: bool,
    xscroll: Tween,
    buttons: Vec<(String, ButtonKind)>,
    job: Option<crate::jobs::Job<Result<Details, String>>>,
    guide_job: Option<crate::jobs::Job<Vec<Programme>>>,
    loading: bool,
    dx: f32,
    dy: f32,
    view_w: f32,
    text_w: f32,
    hits: Hits,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonKind {
    Play,
    Resume,
    Watched,
    Favourite,
}

impl DetailsView {
    pub fn new(item: MediaItem, from: Rect, env: &Env) -> DetailsView {
        let job = env.data.details_job(item.id.clone());
        let guide_job =
            (item.kind == MediaKind::Channel).then(|| env.data.guide_job(item.id.clone()));
        let mut v = DetailsView::empty(item, from, env);
        v.job = Some(job);
        v.guide_job = guide_job;
        v
    }

    pub fn with_result(
        item: MediaItem,
        details: Result<Details, String>,
        from: Rect,
        env: &Env,
    ) -> DetailsView {
        let mut v = DetailsView::empty(item, from, env);
        v.fill(details);
        v
    }

    fn empty(item: MediaItem, from: Rect, env: &Env) -> DetailsView {
        let mut enter = Tween::new(0.0);
        let dur = if env.settings.reduced {
            0.0
        } else {
            time::SCREEN
        };
        enter.retarget(1.0, dur, curve::SCREEN);
        let mut v = DetailsView {
            item,
            details: None,
            error: None,
            guide: Vec::new(),
            grid: FocusGrid::new(vec![RowSpec::strip(1)]),
            anim: FocusAnim::new(),
            backdrop: Backdrop::default(),
            enter,
            from,
            t: 0.0,
            closing: false,
            xscroll: Tween::new(0.0),
            buttons: Vec::new(),
            job: None,
            guide_job: None,
            loading: true,
            dx: 0.0,
            dy: 0.0,
            view_w: 1920.0,
            text_w: 1180.0,
            hits: Hits::default(),
        };
        v.layout(true);
        v
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    fn fill(&mut self, details: Result<Details, String>) {
        let (d, err) = match details {
            Ok(d) => (Some(d), None),
            Err(e) => (None, Some(e)),
        };
        if let Some(d) = &d {
            self.item = d.item.clone();
        }
        self.details = d;
        self.error = err;
        self.loading = false;
        self.layout(false);
    }

    fn layout(&mut self, snap: bool) {
        let shown = self.item.clone();
        let d = self.details.as_ref();
        let mut buttons = Vec::new();
        let playable = shown.kind.is_playable()
            || d.map(|d| first_children_playable(&d.children).is_some())
                .unwrap_or(false);
        if playable {
            if shown.resume_secs.is_some() {
                buttons.push(("Resume".to_string(), ButtonKind::Resume));
            } else {
                buttons.push(("Play".to_string(), ButtonKind::Play));
            }
        }
        buttons.push((
            if shown.watched {
                "Mark unwatched"
            } else {
                "Mark watched"
            }
            .to_string(),
            ButtonKind::Watched,
        ));
        buttons.push((
            if shown.favourite {
                "Remove favourite"
            } else {
                "Favourite"
            }
            .to_string(),
            ButtonKind::Favourite,
        ));
        let children = d.map(|d| d.children.len()).unwrap_or(0);
        let mut specs = vec![RowSpec::strip(buttons.len())];
        if children > 0 {
            specs.push(RowSpec::strip(children));
        }
        let mut grid = FocusGrid::new(specs);
        grid.set_focus(0, 0);
        self.buttons = buttons;
        self.grid = grid;
        self.anim = FocusAnim::new();
        self.anim.sync(&self.grid, snap);
        self.xscroll = Tween::new(0.0);
    }

    pub fn start_close(&mut self, env: &Env) {
        self.closing = true;
        let dur = if env.settings.reduced {
            0.0
        } else {
            time::SCREEN * 0.8
        };
        self.enter.retarget(0.0, dur, curve::FOCUS_MOVE);
    }

    pub fn is_closed(&self) -> bool {
        self.closing && self.enter.is_done() && self.enter.value() <= 0.0
    }

    pub fn covers_screen(&self) -> bool {
        !self.closing && self.enter.value() >= 0.999
    }

    pub fn progress(&self) -> f32 {
        self.enter.value()
    }

    pub fn fit(&mut self, lay: &Layout) {
        self.dx = lay.col_x() - 96.0;
        self.dy = lay.vshift();
        self.view_w = lay.w;
        self.text_w = (lay.col_right() - (520.0 + self.dx)).clamp(560.0, 1180.0);
    }

    pub fn poster_rect(&self) -> Rect {
        self.from
            .lerp(&POSTER.translate(self.dx, self.dy), self.enter.value())
    }

    fn children(&self) -> &[MediaItem] {
        self.details
            .as_ref()
            .map(|d| d.children.as_slice())
            .unwrap_or(&[])
    }

    fn children_max_x(&self) -> f32 {
        (self.children().len() as f32 * 340.0 - (self.view_w - 144.0 - self.dx)).max(0.0)
    }

    fn scroll_children_to_focus(&mut self, env: &Env) {
        let f = self.grid.focus();
        if f.row == 1 {
            let target = (f.col as f32 * 340.0 - 200.0).max(0.0);
            let dur = if env.settings.reduced {
                0.0
            } else {
                time::SCROLL
            };
            self.xscroll
                .retarget(target.min(self.children_max_x()), dur, curve::SCROLL);
        }
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.fit(&env.layout);
        if self.closing {
            return Outcome::None;
        }
        match self.grid.press(key) {
            Action::Moved => {
                let f = self.grid.focus();
                self.anim.moved_to(f);
                self.anim.sync(&self.grid, false);
                self.scroll_children_to_focus(env);
                Outcome::None
            }
            Action::Back => {
                self.start_close(env);
                Outcome::None
            }
            Action::Select => self.select(env),
            _ => Outcome::None,
        }
    }

    pub fn children_len(&self) -> usize {
        self.children().len()
    }

    fn select(&mut self, env: &Env) -> Outcome {
        let f = self.grid.focus();
        if f.row == 0 {
            let (_, kind) = self.buttons[f.col].clone();
            return match kind {
                ButtonKind::Play | ButtonKind::Resume => {
                    let id = if self.item.kind.is_playable() {
                        self.item.id.clone()
                    } else {
                        first_children_playable(self.children())
                            .map(|c| c.id.clone())
                            .unwrap_or_else(|| self.item.id.clone())
                    };
                    Outcome::Play(id)
                }
                ButtonKind::Watched => {
                    self.item.watched = !self.item.watched;
                    env.data.set_watched(&self.item.id, self.item.watched);
                    self.buttons[f.col].0 = if self.item.watched {
                        "Mark unwatched"
                    } else {
                        "Mark watched"
                    }
                    .to_string();
                    Outcome::Toast(
                        if self.item.watched {
                            "Marked watched"
                        } else {
                            "Marked unwatched"
                        }
                        .into(),
                    )
                }
                ButtonKind::Favourite => {
                    self.item.favourite = !self.item.favourite;
                    env.data.set_favourite(&self.item.id, self.item.favourite);
                    self.buttons[f.col].0 = if self.item.favourite {
                        "Remove favourite"
                    } else {
                        "Favourite"
                    }
                    .to_string();
                    Outcome::Toast(
                        if self.item.favourite {
                            "Added to favourites"
                        } else {
                            "Removed from favourites"
                        }
                        .into(),
                    )
                }
            };
        }
        match self.children().get(f.col) {
            Some(c) if c.kind.is_playable() => Outcome::Play(c.id.clone()),
            Some(c) => Outcome::OpenDetails {
                item: Box::new(c.clone()),
                from: Rect::new(0.0, 0.0, 0.0, 0.0),
                slot: (f.row, f.col),
            },
            None => Outcome::None,
        }
    }

    pub fn step(&mut self, dt: f32, env: &Env) {
        if let Some(job) = &mut self.job {
            if let Some(result) = job.poll() {
                self.job = None;
                self.fill(result);
            } else if !job.is_pending() {
                self.job = None;
                self.fill(Err("the source did not answer".into()));
            }
        }
        if let Some(job) = &mut self.guide_job
            && let Some(found) = job.poll()
        {
            self.guide = found;
            self.guide_job = None;
        }
        self.t += dt;
        self.anim.step(dt, env.settings.reduced);
        self.enter.step(dt);
        self.xscroll.step(dt);
        self.backdrop.step(dt);
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let lay = env.layout;
        self.fit(&lay);
        let (dx, dy) = (self.dx, self.dy);
        let full = lay.full;
        let e = self.enter.value();
        self.backdrop.show(st, &self.item, reduced);
        let drift = ui::drift_for(self.t, reduced);
        let accent = self.backdrop.paint(st, p, full, drift);
        p.snapshot_backdrop();
        p.push_alpha(e);
        p.blurred_backdrop(full, 0.0, 0.85);
        p.fill(full, 0.0, INK.alpha(0.5));
        p.gradient(
            Rect::new(full.x, full.y, full.w, 300.0),
            0.0,
            INK.alpha(0.6),
            INK.alpha(0.0),
            180.0,
        );
        p.gradient(
            Rect::new(full.x, full.bottom() - 480.0, full.w, 480.0),
            0.0,
            INK.alpha(0.0),
            INK.alpha(0.85),
            180.0,
        );
        p.pop_alpha();

        let pr = self.poster_rect();
        let mut look = ui::CardLook::new(0.0);
        look.title_below = false;
        look.dim = 0.0;
        look.badges = false;
        look.radius = 20.0 + 8.0 * e;
        ui::card(st, p, &self.item, pr, look);

        let tx = 520.0 + dx;
        let tw = self.text_w;
        let slide = (1.0 - e) * 60.0;
        let text_a = ((e - 0.35) / 0.65).clamp(0.0, 1.0);
        p.push_alpha(text_a);
        p.push_translate(slide, 0.0);
        let kind = self.item.kind.label().to_string();
        p.text(
            tx,
            220.0 + dy,
            &kind,
            TextStyle::new(28.0, 500, crate::ui::txt(0.7)).width(600.0),
        );
        let end = ui::hero_text(
            st,
            p,
            &self.item,
            tx,
            262.0 + dy,
            tw,
            1.0,
            76.0,
            4,
            f32::MAX,
            true,
        );
        let mut by = end + 34.0;
        if let Some(err) = &self.error {
            ui::message(p, tx, by, "Details could not load.", err);
            by += 130.0;
        }
        if self.loading {
            p.fill(Rect::new(tx, by, 760.0, 30.0), 10.0, paper(0.09));
            p.fill(Rect::new(tx, by + 46.0, 520.0, 30.0), 10.0, paper(0.06));
            by += 100.0;
        }
        let mut bx = tx;
        self.hits.begin();
        for (i, (label, _)) in self.buttons.iter().enumerate() {
            let primary = i == 0;
            let w = ui::button(
                st,
                p,
                label,
                bx,
                by,
                self.anim.amt(0, i),
                self.anim.shine_at(0, i, reduced),
                primary,
                accent,
            );
            self.hits.item(Rect::new(bx, by, w, 88.0), None, 0, i);
            bx += w + 20.0;
        }
        if !self.item.cast.is_empty() {
            let line = format!("Cast   {}", self.item.cast.join(", "));
            p.text(
                tx,
                by + 118.0,
                &line,
                TextStyle::new(26.0, 400, crate::ui::txt(0.62))
                    .width((tw - 80.0).min(1100.0))
                    .lines(1),
            );
        }
        if self.item.kind == MediaKind::Channel
            && let Some((now, next)) = ui::now_line(&self.guide, now_secs())
        {
            p.text(
                tx,
                by + 118.0,
                &now,
                TextStyle::new(28.0, 700, crate::ui::txt(0.9))
                    .width((tw - 80.0).min(1100.0))
                    .lines(1),
            );
            if let Some(next) = next {
                p.text(
                    tx,
                    by + 162.0,
                    &next,
                    TextStyle::new(26.0, 400, crate::ui::txt(0.62))
                        .width((tw - 80.0).min(1100.0))
                        .lines(1),
                );
            }
        }
        p.pop_transform();
        p.pop_alpha();

        let kids = self.children().to_vec();
        if !kids.is_empty() {
            let title = match self.item.kind {
                MediaKind::Anime => "Episodes",
                MediaKind::Show => "Seasons",
                MediaKind::Album => "Tracks",
                _ => "Contents",
            };
            p.push_alpha(text_a);
            p.text(
                96.0 + dx,
                790.0 + dy,
                title,
                TextStyle::new(34.0, 700, crate::ui::txt(0.9)),
            );
            p.push_clip(Rect::new(0.0, 820.0 + dy, lay.w, 260.0));
            let sx = self.xscroll.value();
            for (i, c) in kids.iter().enumerate() {
                let x = 96.0 + dx + i as f32 * 340.0 - sx;
                if x > lay.w || x < -340.0 {
                    continue;
                }
                let rect = Rect::new(x, 850.0 + dy, 312.0, 175.0);
                let look = self.anim.look(1, i, reduced, drift);
                ui::card(st, p, c, rect, look);
                self.hits.item(
                    Rect::new(rect.x, rect.y, rect.w, rect.h + 40.0),
                    Some(Rect::new(0.0, 820.0 + dy, lay.w, 260.0)),
                    1,
                    i,
                );
            }
            p.pop_clip();
            p.pop_alpha();
        }
        let _ = Color::WHITE;
        let _: Option<MediaId> = None;
    }
}

impl Pointable for DetailsView {
    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize, col: usize, env: &mut Env) -> bool {
        if self.closing || !self.grid.focus_at(row, col) {
            return false;
        }
        self.anim.moved_to(self.grid.focus());
        self.anim.sync(&self.grid, false);
        self.scroll_children_to_focus(env);
        true
    }

    fn nav(&mut self, n: tv_core::focus::Nav, env: &mut Env) -> bool {
        if self.closing {
            return false;
        }
        let before = self.grid.focus();
        let moved = self.grid.navigate(n);
        if moved {
            let f = self.grid.focus();
            if f != before {
                self.anim.moved_to(f);
                self.anim.sync(&self.grid, false);
            }
            self.scroll_children_to_focus(env);
        }
        moved
    }

    fn key(&mut self, key: Key, env: &mut Env) -> Outcome {
        self.press(key, env)
    }

    fn scroll(&mut self, at: (f32, f32), dx: f32, dy: f32, direct: bool, env: &mut Env) -> bool {
        let d = if dx.abs() >= dy.abs() { dx } else { dy };
        if self.hits.row_at(at.1) != Some(1) && dx.abs() <= dy.abs() {
            return false;
        }
        let dur = if direct || env.settings.reduced {
            0.0
        } else {
            0.12
        };
        let to = (self.xscroll.target() + d).clamp(0.0, self.children_max_x());
        if to == self.xscroll.target() {
            return false;
        }
        self.xscroll.retarget(to, dur, curve::SCROLL);
        true
    }

    fn type_ahead(&mut self, c: char, env: &mut Env) -> bool {
        let f = self.grid.focus();
        if f.row != 1 {
            return false;
        }
        let n = self.children().len();
        let hit = (1..=n)
            .map(|d| (f.col + d) % n)
            .find(|i| self.children()[*i].title.to_lowercase().starts_with(c));
        match hit {
            Some(i) => self.focus_at(1, i, env),
            None => false,
        }
    }

    fn indicator(&self, _env: &Env) -> Option<Indicator> {
        None
    }
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
