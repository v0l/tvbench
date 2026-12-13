use glass_bench_core::focus::{Focus, FocusGrid, RowSpec};
use glass_bench_core::geom::{Color, Rect};
use glass_bench_core::motion::{self, Crossfade};
use glass_bench_core::scroll::TimedGlide;
use glass_bench_render::{Painter, Renderer, TextAlign, TextStyle};
use glass_bench_ui::{Skin, Theme};
use tv_core::media::{MediaItem, MediaKind, Programme};

use crate::art;
use crate::layout::Layout;
use crate::stage::{Stage, poster_seed};

pub const INK: Color = Color::new(0.043, 0.063, 0.086, 1.0);
pub const PAPER: Color = Color::new(0.953, 0.933, 0.902, 1.0);
pub const TABS: [&str; 7] = [
    "Search", "Home", "Movies", "Shows", "Library", "Live", "Settings",
];

thread_local! {
    static HIGH_CONTRAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SCROLL_ANCHOR: std::cell::Cell<f32> = const { std::cell::Cell::new(tv_core::scroll::ANCHOR) };
    static POINTER_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub const WHEEL_GLIDE_SECS: f32 = 0.12;

pub fn wheel_glide() -> Option<TimedGlide> {
    Some(TimedGlide::new(WHEEL_GLIDE_SECS, motion::curve::SCROLL))
}

pub fn scroller() -> glass_bench_core::scroll::Scroller {
    glass_bench_core::scroll::Scroller::new(glass_bench_core::scroll::ScrollConfig {
        timed: Some(TimedGlide::new(motion::time::SCROLL, motion::curve::SCROLL)),
        ..Default::default()
    })
}

pub fn hits() -> glass_bench_core::router::Hits {
    glass_bench_core::router::Hits::with_scroller(scroller())
}

pub fn hover_lift(rest: f32) -> f32 {
    (skin().theme.focus.pointer_rest_cap - rest).max(0.0)
}

pub fn hover_fill(rest: f32) -> f32 {
    rest + hover_lift(rest)
}

pub fn pill_alpha(rest: f32, focused: bool) -> f32 {
    if !focused {
        rest
    } else if pointer_mode() {
        hover_fill(rest)
    } else {
        skin().theme.focus.fill
    }
}

pub fn keyboard_lit(focused: bool) -> bool {
    focused && !pointer_mode()
}

pub fn set_pointer_mode(on: bool) {
    POINTER_MODE.with(|c| c.set(on));
}

pub fn pointer_mode() -> bool {
    POINTER_MODE.with(|c| c.get())
}

pub fn set_high_contrast(on: bool) {
    HIGH_CONTRAST.with(|c| c.set(on));
}

pub fn set_scroll_anchor(anchor: f32) {
    SCROLL_ANCHOR.with(|c| c.set(anchor));
}

pub fn scroll_anchor() -> f32 {
    SCROLL_ANCHOR.with(|c| c.get())
}

pub fn high_contrast() -> bool {
    HIGH_CONTRAST.with(|c| c.get())
}

pub fn skin() -> Skin {
    Skin::new(cinema_theme(high_contrast())).with_pointer(pointer_mode())
}

pub const ROW_RADIUS: f32 = 24.0;

pub fn cinema_theme(high_contrast: bool) -> Theme {
    let mut theme = Theme::cinema().with_high_contrast(high_contrast);
    theme.list.row_radius = ROW_RADIUS;
    theme.spacing.scroll_anchor = scroll_anchor();
    theme
}

pub fn cinema_look(high_contrast: bool) -> glass_bench_ui::Look {
    glass_bench_ui::Look::from_theme(cinema_theme(high_contrast)).with_glass_rows()
}

pub fn row_style(high_contrast: bool) -> glass_bench_ui::SurfaceStyle {
    *cinema_look(high_contrast).style(glass_bench_ui::Surface::Row)
}

pub fn row_radius() -> f32 {
    cinema_theme(false).list.row_radius
}

pub fn row_radius_for(rect: Rect) -> f32 {
    row_radius().min(rect.w.min(rect.h) * 0.5)
}

pub fn paint_row(p: &mut Painter, rect: Rect, focus: f32) {
    let look = cinema_look(high_contrast());
    let w = glass_bench_ui::Weights {
        focus,
        pointer: pointer_mode(),
        ..Default::default()
    };
    let stack = look.style(glass_bench_ui::Surface::Row).resolve(&w);
    let mut cmds = Vec::new();
    glass_bench_ui::effects::expand_stack(
        &stack,
        rect,
        row_radius_for(rect),
        1.0,
        &look.colors(),
        look.quality,
        &mut cmds,
    );
    glass_bench_ui::effects::replay(&cmds, p);
}

pub fn row_ink(focus: f32) -> Color {
    let theme = cinema_theme(high_contrast());
    let f = if pointer_mode() { 0.0 } else { focus };
    theme.paper.mix(theme.ink, (f * theme.focus.text_flip).clamp(0.0, 1.0))
}

pub use glass_bench_ui::CardLook;

pub fn card_look(focus: f32) -> CardLook {
    CardLook::new(&skin(), focus)
}

pub fn hover_split(f: f32) -> (f32, f32) {
    skin().hover_split(f)
}

pub fn pill_focus(p: &mut Painter, rect: Rect, radius: f32, f: f32, rest: f32, glow: f32) -> f32 {
    glass_bench_ui::pill_focus(p, &skin(), rect, radius, f, rest, glow)
}

pub fn txt(a: f32) -> Color {
    skin().txt(a)
}

pub fn paper(a: f32) -> Color {
    PAPER.alpha(a)
}

#[derive(Default)]
pub struct FocusAnim(glass_bench_ui::FocusAnim);

impl std::ops::Deref for FocusAnim {
    type Target = glass_bench_ui::FocusAnim;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for FocusAnim {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl FocusAnim {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync(&mut self, grid: &FocusGrid, snap: bool) {
        self.0.sync(grid, snap);
    }

    pub fn moved_to(&mut self, f: Focus) {
        self.0.moved_to(f);
    }

    pub fn follow(&mut self, grid: &FocusGrid, before: Focus) {
        let now = grid.focus();
        if now != before {
            self.0.moved_to(now);
            self.0.sync(grid, false);
        }
    }

    pub fn blur(&mut self, grid: &FocusGrid) {
        let mut rows: Vec<RowSpec> = grid.rows().to_vec();
        let away = rows.len();
        rows.push(RowSpec::strip(1));
        let mut off = FocusGrid::new(rows);
        off.set_focus(away, 0);
        self.0.sync(&off, false);
    }

    pub fn look(&self, r: usize, c: usize, reduced: bool, drift: (f32, f32)) -> CardLook {
        let mut l = card_look(self.amt(r, c));
        l.shine = self.shine_at(r, c, reduced);
        l.drift = drift;
        l
    }
}

#[derive(Default)]
pub struct Backdrop {
    pub cross: Crossfade,
    last: Option<u64>,
    items: std::collections::HashMap<u64, MediaItem>,
}

impl Backdrop {
    pub fn show(&mut self, st: &mut Stage, item: &MediaItem, reduced: bool) {
        st.backdrop_for(item);
        let seed = Stage::backdrop_key(item);
        self.items.insert(seed, item.clone());
        if self.last != Some(seed) {
            self.last = Some(seed);
            self.cross.show(seed, reduced);
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.cross.step(dt);
    }

    fn layers(
        &self,
        st: &mut Stage,
        key: u64,
    ) -> (Option<crate::textures::Ready>, Option<crate::textures::Ready>) {
        let Some(item) = self.items.get(&key) else {
            return (None, None);
        };
        st.backdrop_for(item);
        st.tex.backdrop_layers(key)
    }

    fn draw(
        &self,
        st: &mut Stage,
        p: &mut Painter,
        rect: Rect,
        key: u64,
        alpha: f32,
    ) -> Option<Color> {
        let (under, over) = self.layers(st, key);
        let full =
            |r: &crate::textures::Ready| cover_uv(r.size, rect.w / rect.h.max(1.0), (0.5, 0.5));
        let mut accent = None;
        if let Some(r) = under {
            p.image(r.tex, rect, 0.0, full(&r), Color::WHITE.alpha(alpha * r.fade));
            accent = Some(r.accent);
        }
        if let Some(r) = over {
            p.image(r.tex, rect, 0.0, full(&r), Color::WHITE.alpha(alpha * r.fade));
            accent = Some(r.accent);
        }
        accent
    }

    pub fn paint(&self, st: &mut Stage, p: &mut Painter, rect: Rect, drift: (f32, f32)) -> Color {
        let mix = self.cross.mix();
        let mut accent = Color::new(0.5, 0.6, 0.9, 1.0);
        p.fill(rect, 0.0, INK);
        p.push_clip(rect);
        p.push_scale_about(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, 1.07);
        p.push_translate(drift.0, drift.1);
        match (self.cross.from, self.cross.to) {
            (Some(f), Some(t)) => {
                if let Some(a) = self.draw(st, p, rect, f, 1.0) {
                    accent = a;
                }
                if let Some(a) = self.draw(st, p, rect, t, mix) {
                    accent = accent.mix(a, mix);
                }
            }
            (_, Some(t)) => {
                if let Some(a) = self.draw(st, p, rect, t, 1.0) {
                    accent = a;
                }
            }
            _ => {}
        }
        p.pop_transform();
        p.pop_transform();
        p.pop_clip();
        accent
    }
}

pub fn cover_uv(tex_size: (u32, u32), dest_aspect: f32, focus: (f32, f32)) -> Rect {
    glass_bench_render::cover_uv(tex_size, dest_aspect, focus)
}

pub fn nav(
    st: &mut Stage,
    p: &mut Painter,
    anim: &FocusAnim,
    focus_row: Option<usize>,
    selected: usize,
) -> Vec<Rect> {
    glass(p, Rect::new(96.0, 44.0, 1214.0, 88.0), 44.0, 0.15);
    tab_bar(st, p, anim, focus_row, 100.0, 48.0, selected)
}

pub fn drift_for(t: f32, reduced: bool) -> (f32, f32) {
    if reduced {
        (0.0, 0.0)
    } else {
        motion::slow_drift(t, 38.0, 16.0)
    }
}

pub fn glass(p: &mut Painter, rect: Rect, radius: f32, dark: f32) {
    glass_bench_ui::glass(p, &skin(), rect, radius, dark);
}

pub fn row_scroll_thumb(p: &mut Painter, area: Rect, rows: usize, pitch: f32, offset_rows: f32) {
    let skin = skin();
    let t = &skin.theme.list;
    let metrics = glass_bench_ui::ListMetrics::new(rows, pitch, 0.0, 0);
    if let Some(thumb) =
        glass_bench_ui::scroll_thumb(t, area, &metrics, offset_rows * pitch)
    {
        p.fill(thumb, t.bar_width * 0.5, skin.paper(t.bar_alpha));
    }
}

pub fn panel_colors() -> (Color, Color) {
    glass_bench_ui::panel_colors(&skin())
}

pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    glass_bench_ui::contrast_ratio(a, b)
}

pub fn blur_ramp(p: &mut Painter, rect: Rect, bands: usize) {
    glass_bench_ui::blur_ramp(p, rect, bands);
}

pub fn tab_bar(
    st: &mut Stage,
    p: &mut Painter,
    anim: &FocusAnim,
    focus_row: Option<usize>,
    x: f32,
    y: f32,
    selected: usize,
) -> Vec<Rect> {
    glass_bench_ui::tab_bar(
        &mut st.r,
        p,
        &skin(),
        &TABS,
        &anim.0,
        focus_row,
        x,
        y,
        selected,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn button(
    st: &mut Stage,
    p: &mut Painter,
    label: &str,
    x: f32,
    y: f32,
    focus: f32,
    shine: Option<f32>,
    primary: bool,
    accent: Color,
) -> f32 {
    let w = glass_bench_ui::button(
        &mut st.r,
        p,
        &skin(),
        label,
        x,
        y,
        focus,
        shine,
        primary,
        accent,
    );
    if pointer_mode() && focus > 0.02 {
        let h = skin().theme.spacing.button_height;
        let rest = if primary { 0.16 } else { 0.12 };
        p.fill(
            Rect::new(x, y, w, h),
            h * 0.5,
            paper(hover_lift(rest) * focus.min(1.0)),
        );
    }
    w
}

pub fn clock(p: &mut Painter, text: &str, lay: &Layout) {
    clock_at(p, text, lay.right(), 70.0);
}

pub fn clock_at(p: &mut Painter, text: &str, x_right: f32, y: f32) {
    let s = TextStyle::new(30.0, 500, crate::ui::txt(0.75))
        .align(TextAlign::Right)
        .width(100.0);
    p.text(x_right - 100.0, y, text, s);
}

pub fn wall_clock_text() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

pub const PILL_H: f32 = 44.0;
pub const PILL_GAP: f32 = 12.0;

pub fn pill_width(st: &mut Stage, text: &str, size: f32) -> f32 {
    glass_bench_ui::pill_width(&mut st.r, &skin(), text, size)
}

pub fn pill_colors(solid: bool) -> (Color, Color, Color) {
    glass_bench_ui::pill_colors(&skin(), solid)
}

pub fn pill(
    st: &mut Stage,
    p: &mut Painter,
    x: f32,
    y: f32,
    h: f32,
    text: &str,
    solid: bool,
) -> f32 {
    glass_bench_ui::pill(&mut st.r, p, &skin(), x, y, h, text, solid)
}

#[allow(clippy::too_many_arguments)]
fn badge_row(
    audio: &AudioOut,
    r: &mut Renderer,
    p: &mut Painter,
    item: &MediaItem,
    x: f32,
    y: f32,
    width: f32,
    note: bool,
) -> f32 {
    let sk = skin();
    let badges = item.badges();
    if badges.badges.is_empty() {
        return 0.0;
    }
    let mut cx = x;
    for (i, b) in badges.shown(tv_core::badges::MAX_BADGES).iter().enumerate() {
        let w = glass_bench_ui::pill_width(r, &sk, &b.text, (PILL_H * 0.55).round());
        if cx + w > x + width {
            break;
        }
        glass_bench_ui::pill(
            r,
            p,
            &sk,
            cx,
            y,
            PILL_H,
            &b.text,
            b.kind == tv_core::badges::BadgeKind::Resolution && i == 0,
        );
        cx += w + PILL_GAP;
    }
    let mut h = PILL_H + 16.0;
    if note && let Some(n) = audio_note(audio, item) {
        p.text(
            x,
            y + h,
            &n,
            TextStyle::new(24.0, 500, crate::ui::txt(0.7))
                .width(width)
                .lines(1),
        );
        h += 24.0 * 1.25 + 10.0;
    }
    h + 4.0
}

pub type AudioOut = (u32, Vec<tv_core::badges::Bitstream>);

pub fn audio_note(audio: &AudioOut, item: &MediaItem) -> Option<String> {
    let choice = item.badges().best_audio?;
    choice.output_note(audio.0, &audio.1)
}

#[allow(clippy::too_many_arguments)]
pub fn hero_text(
    st: &mut Stage,
    p: &mut Painter,
    item: &MediaItem,
    x: f32,
    y: f32,
    width: f32,
    alpha: f32,
    title_size: f32,
    overview_lines: usize,
    bottom: f32,
    details: bool,
) -> f32 {
    let mut meta = item.meta_line();
    if let Some(sub) = &item.next_up {
        meta = format!("Next up {sub}   {meta}");
    }
    let sk = skin();
    let audio = st.audio_output.clone();
    let args = glass_bench_ui::HeroArgs {
        title: &item.title,
        meta,
        overview: item.overview.as_deref(),
        x,
        y,
        width,
        alpha,
        title_size,
        overview_lines,
        bottom,
    };
    glass_bench_ui::hero_text(&mut st.r, p, &sk, &args, &mut |r, p, y| {
        badge_row(&audio, r, p, item, x, y, width, details)
    })
}

pub fn message_fit(
    st: &mut Stage,
    p: &mut Painter,
    x: f32,
    y: f32,
    max_w: f32,
    title: &str,
    hint: &str,
) {
    glass_bench_ui::message_fit(&mut st.r, p, &skin(), x, y, max_w, title, hint);
}

pub fn clock_hm(secs: i64) -> String {
    let s = secs.max(0) % 86_400;
    format!("{:02}:{:02}", s / 3600, (s % 3600) / 60)
}

pub fn now_line(guide: &[Programme], now: i64) -> Option<(String, Option<String>)> {
    let current = guide
        .iter()
        .find(|p| now >= p.start_secs && now < p.end_secs)?;
    let next = guide.iter().find(|p| p.start_secs >= current.end_secs);
    Some((
        format!(
            "Now   {}   {} to {}",
            current.title,
            clock_hm(current.start_secs),
            clock_hm(current.end_secs)
        ),
        next.map(|n| format!("Next   {}   {}", n.title, clock_hm(n.start_secs))),
    ))
}

pub fn message(p: &mut Painter, x: f32, y: f32, title: &str, hint: &str) {
    glass_bench_ui::message(p, &skin(), x, y, title, hint);
}

#[allow(clippy::too_many_arguments)]
pub fn skeleton_row(p: &mut Painter, x: f32, y: f32, w: f32, h: f32, pitch: f32, n: usize, t: f32) {
    glass_bench_ui::skeleton_row(p, &skin(), x, y, w, h, pitch, n, t);
}

pub fn skeleton_column(p: &mut Painter, area: Rect, row_h: f32, gap: f32, t: f32, reduced: bool) {
    let s = Skin::new(skin().theme.with_reduced_motion(reduced)).with_pointer(pointer_mode());
    glass_bench_ui::skeleton_column(p, &s, area, row_h, gap, t);
}

pub fn corner_pills(st: &mut Stage, p: &mut Painter, item: &MediaItem, rect: Rect) {
    let badges = item.badges();
    let tile = badges.tile();
    let items: Vec<(&str, bool)> = tile
        .iter()
        .map(|b| (b.short(), b.kind == tv_core::badges::BadgeKind::Resolution))
        .collect();
    glass_bench_ui::corner_pills(
        &mut st.r,
        p,
        &skin(),
        rect,
        &items,
        item.progress().is_some(),
    );
}

pub fn tag_for(item: &MediaItem) -> Option<String> {
    match item.kind {
        MediaKind::Anime => Some(format!("{} episodes", item.child_count.unwrap_or(0))),
        MediaKind::Show => item.next_up.clone().map(|n| format!("Next {n}")),
        MediaKind::Album => Some(format!("{} tracks", item.child_count.unwrap_or(0))),
        MediaKind::Movie => item
            .runtime_secs
            .filter(|r| *r >= 60)
            .map(|r| format!("{} min", r / 60)),
        _ => None,
    }
}

pub fn card(st: &mut Stage, p: &mut Painter, item: &MediaItem, rect: Rect, look: CardLook) {
    card_captioned(st, p, item, rect, look, None);
}

pub fn caption_sub_y(rect: Rect, focus: f32) -> f32 {
    let s = skin();
    let c = &s.theme.card;
    rect.bottom() + c.title_gap + c.title_focus_lift * focus.clamp(0.0, 1.0) + c.title_size + 8.0
}

pub fn card_captioned(
    st: &mut Stage,
    p: &mut Painter,
    item: &MediaItem,
    rect: Rect,
    look: CardLook,
    sub: Option<&str>,
) {
    let (pa, pb) = art::placeholder_colors(poster_seed(item));
    let ready = st.poster_for(item, rect.w / rect.h.max(1.0), rect.w);
    let tag = tag_for(item);
    let art = glass_bench_ui::CardArt {
        title: &item.title,
        from: pa,
        to: pb,
        image: ready.map(|r| glass_bench_ui::CardImage {
            tex: r.tex,
            size: r.size,
            fade: r.fade,
            accent: r.accent,
        }),
        progress: item.progress(),
        tag: tag.as_deref(),
    };
    let clock = st.clock;
    glass_bench_ui::card(
        &mut st.r,
        p,
        &skin(),
        rect,
        &art,
        &look,
        clock,
        &mut |r, p| {
            let badges = item.badges();
            let tile = badges.tile();
            let items: Vec<(&str, bool)> = tile
                .iter()
                .map(|b| (b.short(), b.kind == tv_core::badges::BadgeKind::Resolution))
                .collect();
            glass_bench_ui::corner_pills(r, p, &skin(), rect, &items, item.progress().is_some());
        },
    );
    if let Some(sub) = sub {
        let (cx, cy) = rect.center();
        let f = look.focus.clamp(0.0, 1.25);
        p.push_scale_about(cx, cy, 1.0 + skin().theme.card.focus_scale_gain * f);
        p.text(
            rect.x + 4.0,
            caption_sub_y(rect, look.focus),
            sub,
            TextStyle::new(22.0, 500, crate::ui::txt(0.5))
                .width(rect.w)
                .lines(1),
        );
        p.pop_transform();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prog(title: &str, start: i64, end: i64) -> Programme {
        Programme::new(
            tv_core::media::MediaId::new("demo", "channel-1"),
            title,
            start,
            end,
        )
    }

    #[test]
    fn the_now_line_names_the_current_and_next_programme() {
        let guide = vec![
            prog("Harbour Forecast", 36_000, 37_800),
            prog("Tide Tables", 37_800, 39_600),
            prog("Gannet Cam Live", 39_600, 41_400),
        ];
        let (now, next) = now_line(&guide, 37_000).unwrap();
        assert!(now.starts_with("Now   Harbour Forecast"));
        assert_eq!(next.unwrap(), "Next   Tide Tables   10:30");
        let (now, next) = now_line(&guide, 39_700).unwrap();
        assert!(now.starts_with("Now   Gannet Cam Live"));
        assert_eq!(next, None);
        assert!(now_line(&guide, 35_000).is_none());
    }
}
