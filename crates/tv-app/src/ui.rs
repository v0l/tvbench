use tv_core::geom::{Color, Rect};
use tv_core::media::{MediaItem, MediaKind};
use tv_render::{Painter, TextAlign, TextStyle};

use crate::art;
use crate::stage::{Stage, has_poster, poster_seed};

pub const INK: Color = Color::new(0.043, 0.063, 0.086, 1.0);
pub const PAPER: Color = Color::new(0.953, 0.933, 0.902, 1.0);

pub fn paper(a: f32) -> Color {
    PAPER.alpha(a)
}

pub fn tag_for(item: &MediaItem) -> Option<String> {
    match item.kind {
        MediaKind::Anime => Some(format!("{} episodes", item.child_count.unwrap_or(0))),
        MediaKind::Show => item.next_up.clone().map(|n| format!("Next {n}")),
        MediaKind::Album => Some(format!("{} tracks", item.child_count.unwrap_or(0))),
        MediaKind::Movie => item.runtime_secs.map(|r| format!("{} min", r / 60)),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub struct CardLook {
    pub focus: f32,
    pub shine: Option<f32>,
    pub dim: f32,
    pub drift: (f32, f32),
    pub title_below: bool,
    pub radius: f32,
}

impl CardLook {
    pub fn new(focus: f32) -> Self {
        Self {
            focus,
            shine: None,
            dim: 0.3,
            drift: (0.0, 0.0),
            title_below: true,
            radius: 20.0,
        }
    }
}

pub fn card(st: &mut Stage, p: &mut Painter, item: &MediaItem, rect: Rect, look: CardLook) {
    let f = look.focus.clamp(0.0, 1.25);
    let fc = f.min(1.0);
    let radius = look.radius;
    let (tex, accent) = st.poster_for(item);
    let (cx, cy) = rect.center();
    p.push_scale_about(cx, cy, 1.0 + 0.11 * f);
    if fc > 0.02 {
        p.shadow(
            rect,
            radius,
            30.0 + 80.0 * fc,
            Color::BLACK.alpha(0.6 * fc),
            0.0,
            12.0 + 34.0 * fc,
        );
        p.glow(
            rect.inflate(6.0 * fc),
            radius + 6.0,
            50.0 + 50.0 * fc,
            accent.alpha(0.75 * fc),
        );
    } else {
        p.shadow(rect, radius, 22.0, Color::BLACK.alpha(0.35), 0.0, 8.0);
    }
    if has_poster(item) {
        let par = 0.03 * fc;
        let ux = 0.03 + par * (look.drift.0 / 16.0) * 0.5;
        let uy = 0.03 + par * (look.drift.1 / 16.0) * 0.5;
        let uv = if rect.w > rect.h {
            Rect::new(0.02 + ux * 0.3, 0.03 + uy * 0.3, 0.96, 0.94)
        } else {
            Rect::new(ux, uy, 0.94, 0.94)
        };
        p.image(tex, rect, radius, uv, Color::WHITE);
    } else {
        let seed = poster_seed(item);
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
    if look.dim > 0.0 {
        p.fill(rect, radius, INK.alpha(look.dim * (1.0 - fc)));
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
    if let Some(tag) = tag_for(item) {
        let style = TextStyle::new(22.0, 700, paper(0.95));
        let tw = st.r.measure_text(&tag, &style).width;
        let chip = Rect::new(rect.x + 14.0, rect.y + 14.0, tw + 28.0, 40.0);
        p.fill(chip, 20.0, INK.alpha(0.55));
        p.ring(chip, 20.0, 1.0, paper(0.2));
        p.text(chip.x + 14.0, chip.y + 7.0, &tag, style.width(tw + 4.0));
    }
    if fc > 0.02 {
        p.ring(rect.inflate(1.0), radius, 3.0, paper(0.10 * fc));
        p.ring(
            rect.inflate(-2.0),
            radius - 2.0,
            3.0,
            accent.mix(Color::WHITE, 0.4).alpha(0.38 * fc),
        );
    }
    if let Some(s) = look.shine {
        p.shine(rect, radius, s, paper(0.34));
    }
    if look.title_below {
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
