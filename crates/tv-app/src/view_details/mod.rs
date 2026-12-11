mod paint;

use glass_bench_render::{Painter, TextStyle};
use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::{Color, Rect};
use tv_core::media::{MediaId, MediaItem, MediaKind, Programme};
use glass_bench_core::scroll::{ScrollConfig, ScrollSnapshot, ScrollSource, Scroller};
use tv_core::motion::{Tween, curve, time};
use tv_core::provider::Details;

use crate::app::Env;
use crate::data::first_children_playable;
use crate::layout::Layout;
use crate::pointer::{Hits, Indicator, Pointable};
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, INK, paper};
use crate::view_home::Outcome;

const RAIL_TOP: f32 = 850.0;
const RAIL_H: f32 = 215.0;
const RAIL_PAD: f32 = 40.0;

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
    xscroll: Scroller,
    yscroll: Scroller,
    base_dy: f32,
    view_h: f32,
    anchor: f32,
    buttons: Vec<(String, ButtonKind)>,
    job: Option<crate::jobs::Job<Result<Details, String>>>,
    guide_job: Option<crate::jobs::Job<Vec<Programme>>>,
    loading: bool,
    preplay: Option<crate::jobs::Job<crate::data::Preplay>>,
    warn: Option<Warn>,
    dx: f32,
    dy: f32,
    view_w: f32,
    text_w: f32,
    hits: Hits,
    fixable: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Warn {
    pub sentence: String,
    pub note: Option<String>,
    pub outlook: tv_core::outlook::Outlook,
    pub target: Option<tv_core::outlook::TranscodeTarget>,
    pub play_id: MediaId,
}

impl Warn {
    pub fn rows(&self) -> usize {
        1 + self.target.is_some() as usize
    }

    pub fn target_label(&self) -> Option<String> {
        self.target.as_ref().map(|t| {
            format!(
                "{} {}x{}",
                tv_core::outlook::codec_label(&t.codec),
                t.width,
                t.height
            )
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonKind {
    Play,
    Resume,
    Watched,
    Favourite,
    FixMatch,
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
        v.fill(details, env);
        v
    }

    fn empty(item: MediaItem, from: Rect, env: &Env) -> DetailsView {
        let item_provider = item.id.provider.clone();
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
            xscroll: Scroller::new(ScrollConfig::default()),
            yscroll: Scroller::new(ScrollConfig::default()),
            base_dy: 0.0,
            view_h: 1080.0,
            anchor: tv_core::scroll::ANCHOR,
            buttons: Vec::new(),
            job: None,
            guide_job: None,
            loading: true,
            preplay: None,
            warn: None,
            dx: 0.0,
            dy: 0.0,
            view_w: 1920.0,
            text_w: 1180.0,
            hits: Hits::default(),
            fixable: crate::data::metadata_enricher(&crate::config::config_dir())
                .is_some_and(|m| m.mode(&item_provider) != tv_core::metadata::Mode::Off),
        };
        v.layout(true);
        v
    }

    pub fn button_labels(&self) -> Vec<String> {
        self.buttons.iter().map(|(l, _)| l.clone()).collect()
    }

    pub fn reload(&mut self, env: &Env) {
        self.job = Some(env.data.details_job(self.item.id.clone()));
        self.loading = true;
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    fn play_target(&self) -> Option<MediaId> {
        if self.item.kind.is_playable() {
            Some(self.item.id.clone())
        } else {
            first_children_playable(self.children()).map(|c| c.id.clone())
        }
    }

    pub fn warning(&self) -> Option<&Warn> {
        self.warn.as_ref()
    }

    fn warn_rows(&self) -> usize {
        self.warn.as_ref().map(Warn::rows).unwrap_or(0)
    }

    fn kids_row(&self) -> usize {
        1 + self.warn_rows()
    }

    fn fill(&mut self, details: Result<Details, String>, env: &Env) {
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
        if let Some(id) = self.play_target() {
            self.preplay = Some(env.data.preplay_job(id));
        }
    }

    fn apply_preplay(&mut self, pre: crate::data::Preplay, env: &Env) {
        use tv_core::outlook::*;
        let Some(id) = self.play_target() else {
            return;
        };
        let Some(facts) = pre.info.as_ref().and_then(StreamFacts::from_info) else {
            return;
        };
        let outlook = playback_outlook(&facts, &env.caps, &env.display);
        let server = ServerFacts {
            can_transcode: pre.can_transcode,
        };
        let allowed = env.data.transcode_allowed(&id.provider);
        let offer = transcode_offer(&outlook, &facts, &env.caps, &env.display, &server, allowed);
        let Some(sentence) = warning_sentence(&outlook) else {
            return;
        };
        let (target, note) = match &offer {
            Offer::Available(t) => (Some(t.clone()), None),
            other => (None, offer_sentence(other)),
        };
        let before = self.grid.focus();
        self.warn = Some(Warn {
            sentence,
            note,
            outlook,
            target,
            play_id: id,
        });
        self.layout(false);
        if before.row >= 1 {
            self.grid
                .set_focus(before.row + self.warn_rows(), before.col);
            self.anim.moved_to(self.grid.focus());
            self.anim.sync(&self.grid, true);
        }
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
        if crate::view_fixmatch::offered(&shown) && self.fixable {
            buttons.push(("Fix match".to_string(), ButtonKind::FixMatch));
        }
        let mut specs = vec![RowSpec::strip(buttons.len())];
        for _ in 0..self.warn_rows() {
            specs.push(RowSpec::strip(1));
        }
        if children > 0 {
            specs.push(RowSpec::strip(children));
        }
        let mut grid = FocusGrid::new(specs);
        grid.set_focus(0, 0);
        self.buttons = buttons;
        self.grid = grid;
        self.anim = FocusAnim::new();
        self.anim.sync(&self.grid, snap);
        self.xscroll.restore(ScrollSnapshot { offset: 0.0 });
        self.yscroll.restore(ScrollSnapshot { offset: 0.0 });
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
        self.base_dy = lay.vshift();
        self.view_h = lay.h;
        self.anchor = lay.anchor;
        self.dy = self.base_dy - self.yscroll.offset();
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

    fn sync_extent(&mut self, reduced: bool) {
        let content = RAIL_TOP + RAIL_H + self.base_dy + RAIL_PAD;
        let y_content = if content <= self.view_h {
            self.view_h
        } else {
            content + self.view_h * (1.0 - self.anchor)
        };
        self.yscroll.set_reduced(reduced);
        self.yscroll.set_extent(y_content, self.view_h);
        let x_view = self.view_w - 144.0 - self.dx;
        self.xscroll.set_reduced(reduced);
        self.xscroll
            .set_extent(self.children().len() as f32 * 340.0, x_view);
    }

    fn scroll_children_to_focus(&mut self, env: &Env) {
        let f = self.grid.focus();
        self.sync_extent(env.settings.reduced);
        self.yscroll.scroll_to(self.y_target());
        if f.row == self.kids_row() {
            let target = (f.col as f32 * 340.0 - 200.0).max(0.0);
            self.xscroll.scroll_to(target);
        }
    }

    fn y_target(&self) -> f32 {
        if self.grid.focus().row != self.kids_row() || self.children().is_empty() {
            return 0.0;
        }
        let top = RAIL_TOP + self.base_dy;
        let content = RAIL_TOP + RAIL_H + self.base_dy + RAIL_PAD;
        let spec = tv_core::scroll::ScrollSpec::new(content, self.view_h, self.anchor)
            .end_room(self.view_h * (1.0 - self.anchor));
        tv_core::scroll::scroll_target(&spec, top, RAIL_H)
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
                ButtonKind::FixMatch => Outcome::OpenFixMatch(Box::new(self.item.clone())),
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
        if f.row >= 1
            && f.row < self.kids_row()
            && let Some(w) = &self.warn
        {
            let transcode_row = f.row == 2;
            if transcode_row && let Some(t) = &w.target {
                return Outcome::PlayWith {
                    id: w.play_id.clone(),
                    option: Some(t.option_id()),
                    choice: tv_core::outlook::Choice::Transcoded {
                        because: w.outlook.clone(),
                        label: w.target_label().unwrap_or_default(),
                    },
                };
            }
            return Outcome::None;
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
        if let Some(job) = &mut self.preplay {
            if let Some(pre) = job.poll() {
                self.preplay = None;
                self.apply_preplay(pre, env);
            } else if !job.is_pending() {
                self.preplay = None;
            }
        }
        if let Some(job) = &mut self.job {
            if let Some(result) = job.poll() {
                self.job = None;
                self.fill(result, env);
            } else if !job.is_pending() {
                self.job = None;
                self.fill(Err("the source did not answer".into()), env);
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
        self.yscroll.step(dt);
        self.dy = self.base_dy - self.yscroll.offset();
        self.backdrop.step(dt);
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
        if !env.pointer_focus || self.grid.focus().row != self.kids_row() {
            self.scroll_children_to_focus(env);
        }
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
        if self.hits.row_at(at.1) != Some(self.kids_row()) && dx.abs() <= dy.abs() {
            return false;
        }
        self.sync_extent(env.settings.reduced);
        if direct {
            return self.xscroll.scroll_by(ScrollSource::TouchDrag, d);
        }
        let before = self.xscroll.target();
        self.xscroll.scroll_to(before + d);
        self.xscroll.target() != before
    }

    fn type_ahead(&mut self, c: char, env: &mut Env) -> bool {
        let f = self.grid.focus();
        if f.row != self.kids_row() {
            return false;
        }
        let n = self.children().len();
        let hit = (1..=n)
            .map(|d| (f.col + d) % n)
            .find(|i| self.children()[*i].title.to_lowercase().starts_with(c));
        match hit {
            Some(i) => self.focus_at(self.kids_row(), i, env),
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
