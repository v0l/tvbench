use tv_core::focus::{Action, FocusGrid, Key, RowSpec};
use tv_core::geom::{Color, Rect};
use tv_core::media::{MediaId, MediaItem, MediaKind};
use tv_core::motion::{Tween, curve, time};
use tv_core::provider::Details;
use tv_render::{Painter, TextStyle};

use crate::app::Env;
use crate::data::first_children_playable;
use crate::stage::Stage;
use crate::ui::{self, Backdrop, FocusAnim, H, INK, W, paper};
use crate::view_home::Outcome;

pub const POSTER: Rect = Rect::new(120.0, 220.0, 320.0, 480.0);

pub struct DetailsView {
    pub item: MediaItem,
    pub details: Option<Details>,
    pub error: Option<String>,
    pub grid: FocusGrid,
    pub anim: FocusAnim,
    pub backdrop: Backdrop,
    pub enter: Tween,
    pub from: Rect,
    pub t: f32,
    pub closing: bool,
    xscroll: Tween,
    buttons: Vec<(String, ButtonKind)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonKind {
    Play,
    Resume,
    Watched,
    Favourite,
}

impl DetailsView {
    pub fn new(
        item: MediaItem,
        details: Result<Details, String>,
        from: Rect,
        env: &Env,
    ) -> DetailsView {
        let (d, err) = match details {
            Ok(d) => (Some(d), None),
            Err(e) => (None, Some(e)),
        };
        let shown = d
            .as_ref()
            .map(|d| d.item.clone())
            .unwrap_or_else(|| item.clone());
        let mut buttons = Vec::new();
        let playable = shown.kind.is_playable()
            || d.as_ref()
                .map(|d| first_children_playable(&d.children).is_some())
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
        let children = d.as_ref().map(|d| d.children.len()).unwrap_or(0);
        let mut specs = vec![RowSpec::strip(buttons.len())];
        if children > 0 {
            specs.push(RowSpec::strip(children));
        }
        let mut grid = FocusGrid::new(specs);
        grid.set_focus(0, 0);
        let mut anim = FocusAnim::new();
        anim.sync(&grid, true);
        let mut enter = Tween::new(0.0);
        let dur = if env.settings.reduced {
            0.0
        } else {
            time::SCREEN
        };
        enter.retarget(1.0, dur, curve::SCREEN);
        DetailsView {
            item: shown,
            details: d,
            error: err,
            grid,
            anim,
            backdrop: Backdrop::default(),
            enter,
            from,
            t: 0.0,
            closing: false,
            xscroll: Tween::new(0.0),
            buttons,
        }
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

    pub fn progress(&self) -> f32 {
        self.enter.value()
    }

    pub fn poster_rect(&self) -> Rect {
        self.from.lerp(&POSTER, self.enter.value())
    }

    fn children(&self) -> &[MediaItem] {
        self.details
            .as_ref()
            .map(|d| d.children.as_slice())
            .unwrap_or(&[])
    }

    pub fn press(&mut self, key: Key, env: &mut Env) -> Outcome {
        if self.closing {
            return Outcome::None;
        }
        match self.grid.press(key) {
            Action::Moved => {
                let f = self.grid.focus();
                self.anim.moved_to(f);
                self.anim.sync(&self.grid, false);
                if f.row == 1 {
                    let target = (f.col as f32 * 340.0 - 200.0).max(0.0);
                    let max = (self.children().len() as f32 * 340.0 - (W - 240.0)).max(0.0);
                    let dur = if env.settings.reduced {
                        0.0
                    } else {
                        time::SCROLL
                    };
                    self.xscroll.retarget(target.min(max), dur, curve::SCROLL);
                }
                Outcome::None
            }
            Action::Back => {
                self.start_close(env);
                Outcome::None
            }
            Action::Select => self.select(),
            _ => Outcome::None,
        }
    }

    fn select(&mut self) -> Outcome {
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
        self.t += dt;
        self.anim.step(dt, env.settings.reduced);
        self.enter.step(dt);
        self.xscroll.step(dt);
        self.backdrop.step(dt);
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let reduced = env.settings.reduced;
        let e = self.enter.value();
        self.backdrop.show(st, &self.item, reduced);
        let drift = ui::drift_for(self.t, reduced);
        let accent = self.backdrop.paint(st, p, Rect::new(0.0, 0.0, W, H), drift);
        p.snapshot_backdrop();
        p.push_alpha(e);
        p.blurred_backdrop(Rect::new(0.0, 0.0, W, H), 0.0, 0.85);
        p.fill(Rect::new(0.0, 0.0, W, H), 0.0, INK.alpha(0.5));
        p.gradient(
            Rect::new(0.0, 0.0, W, 300.0),
            0.0,
            INK.alpha(0.6),
            INK.alpha(0.0),
            180.0,
        );
        p.gradient(
            Rect::new(0.0, 600.0, W, 480.0),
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
        look.radius = 20.0 + 8.0 * e;
        ui::card(st, p, &self.item, pr, look);

        let tx = 520.0;
        let slide = (1.0 - e) * 60.0;
        let text_a = ((e - 0.35) / 0.65).clamp(0.0, 1.0);
        p.push_alpha(text_a);
        p.push_translate(slide, 0.0);
        let kind = self.item.kind.label().to_string();
        p.text(
            tx,
            220.0,
            &kind,
            TextStyle::new(28.0, 500, paper(0.7)).width(600.0),
        );
        let end = ui::hero_text(st, p, &self.item, tx, 262.0, 1180.0, 1.0, 76.0, 4);
        let mut by = end + 34.0;
        if let Some(err) = &self.error {
            ui::message(p, tx, by, "Details could not load.", err);
            by += 130.0;
        }
        let mut bx = tx;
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
            bx += w + 20.0;
        }
        if !self.item.cast.is_empty() {
            let line = format!("Cast   {}", self.item.cast.join(", "));
            p.text(
                tx,
                by + 118.0,
                &line,
                TextStyle::new(26.0, 400, paper(0.62))
                    .width(1100.0)
                    .lines(1),
            );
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
            p.text(96.0, 790.0, title, TextStyle::new(34.0, 700, paper(0.9)));
            p.push_clip(Rect::new(0.0, 820.0, W, 260.0));
            let sx = self.xscroll.value();
            for (i, c) in kids.iter().enumerate() {
                let x = 96.0 + i as f32 * 340.0 - sx;
                if x > W || x < -340.0 {
                    continue;
                }
                let rect = Rect::new(x, 850.0, 312.0, 175.0);
                let look = self.anim.look(1, i, reduced, drift);
                ui::card(st, p, c, rect, look);
            }
            p.pop_clip();
            p.pop_alpha();
        }
        let _ = Color::WHITE;
        let _: Option<MediaId> = None;
    }
}
