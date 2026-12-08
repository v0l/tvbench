use glass_bench_core::focus::{Focus, FocusGrid};
use glass_bench_core::geom::{Color, Rect};
use glass_bench_core::motion::{self, Crossfade};
use glass_bench_render::{Painter, TextAlign, TextStyle};
use glass_bench_ui::{Skin, Theme};
use tv_core::media::{MediaItem, MediaKind, Programme};

use crate::art;
use crate::layout::Layout;
use crate::stage::{Stage, poster_seed};

pub const INK: Color = Color::new(0.043, 0.063, 0.086, 1.0);
pub const PAPER: Color = Color::new(0.953, 0.933, 0.902, 1.0);
pub const TABS: [&str; 6] = ["Search", "Home", "Movies", "Shows", "Library", "Settings"];

static HIGH_CONTRAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static POINTER_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_pointer_mode(on: bool) {
    POINTER_MODE.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn pointer_mode() -> bool {
    POINTER_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_high_contrast(on: bool) {
    HIGH_CONTRAST.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn high_contrast() -> bool {
    HIGH_CONTRAST.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn skin() -> Skin {
    Skin::new(Theme::cinema().with_high_contrast(high_contrast())).with_pointer(pointer_mode())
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

    pub fn look(&self, r: usize, c: usize, reduced: bool, drift: (f32, f32)) -> CardLook {
        let mut l = CardLook::new(self.amt(r, c));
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

    fn ready(&self, st: &mut Stage, key: u64) -> Option<crate::textures::Ready> {
        let item = self.items.get(&key)?;
        st.backdrop_for(item)
    }

    pub fn paint(&self, st: &mut Stage, p: &mut Painter, rect: Rect, drift: (f32, f32)) -> Color {
        let mix = self.cross.mix();
        let mut accent = Color::new(0.5, 0.6, 0.9, 1.0);
        p.fill(rect, 0.0, INK);
        p.push_clip(rect);
        p.push_scale_about(rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, 1.07);
        p.push_translate(drift.0, drift.1);
        let full =
            |r: &crate::textures::Ready| cover_uv(r.size, rect.w / rect.h.max(1.0), (0.5, 0.5));
        match (self.cross.from, self.cross.to) {
            (Some(f), Some(t)) => {
                if let Some(r) = self.ready(st, f) {
                    p.image(r.tex, rect, 0.0, full(&r), Color::WHITE.alpha(r.fade));
                    accent = r.accent;
                }
                if let Some(r) = self.ready(st, t) {
                    p.image(r.tex, rect, 0.0, full(&r), Color::WHITE.alpha(mix * r.fade));
                    accent = accent.mix(r.accent, mix);
                }
            }
            (_, Some(t)) => {
                if let Some(r) = self.ready(st, t) {
                    p.image(r.tex, rect, 0.0, full(&r), Color::WHITE.alpha(r.fade));
                    accent = r.accent;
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
    glass(p, Rect::new(96.0, 44.0, 1180.0, 88.0), 44.0, 0.15);
    tab_bar(st, p, anim, focus_row, 110.0, 48.0, selected)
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
    glass_bench_ui::button(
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
    )
}

pub fn clock(p: &mut Painter, text: &str, lay: &Layout) {
    clock_at(p, text, lay.right(), 70.0);
}

pub fn clock_at(p: &mut Painter, text: &str, x_right: f32, y: f32) {
    let s = TextStyle::new(30.0, 500, crate::ui::txt(0.75))
        .align(TextAlign::Right)
        .width(200.0);
    p.text(x_right - 200.0, y, text, s);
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

fn badge_row(
    st: &mut Stage,
    p: &mut Painter,
    item: &MediaItem,
    x: f32,
    y: f32,
    width: f32,
    note: bool,
) -> f32 {
    let badges = item.badges();
    if badges.badges.is_empty() {
        return 0.0;
    }
    let mut cx = x;
    for (i, b) in badges.shown(tv_core::badges::MAX_BADGES).iter().enumerate() {
        let w = pill_width(st, &b.text, (PILL_H * 0.55).round());
        if cx + w > x + width {
            break;
        }
        pill(
            st,
            p,
            cx,
            y,
            PILL_H,
            &b.text,
            b.kind == tv_core::badges::BadgeKind::Resolution && i == 0,
        );
        cx += w + PILL_GAP;
    }
    let mut h = PILL_H + 16.0;
    if note && let Some(n) = audio_note(item) {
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

static AUDIO_OUTPUT: std::sync::Mutex<Option<(u32, Vec<tv_core::badges::Bitstream>)>> =
    std::sync::Mutex::new(None);

pub fn set_audio_output(max_channels: u32, takes: Vec<tv_core::badges::Bitstream>) {
    *AUDIO_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = Some((max_channels, takes));
}

pub fn clear_audio_output() {
    *AUDIO_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn audio_output() -> (u32, Vec<tv_core::badges::Bitstream>) {
    use lumina_video_core::audio_policy::AudioCodec;
    use tv_core::badges::Bitstream;
    if let Some(o) = AUDIO_OUTPUT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return o;
    }
    let sink = lumina_video_core::audio_policy::last_sink_caps();
    let takes = sink
        .passthrough
        .iter()
        .filter_map(|c| match c {
            AudioCodec::Ac3 => Some(Bitstream::Ac3),
            AudioCodec::Eac3 => Some(Bitstream::Eac3),
            AudioCodec::Dts => Some(Bitstream::Dts),
            AudioCodec::DtsHd => Some(Bitstream::DtsHd),
            AudioCodec::TrueHd => Some(Bitstream::TrueHd),
            _ => None,
        })
        .collect();
    (sink.max_channels, takes)
}

pub fn audio_note(item: &MediaItem) -> Option<String> {
    let choice = item.badges().best_audio?;
    let (max, takes) = audio_output();
    choice.output_note(max, &takes)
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
    let mut y = y;
    p.push_alpha(alpha);
    let mut title = TextStyle::new(title_size, 700, PAPER)
        .width(width)
        .lines(2)
        .leading(1.05);
    if st.r.measure_text(&item.title, &title).lines > 1 {
        title.size = (title_size * 0.82).round();
    }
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
        TextStyle::new(28.0, 500, crate::ui::txt(0.8))
            .width(width)
            .lines(1),
    );
    y += 28.0 * 1.25 + 14.0;
    y += badge_row(st, p, item, x, y, width, details);
    if let Some(o) = &item.overview {
        let line_h = 30.0 * 1.35;
        let fit = ((bottom - y) / line_h).floor().max(0.0) as usize;
        let lines = overview_lines.min(fit);
        if lines > 0 {
            let style = TextStyle::new(30.0, 400, crate::ui::txt(0.78))
                .width(width.min(820.0))
                .lines(lines)
                .leading(1.35);
            let m = st.r.measure_text(o, &style);
            p.text(x, y, o, style);
            y += m.height;
        }
    }
    p.pop_alpha();
    y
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

#[cfg(test)]
mod tests {
    use super::*;

    fn prog(title: &str, start: i64, end: i64) -> Programme {
        Programme {
            channel: tv_core::media::MediaId::new("demo", "channel-1"),
            title: title.to_string(),
            start_secs: start,
            end_secs: end,
        }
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

pub fn message(p: &mut Painter, x: f32, y: f32, title: &str, hint: &str) {
    glass_bench_ui::message(p, &skin(), x, y, title, hint);
}

#[allow(clippy::too_many_arguments)]
pub fn skeleton_row(p: &mut Painter, x: f32, y: f32, w: f32, h: f32, pitch: f32, n: usize, t: f32) {
    glass_bench_ui::skeleton_row(p, &skin(), x, y, w, h, pitch, n, t);
}

pub fn corner_pills(st: &mut Stage, p: &mut Painter, item: &MediaItem, rect: Rect) {
    let badges = item.badges();
    let h = (rect.h * 0.11).clamp(26.0, 36.0);
    let size = (h * 0.55).round();
    let tile = badges.tile();
    let room = rect.w - 28.0;
    let mut widths = Vec::new();
    let mut used = 0.0;
    for b in &tile {
        let w = pill_width(st, b.short(), size);
        let need = used + w + if widths.is_empty() { 0.0 } else { 8.0 };
        if need > room {
            break;
        }
        used = need;
        widths.push(w);
    }
    let lift = if item.progress().is_some() {
        44.0
    } else {
        20.0
    };
    let top = rect.bottom() - lift - h;
    let mut x = rect.x + 14.0;
    for (i, w) in widths.iter().enumerate() {
        let b = tile[i];
        pill(
            st,
            p,
            x,
            top,
            h,
            b.short(),
            b.kind == tv_core::badges::BadgeKind::Resolution,
        );
        x += w + 8.0;
    }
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

#[derive(Clone, Copy)]
pub struct CardLook {
    pub focus: f32,
    pub shine: Option<f32>,
    pub dim: f32,
    pub drift: (f32, f32),
    pub title_below: bool,
    pub radius: f32,
    pub badges: bool,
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
            badges: true,
        }
    }
}

pub fn card(st: &mut Stage, p: &mut Painter, item: &MediaItem, rect: Rect, look: CardLook) {
    let f = look.focus.clamp(0.0, 1.25);
    let fc = f.min(1.0);
    let radius = look.radius;
    let (cx, cy) = rect.center();
    p.push_scale_about(cx, cy, 1.0 + 0.11 * f);
    let (pa, pb) = art::placeholder_colors(poster_seed(item));
    let ready = st.poster_for(item, rect.w / rect.h.max(1.0));
    let accent = ready
        .map(|r| r.accent)
        .unwrap_or(pb.mix(Color::WHITE, 0.35));
    if fc > 0.02 {
        p.shadow(
            rect,
            radius,
            30.0 + 80.0 * fc,
            Color::BLACK.alpha(0.6 * fc),
            0.0,
            12.0 + 34.0 * fc,
        );
        if pointer_mode() {
            p.ring(rect.inflate(4.0), radius + 4.0, 4.0, paper(0.95 * fc));
        } else {
            p.glow(
                rect.inflate(6.0 * fc),
                radius + 6.0,
                50.0 + 50.0 * fc,
                accent.alpha(0.75 * fc),
            );
        }
    } else {
        p.shadow(rect, radius, 22.0, Color::BLACK.alpha(0.35), 0.0, 8.0);
    }
    p.gradient(rect, radius, pa, pb, 160.0);
    let initial: String = item
        .title
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_default();
    let letter_a = 0.22 * (1.0 - ready.map(|r| r.fade).unwrap_or(0.0));
    if letter_a > 0.004 {
        p.text(
            rect.x,
            rect.y + rect.h * 0.28,
            &initial,
            TextStyle::new(rect.h * 0.34, 700, crate::ui::txt(letter_a))
                .width(rect.w)
                .align(TextAlign::Center),
        );
    }
    match ready {
        Some(r) => {
            let par = 0.03 * fc;
            let fx = (0.5 + par * (look.drift.0 / 16.0)).clamp(0.0, 1.0);
            let fy = (0.35 + par * (look.drift.1 / 16.0)).clamp(0.0, 1.0);
            p.image_cover(
                r.tex,
                r.size,
                rect,
                radius,
                (fx, fy),
                Color::WHITE.alpha(r.fade),
            );
        }
        None => {
            let sweep = ((look.drift.0 * 0.0 + st.clock) * 0.7).rem_euclid(1.6) / 1.6;
            p.push_clip(rect);
            p.shine(rect, radius, sweep, paper(0.12));
            p.pop_clip();
        }
    }
    if look.dim > 0.0 {
        let dim = if high_contrast() {
            look.dim * 0.4
        } else {
            look.dim
        };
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
    if let Some(tag) = tag_for(item) {
        let style = TextStyle::new(22.0, 700, crate::ui::txt(0.95));
        let tw = st.r.measure_text(&tag, &style).width;
        let chip = Rect::new(rect.x + 14.0, rect.y + 14.0, tw + 28.0, 40.0);
        p.fill(chip, 20.0, INK.alpha(0.55));
        p.ring(chip, 20.0, 1.0, paper(0.2));
        p.text(chip.x + 14.0, chip.y + 7.0, &tag, style.width(tw + 4.0));
    }
    if look.badges {
        corner_pills(st, p, item, rect);
    }
    if fc > 0.02 && high_contrast() {
        p.ring(rect.inflate(7.0), radius + 7.0, 6.0, Color::WHITE.alpha(fc));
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
        let style = TextStyle::new(26.0, if fc > 0.5 { 700 } else { 500 }, crate::ui::txt(a))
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
