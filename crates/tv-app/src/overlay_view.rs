use tv_core::geom::{Color, Rect};
use tv_core::motion::{Tween, curve, time};
use glass_bench_render::{Painter, TextAlign, TextStyle};

use crate::layout::Layout;
use crate::overlay::{self, Chip, Focus, Menu, Overlay};
use crate::playback::{Flow, Phase, Session};
use crate::playback_info::PlaybackInfo;
use crate::stage::Stage;
use crate::theme::Hue;
use crate::ui::{ink, glass, paper, txt};

pub const BAR_PAD: f32 = 28.0;
pub const BAR_VPAD: f32 = 18.0;
pub const CHIP_H: f32 = 56.0;
pub const CHIP_W: f32 = 88.0;
pub const CHIP_GAP: f32 = 10.0;
pub const ROW_PITCH: f32 = CHIP_H + CHIP_GAP;
pub const TITLE_H: f32 = 36.0;
pub const SEEK_ROW_H: f32 = 30.0;
pub const SEEK_H: f32 = 10.0;
pub const TIME_W: f32 = 104.0;
pub const BAR_H: f32 = BAR_VPAD * 2.0 + TITLE_H + 6.0 + SEEK_ROW_H + 10.0 + CHIP_H;
pub const LEFT_CHIPS: usize = 5;
pub const MENU_ROW_H: f32 = 76.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerHits {
    pub chips: Vec<(Chip, Rect)>,
    pub seek: Option<Rect>,
    pub menu: Vec<(usize, Rect)>,
    pub menu_rect: Option<Rect>,
    pub skip: Option<Rect>,
    pub card: Option<Rect>,
    pub bar: Option<Rect>,
    pub programme: Option<Rect>,
    pub panel_back: Option<Rect>,
    pub tabs: Vec<(Menu, Rect)>,
    pub list_area: Vec<Rect>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subtitle {
    pub text: String,
    pub size: f32,
    pub lines_from_bottom: f32,
    pub background: bool,
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub detail: String,
    pub selected: bool,
    pub disabled: Option<String>,
}

pub struct View<'a> {
    pub session: &'a Session,
    pub overlay: &'a Overlay,
    pub chips: &'a [Chip],
    pub menu: Option<(Menu, Vec<MenuItem>)>,
    pub info_tabs: Vec<Menu>,
    pub subtitle: Option<&'a Subtitle>,
    pub episode_line: Option<&'a str>,
    pub volume: u32,
    pub muted: bool,
    pub speed: f32,
    pub aspect: &'a str,
    pub end_clock: Option<&'a str>,
    pub fade: f32,
    pub thumb: Option<&'a tv_core::playback::Trickplay>,
    pub stats: Option<&'a PlaybackInfo>,
    pub synopsis: Option<&'a str>,
    pub programme: Option<&'a crate::live::ProgrammeInfo>,
    pub reduced: bool,
    pub key_hints: bool,
    pub info_scroll: &'a [crate::list_scroll::ListScroll; 2],
    pub menu_scroll: &'a crate::list_scroll::ListScroll,
}

pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn chip_short(chip: Chip, v: &View) -> String {
    match chip {
        Chip::PlayPause => {
            if v.session.phase == Phase::Paused {
                "Play".into()
            } else {
                "Pause".into()
            }
        }
        Chip::Previous => "Prev".into(),
        Chip::Next => "Next".into(),
        Chip::Back10 => "-10".into(),
        Chip::Forward30 => "+30".into(),
        Chip::Volume => {
            if v.muted {
                "Mute".into()
            } else {
                "Vol".into()
            }
        }
        Chip::Audio => "Audio".into(),
        Chip::Subtitles => "Subs".into(),
        Chip::Quality => "Qual".into(),
        Chip::Speed => speed_text(v.speed),
        Chip::Aspect => v.aspect.to_string(),
        Chip::Info => "Info".into(),
    }
}

pub fn chip_label(chip: Chip, v: &View) -> String {
    match chip {
        Chip::PlayPause => {
            if v.session.phase == Phase::Paused {
                "Play".into()
            } else {
                "Pause".into()
            }
        }
        Chip::Previous => "Previous".into(),
        Chip::Next => "Next".into(),
        Chip::Back10 => "Back 10 s".into(),
        Chip::Forward30 => "Forward 30 s".into(),
        Chip::Volume => {
            if v.muted {
                "Muted".into()
            } else {
                format!("Volume {}", v.volume)
            }
        }
        Chip::Audio => "Audio".into(),
        Chip::Subtitles => "Subtitles".into(),
        Chip::Quality => match v.session.stream_info.as_ref() {
            Some(i) => format!("Quality, {}", stream_tag(i)),
            None => "Quality".into(),
        },
        Chip::Speed => format!("Speed {}", speed_text(v.speed)),
        Chip::Aspect => format!("Picture {}", v.aspect),
        Chip::Info if v.key_hints => "Info (I)".into(),
        Chip::Info => "Info".into(),
    }
}

pub fn speed_text(s: f32) -> String {
    if (s - s.round()).abs() < 0.001 {
        format!("{}x", s as u32)
    } else {
        format!("{s:.2}x").trim_end_matches('0').to_string()
    }
}

pub struct Fade {
    pub tween: Tween,
}

impl Fade {
    pub fn new() -> Fade {
        Fade {
            tween: Tween::new(0.0),
        }
    }

    pub fn follow(&mut self, visible: bool, reduced: bool) {
        let to = if visible { 1.0 } else { 0.0 };
        if (self.tween.target() - to).abs() > 0.001 {
            self.tween.retarget(
                to,
                if reduced { 0.0 } else { time::FADE_IN },
                curve::FADE_IN,
            );
        }
    }

    pub fn step(&mut self, dt: f32) {
        self.tween.step(dt);
    }

    pub fn value(&self) -> f32 {
        self.tween.value()
    }
}

impl Default for Fade {
    fn default() -> Self {
        Self::new()
    }
}

fn pill(p: &mut Painter, rect: Rect, focused: bool, accent: Color, hc: bool) {
    let r = rect.h * 0.5;
    if focused {
        p.glow(rect, r, 40.0, accent.alpha(0.5));
        p.fill(rect, r, paper(0.96));
    } else if hc {
        p.fill(rect, r, ink().alpha(0.96));
        p.ring(rect, r, 2.0, paper(0.8));
    } else {
        p.fill(rect, r, paper(0.12));
        p.ring(rect, r, 1.5, paper(0.2));
    }
}

pub struct Placed {
    pub chips: Vec<(Chip, Rect)>,
    pub bar: Rect,
    pub seek: Rect,
}

pub fn place(st: &mut Stage, v: &View, lay: &Layout) -> Placed {
    let _ = st;
    let col_w = lay.col_w();
    let x = lay.col_x();
    let inner = col_w - BAR_PAD * 2.0;
    let bar_h = BAR_H;
    let bottom = lay.h - 48.0;
    let bar = Rect::new(x, bottom - bar_h, col_w, bar_h);
    let chips_y = bar.bottom() - BAR_VPAD - CHIP_H;
    let n = v.chips.len();
    let left_n = n.min(LEFT_CHIPS);
    let mut out = Vec::new();
    for (i, c) in v.chips.iter().enumerate() {
        let cx = if i < left_n {
            x + BAR_PAD + i as f32 * (CHIP_W + CHIP_GAP)
        } else {
            let from_right = n - i;
            x + col_w - BAR_PAD - from_right as f32 * CHIP_W - (from_right - 1) as f32 * CHIP_GAP
        };
        out.push((*c, Rect::new(cx, chips_y, CHIP_W, CHIP_H)));
    }
    let seek_y = bar.y + BAR_VPAD + TITLE_H + 6.0 + (SEEK_ROW_H - SEEK_H) * 0.5;
    let seek = Rect::new(
        x + BAR_PAD + TIME_W + 12.0,
        seek_y,
        (inner - (TIME_W + 12.0) * 2.0).max(40.0),
        SEEK_H,
    );
    Placed {
        chips: out,
        bar,
        seek,
    }
}

pub fn paint(st: &mut Stage, p: &mut Painter, v: &View, lay: &Layout, accent: Color) -> PlayerHits {
    let mut hits = PlayerHits::default();
    let s = v.session;
    let hc = crate::ui::high_contrast();
    let fade = v.fade.clamp(0.0, 1.0);

    let placed = place(st, v, lay);
    let rest = lay.h - 48.0;
    let menu_open = v.menu.is_some();
    let card_h = crate::programme_card::card_height(lay.stacked());
    let card_open = v.programme.is_some() && !menu_open && !s.audio_only;
    let card_lift = if card_open { card_h + 16.0 } else { 0.0 };
    let ceiling = rest - fade * (rest - placed.bar.y + card_lift) - 24.0;
    if let Some(sub) = v.subtitle {
        paint_subtitle(st, p, sub, lay, placed.bar.h + 96.0, fade > 0.5);
    }
    if !menu_open {
        if matches!(
            s.flow,
            Flow::Buffering(_) | Flow::Switching | Flow::Recovering(_)
        ) {
            paint_spinner(st, p, s, lay, ceiling);
        }
        if s.flow == Flow::Stalled {
            paint_stalled(st, p, lay, ceiling);
        }
        if let Some(sk) = skip_label(s) {
            hits.skip = Some(paint_skip(
                st,
                p,
                &sk,
                v.overlay.skip_focused,
                lay,
                accent,
                ceiling,
            ));
        }
        if let Some(left) = s.countdown
            && let Some(n) = &s.next
        {
            hits.card = Some(paint_next_card(
                st,
                p,
                n,
                left,
                v.overlay.card_focused,
                lay,
                accent,
                ceiling,
            ));
        }
    }
    if fade <= 0.01 {
        return hits;
    }
    p.push_alpha(fade);
    let dim = Rect::new(
        lay.full.x,
        placed.bar.y - 140.0,
        lay.full.w,
        lay.full.bottom() - placed.bar.y + 140.0,
    );
    p.gradient(dim, 0.0, ink().alpha(0.0), ink().alpha(0.82), 180.0);
    glass(p, placed.bar, 36.0, 0.58);

    let x = placed.bar.x + BAR_PAD;
    let inner = placed.bar.w - BAR_PAD * 2.0;
    let caption = match v.overlay.focus {
        Focus::Bar(i) if !v.overlay.skip_focused && !v.overlay.card_focused => {
            placed.chips.get(i).map(|(c, _)| chip_label(*c, v))
        }
        _ => None,
    };
    paint_title(st, p, v, x, placed.bar.y + BAR_VPAD, inner, caption);
    paint_seek(st, p, v, &placed, accent);
    let focus_chip = match v.overlay.focus {
        Focus::Bar(i) if !v.overlay.skip_focused && !v.overlay.card_focused => Some(i),
        _ => None,
    };
    for (i, (chip, rect)) in placed.chips.iter().enumerate() {
        let f = focus_chip == Some(i);
        pill(p, *rect, f, accent, hc);
        let c = if f { ink() } else { paper(0.95) };
        let speed = speed_text(v.speed);
        crate::icons::paint_icon(
            p,
            *chip,
            *rect,
            &crate::icons::IconState {
                paused: v.session.phase == Phase::Paused,
                muted: v.muted,
                speed: &speed,
                aspect: v.aspect,
            },
            c,
        );
        if *chip == Chip::Volume && f {
            let track = Rect::new(rect.x + 14.0, rect.bottom() - 12.0, rect.w - 28.0, 4.0);
            p.fill(track, 2.0, ink().alpha(0.2));
            let level = if v.muted {
                0.0
            } else {
                v.volume as f32 / 100.0
            };
            p.fill(Rect::new(track.x, track.y, track.w * level, 4.0), 2.0, ink());
        }
    }
    if card_open
        && let Some(info) = v.programme
    {
        let rect = Rect::new(placed.bar.x, placed.bar.y - 16.0 - card_h, placed.bar.w, card_h);
        crate::programme_card::draw_programme_summary(p, rect, info, lay.stacked(), 1.0);
        hits.programme = Some(rect);
    }
    p.pop_alpha();

    hits.bar = Some(placed.bar);
    hits.seek = Some(placed.seek);
    hits.chips = placed.chips.clone();
    if let Some((menu, items)) = &v.menu {
        let tabbed = v.info_tabs.len() > 1 && v.info_tabs.contains(menu);
        let mut above = Placed {
            chips: placed.chips.clone(),
            bar: placed.bar,
            seek: placed.seek,
        };
        if tabbed {
            above.bar.y -= TAB_H + TAB_GAP;
            hits.tabs = paint_tabs(st, p, v, *menu, &placed, accent);
        }
        let placed = above;
        let mut areas: Vec<Rect> = Vec::new();
        let (rect, rows) = if *menu == Menu::Programme {
            match v.programme {
                Some(info) => {
                    let top = lay.full.y.max(0.0) + 48.0;
                    let rect = crate::programme_card::panel_rect(st, info, placed.bar, top, 1100.0);
                    let panel = crate::programme_card::paint_panel(p, rect, info, accent);
                    hits.panel_back = Some(panel.back);
                    (panel.rect, Vec::new())
                }
                None => (
                    Rect::new(placed.bar.x, placed.bar.y - 24.0, placed.bar.w, 0.0),
                    Vec::new(),
                ),
            }
        } else if *menu == Menu::Stats {
            match v.stats {
                Some(info) => {
                    let (rect, rows, cols) = paint_stats_menu(st, p, info, v, &placed, lay, accent);
                    areas = cols;
                    (rect, rows)
                }
                None => (
                    Rect::new(placed.bar.x, placed.bar.y - 24.0, placed.bar.w, 0.0),
                    Vec::new(),
                ),
            }
        } else {
            let (rect, rows, area) = paint_menu(st, p, *menu, items, v, &placed, lay, accent);
            areas = vec![area];
            (rect, rows)
        };
        hits.menu_rect = Some(rect);
        hits.menu = rows;
        hits.list_area = areas;
    }
    hits
}

fn paint_title(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    x: f32,
    y: f32,
    w: f32,
    caption: Option<String>,
) {
    let s = v.session;
    let side_w = 300.0;
    let title_w = (w - side_w - 24.0).max(200.0);
    p.text(
        x,
        y,
        &s.title,
        TextStyle::new(32.0, 700, txt(1.0)).width(title_w).lines(1),
    );
    let side = caption.or_else(|| v.end_clock.map(|e| format!("Ends {e}")));
    if let Some(text) = side {
        p.text(
            x + w - side_w,
            y + 4.0,
            &text,
            TextStyle::new(26.0, 500, txt(0.75))
                .width(side_w)
                .align(TextAlign::Right)
                .lines(1),
        );
    }
    let _ = st;
}

pub fn stream_tag(i: &tv_core::playback::StreamInfo) -> String {
    use tv_core::playback::PlayMethod;
    let mut parts: Vec<String> = Vec::new();
    if let Some(h) = i.height {
        parts.push(format!("{h}p"));
    }
    if let Some(c) = &i.video_codec {
        parts.push(c.to_uppercase());
    }
    if let Some(b) = i.bitrate {
        parts.push(format!("{:.1} Mbps", b as f64 / 1_000_000.0));
    }
    parts.push(
        match i.method {
            PlayMethod::DirectPlay => "Direct play",
            PlayMethod::DirectStream => "Direct stream",
            PlayMethod::Transcode => "Transcoding",
        }
        .to_string(),
    );
    parts.join("   ")
}

fn paint_seek(st: &mut Stage, p: &mut Painter, v: &View, placed: &Placed, accent: Color) {
    let s = v.session;
    let seek = placed.seek;
    let focused = v.overlay.focus == Focus::Seek;
    let dur = s.duration.max(0.0);
    let shown = v.overlay.scrub.unwrap_or(s.position);
    let frac = |t: f64| {
        if dur > 0.0 {
            (t / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    };
    let thick = SEEK_H;
    let track = Rect::new(seek.x, seek.y + (SEEK_H - thick) * 0.5, seek.w, thick);
    p.fill(track, thick * 0.5, paper(0.2));
    let buffered = frac(s.position + s.buffering as f64 * 0.0);
    let _ = buffered;
    let played = Rect::new(track.x, track.y, track.w * frac(shown), thick);
    if played.w > 1.0 {
        p.fill(played, thick * 0.5, paper(0.95));
    }
    for c in &s.chapters {
        let cx = seek.x + seek.w * frac(c.start_secs);
        if c.start_secs > 1.0 && c.start_secs < dur - 1.0 {
            p.fill(
                Rect::new(cx - 2.0, track.y - 6.0, 4.0, thick + 12.0),
                2.0,
                ink().alpha(0.9),
            );
        }
    }
    let knob_x = seek.x + seek.w * frac(shown);
    let kr = if focused { 18.0 } else { 12.0 };
    let knob = Rect::new(knob_x - kr, track.y + thick * 0.5 - kr, kr * 2.0, kr * 2.0);
    if focused {
        p.glow(knob, kr, 36.0, accent.alpha(0.6));
    }
    p.fill(knob, kr, paper(1.0));

    let times_y = seek.y + SEEK_H * 0.5 - 28.0 * 1.25 * 0.5;
    let left = clock(shown);
    let remaining = format!("-{}", clock((dur - shown).max(0.0)));
    p.text(
        seek.x - TIME_W - 12.0,
        times_y,
        &left,
        TextStyle::new(26.0, 600, txt(0.9)).width(TIME_W).lines(1),
    );
    p.text(
        seek.x + seek.w + 12.0,
        times_y,
        &remaining,
        TextStyle::new(26.0, 600, txt(0.7))
            .width(TIME_W)
            .align(TextAlign::Right)
            .lines(1),
    );
    let _ = chapter_name;
    if v.overlay.scrub.is_some() {
        paint_bubble(st, p, v, seek, placed.bar, knob_x, shown);
    }
}

pub fn chapter_name(s: &Session, t: f64) -> Option<String> {
    let starts: Vec<f64> = s.chapters.iter().map(|c| c.start_secs).collect();
    let i = overlay::chapter_index(&starts, t)?;
    s.chapters[i].title.clone().filter(|t| !t.is_empty())
}

pub struct Crop {
    pub tex: glass_bench_render::TextureId,
    pub uv: [f32; 4],
    pub size: (f32, f32),
}

pub const THUMB_W: f32 = 320.0;

pub fn bubble_crop(st: &mut Stage, tp: &tv_core::playback::Trickplay, t: f64) -> Option<Crop> {
    let slot = tp.slot_at(t)?;
    let url = tp.sheet_urls.get(slot.sheet)?.clone();
    let ready = st.sheet(&url)?;
    let (sw, sh) = st.r.texture_size(ready.tex)?;
    let (_, uv) = tp.tile_uv(t, sw, sh)?;
    Some(Crop {
        tex: ready.tex,
        uv,
        size: (THUMB_W, THUMB_W / tp.aspect()),
    })
}

fn paint_bubble(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    seek: Rect,
    bar: Rect,
    knob_x: f32,
    shown: f64,
) {
    let label = clock(shown);
    let style = TextStyle::new(30.0, 700, ink());
    let tw = st.r.measure_text(&label, &style).width;
    let crop = v.thumb.and_then(|tp| bubble_crop(st, tp, shown));
    let (tw_img, th_img) = match &crop {
        Some(c) => (c.size.0, c.size.1),
        None => (0.0, 0.0),
    };
    let w = (tw + 48.0).max(tw_img + 16.0);
    let h = 56.0 + if th_img > 0.0 { th_img + 8.0 } else { 0.0 };
    let x = (knob_x - w * 0.5).clamp(seek.x, seek.right() - w);
    let rect = Rect::new(x, bar.y - 20.0 - h, w, h);
    p.shadow(rect, 20.0, 30.0, Hue::Shadow.color().alpha(0.5), 0.0, 8.0);
    p.fill(rect, 20.0, paper(0.96));
    if let Some(c) = crop {
        let img = Rect::new(
            rect.x + (rect.w - c.size.0) * 0.5,
            rect.y + 8.0,
            c.size.0,
            c.size.1,
        );
        p.image(
            c.tex,
            img,
            12.0,
            Rect::new(c.uv[0], c.uv[1], c.uv[2] - c.uv[0], c.uv[3] - c.uv[1]),
            Hue::Image.color(),
        );
    }
    p.text(
        rect.x + (rect.w - tw) * 0.5,
        rect.bottom() - 56.0 + (56.0 - 30.0 * 1.25) * 0.5,
        &label,
        style.width(tw + 4.0),
    );
}

fn paint_stats_menu(
    st: &mut Stage,
    p: &mut Painter,
    info: &PlaybackInfo,
    v: &View,
    placed: &Placed,
    lay: &Layout,
    accent: Color,
) -> (Rect, Vec<(usize, Rect)>, Vec<Rect>) {
    let focus = match v.overlay.focus {
        Focus::Menu(_, i) => Some(i),
        _ => None,
    };
    let mut measure = |text: &str, style: &TextStyle| st.r.measure_text(text, style).truncated;
    let hits = crate::info_panel::paint_stats(
        p,
        info,
        focus,
        lay,
        placed,
        accent,
        v.info_scroll,
        v.reduced,
        &mut measure,
    );
    (hits.rect, hits.rows, hits.cols)
}

#[allow(clippy::too_many_arguments)]
fn paint_menu(
    st: &mut Stage,
    p: &mut Painter,
    menu: Menu,
    items: &[MenuItem],
    v: &View,
    placed: &Placed,
    lay: &Layout,
    accent: Color,
) -> (Rect, Vec<(usize, Rect)>, Rect) {
    let mut rows_out = Vec::new();
    let focus_idx = match v.overlay.focus {
        Focus::Menu(_, i) => i,
        _ => usize::MAX,
    };
    let title = menu_title(menu);
    let w = 760.0_f32.min(lay.col_w() - 80.0);
    let head = 96.0;
    let room = (placed.bar.y - 32.0 - lay.full.y.max(0.0) - 48.0).max(MENU_ROW_H * 3.0);
    let rows_fit = (((room - head - 24.0) / MENU_ROW_H).floor() as usize).max(3);
    let total = items.len();
    let follow_first = if total <= rows_fit {
        0
    } else {
        focus_idx.min(total).saturating_sub(rows_fit / 2).min(total - rows_fit)
    };
    let first = v
        .menu_scroll
        .resolve(follow_first as f32, total as f32, rows_fit as f32, v.reduced)
        .round() as usize;
    let shown = rows_fit.min(total);
    let h = head + shown as f32 * MENU_ROW_H + 24.0;
    let anchor = placed
        .chips
        .iter()
        .find(|(c, _)| menu_chip(menu) == Some(*c))
        .map(|(_, r)| r.x)
        .unwrap_or(placed.bar.x + BAR_PAD);
    let x = anchor
        .min(placed.bar.right() - w - BAR_PAD)
        .max(placed.bar.x + BAR_PAD);
    let rect = Rect::new(x, placed.bar.y - 24.0 - h, w, h);
    p.shadow(rect, 32.0, 50.0, Hue::Shadow.color().alpha(0.5), 0.0, 12.0);
    glass(p, rect, 32.0, 0.78);
    p.text(
        rect.x + 36.0,
        rect.y + 28.0,
        title,
        TextStyle::new(32.0, 700, txt(1.0)).width(w - 72.0).lines(1),
    );
    if first > 0 {
        p.text(
            rect.right() - 120.0,
            rect.y + 32.0,
            "More above",
            TextStyle::new(22.0, 400, txt(0.5))
                .width(96.0)
                .align(TextAlign::Right)
                .lines(1),
        );
    }
    for (n, item) in items.iter().skip(first).take(shown).enumerate() {
        let i = first + n;
        let row = Rect::new(
            rect.x + 20.0,
            rect.y + head + n as f32 * MENU_ROW_H,
            w - 40.0,
            MENU_ROW_H - 8.0,
        );
        let f = i == focus_idx;
        rows_out.push((i, row));
        if f {
            p.glow(row, 20.0, 30.0, accent.alpha(0.4));
            p.fill(row, 20.0, paper(0.96));
        }
        let c = if item.disabled.is_some() {
            txt(0.38)
        } else if f {
            ink()
        } else {
            txt(0.92)
        };
        let mark = if item.selected { "On" } else { "" };
        let mark_w = if item.selected { 56.0 } else { 0.0 };
        let detail_w = if item.detail.is_empty() && item.disabled.is_none() {
            0.0
        } else {
            (row.w * 0.34).min(240.0)
        };
        let label_w = row.w - 56.0 - detail_w - mark_w;
        p.text(
            row.x + 28.0,
            row.y + (row.h - 30.0 * 1.25) * 0.5,
            &item.label,
            TextStyle::new(30.0, 600, c).width(label_w).lines(1),
        );
        if detail_w > 0.0 {
            p.text(
                row.x + row.w - 28.0 - mark_w - detail_w,
                row.y + (row.h - 24.0 * 1.25) * 0.5,
                item.disabled.as_deref().unwrap_or(&item.detail),
                TextStyle::new(24.0, 400, if f { ink().alpha(0.7) } else { txt(0.55) })
                    .width(detail_w)
                    .align(TextAlign::Right)
                    .lines(1),
            );
        }
        if item.selected {
            p.text(
                row.x + row.w - 28.0 - mark_w,
                row.y + (row.h - 24.0 * 1.25) * 0.5,
                mark,
                TextStyle::new(24.0, 700, c)
                    .width(mark_w)
                    .align(TextAlign::Right)
                    .lines(1),
            );
        }
    }
    if first + shown < total {
        p.text(
            rect.right() - 160.0,
            rect.bottom() - 40.0,
            "More below",
            TextStyle::new(22.0, 400, txt(0.5))
                .width(136.0)
                .align(TextAlign::Right)
                .lines(1),
        );
    }
    let _ = st;
    let area = Rect::new(rect.x, rect.y + head, rect.w, shown as f32 * MENU_ROW_H);
    (rect, rows_out, area)
}

pub fn menu_title(m: Menu) -> &'static str {
    match m {
        Menu::Audio => "Audio",
        Menu::Subtitles => "Subtitles",
        Menu::Quality => "Quality",
        Menu::Speed => "Speed",
        Menu::Aspect => "Picture",
        Menu::Chapters => "Chapters",
        Menu::Info => "Stream info",
        Menu::Stats => "Playback info",
        Menu::Programme => "Programme",
    }
}

fn menu_chip(m: Menu) -> Option<Chip> {
    match m {
        Menu::Audio => Some(Chip::Audio),
        Menu::Subtitles => Some(Chip::Subtitles),
        Menu::Quality => Some(Chip::Quality),
        Menu::Speed => Some(Chip::Speed),
        Menu::Aspect => Some(Chip::Aspect),
        Menu::Chapters | Menu::Info | Menu::Programme | Menu::Stats => Some(Chip::Info),
    }
}

pub const TAB_H: f32 = 56.0;
const TAB_GAP: f32 = 12.0;

fn paint_tabs(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    open: Menu,
    placed: &Placed,
    accent: Color,
) -> Vec<(Menu, Rect)> {
    let style = TextStyle::new(26.0, 700, ink()).lines(1);
    let y = placed.bar.y - 24.0 - TAB_H;
    let mut x = placed.bar.x + BAR_PAD;
    let focused = match v.overlay.focus {
        Focus::Tabs(m) => Some(m),
        _ => None,
    };
    let mut out = Vec::new();
    for tab in &v.info_tabs {
        let label = tab.tab_label();
        let w = st.r.measure_text(label, &style).width + 56.0;
        let r = Rect::new(x, y, w, TAB_H);
        let (fill, ink) = if focused == Some(*tab) {
            p.glow(r, TAB_H * 0.5, 30.0, accent.alpha(0.5));
            (paper(0.96), ink())
        } else if *tab == open {
            (accent.alpha(0.9), ink())
        } else {
            (ink().alpha(0.72), txt(0.9))
        };
        p.fill(r, TAB_H * 0.5, fill);
        if *tab != open && focused != Some(*tab) {
            p.ring(r, TAB_H * 0.5, 1.5, paper(0.3));
        }
        p.text(
            r.x,
            r.y + (r.h - 26.0 * 1.25) * 0.5,
            label,
            style.color(ink).width(w).align(TextAlign::Center),
        );
        out.push((*tab, r));
        x += w + 12.0;
    }
    out
}

pub fn plate_rect(
    sub: &Subtitle,
    text_w: f32,
    text_h: f32,
    x: f32,
    y: f32,
    w: f32,
) -> Option<Rect> {
    if !sub.background || sub.opacity <= 0.01 {
        return None;
    }
    let pad = 18.0;
    let tw = text_w.min(w);
    Some(Rect::new(
        x + (w - tw) * 0.5 - pad,
        y - pad * 0.5,
        tw + pad * 2.0,
        text_h + pad,
    ))
}

fn paint_subtitle(
    st: &mut Stage,
    p: &mut Painter,
    sub: &Subtitle,
    lay: &Layout,
    bar_lift: f32,
    bar_up: bool,
) {
    if sub.text.is_empty() {
        return;
    }
    let w = (lay.col_w() * 0.8).min(1500.0);
    let size = sub.size.clamp(24.0, 72.0);
    let style = TextStyle::new(size, 600, Hue::Subtitle.color())
        .width(w)
        .lines(3)
        .align(TextAlign::Center);
    let m = st.r.measure_text(&sub.text, &style);
    let lift = if bar_up { bar_lift } else { 0.0 };
    let y = lay.h - 96.0 - sub.lines_from_bottom * size - m.height - lift;
    let x = (lay.w - w) * 0.5;
    if let Some(plate) = plate_rect(sub, m.width, m.height, x, y, w) {
        p.fill(plate, 16.0, ink().alpha(sub.opacity));
    }
    p.text(x, y, &sub.text, style);
}

fn paint_spinner(st: &mut Stage, p: &mut Painter, s: &Session, lay: &Layout, ceiling: f32) {
    let label = match s.flow {
        Flow::Buffering(pc) => format!("Buffering {pc}%"),
        Flow::Switching => "Changing quality".to_string(),
        Flow::Recovering(n) => format!("Reconnecting, attempt {n}"),
        _ => return,
    };
    let style = TextStyle::new(30.0, 600, txt(0.95));
    let tw = st.r.measure_text(&label, &style).width.min(lay.w - 240.0);
    let rect = Rect::new(
        (lay.w - tw - 96.0) * 0.5,
        (lay.h * 0.42).min(ceiling - 84.0),
        tw + 96.0,
        84.0,
    );
    glass(p, rect, 42.0, 0.7);
    let t = st.clock;
    for i in 0..3 {
        let phase = ((t * 1.6 + i as f32 * 0.18) % 1.0 - 0.5).abs() * 2.0;
        let r = 7.0 + (1.0 - phase) * 4.0;
        p.fill(
            Rect::new(
                rect.x + 28.0 + i as f32 * 20.0 - r,
                rect.y + 42.0 - r,
                r * 2.0,
                r * 2.0,
            ),
            r,
            paper(0.5 + 0.5 * (1.0 - phase)),
        );
    }
    p.text(
        rect.x + 96.0,
        rect.y + (rect.h - 30.0 * 1.25) * 0.5,
        &label,
        style.width(tw + 4.0).lines(1),
    );
}

fn paint_stalled(st: &mut Stage, p: &mut Painter, lay: &Layout, ceiling: f32) {
    let w = (lay.col_w() * 0.5).clamp(560.0, 900.0);
    let rect = Rect::new(
        (lay.w - w) * 0.5,
        (lay.h * 0.34).min(ceiling - 230.0),
        w,
        230.0,
    );
    glass(p, rect, 36.0, 0.8);
    p.text(
        rect.x + 40.0,
        rect.y + 36.0,
        "The stream has stalled",
        TextStyle::new(38.0, 700, txt(1.0)).width(w - 80.0).lines(1),
    );
    p.text(
        rect.x + 40.0,
        rect.y + 98.0,
        "Select tries again from the same place. Back stops playback.",
        TextStyle::new(28.0, 400, txt(0.7)).width(w - 80.0).lines(2),
    );
    let _ = st;
}

pub fn skip_label(s: &Session) -> Option<String> {
    use tv_core::playback::{SegmentKind, segment_at};
    if segment_at(&s.segments, SegmentKind::Intro, s.position).is_some() {
        Some("Skip intro".into())
    } else if segment_at(&s.segments, SegmentKind::Recap, s.position).is_some() {
        Some("Skip recap".into())
    } else if s.next.is_none()
        && segment_at(&s.segments, SegmentKind::Credits, s.position).is_some()
    {
        Some("Skip credits".into())
    } else {
        None
    }
}

fn paint_skip(
    st: &mut Stage,
    p: &mut Painter,
    label: &str,
    focused: bool,
    lay: &Layout,
    accent: Color,
    ceiling: f32,
) -> Rect {
    let style = TextStyle::new(32.0, 700, ink());
    let tw =
        st.r.measure_text(label, &style)
            .width
            .min(lay.col_w() - 200.0);
    let w = tw + 96.0;
    let y = ceiling - 88.0;
    let rect = Rect::new(lay.col_right() - w, y, w, 88.0);
    if focused {
        p.glow(rect, 44.0, 50.0, accent.alpha(0.55));
        p.fill(rect, 44.0, paper(0.96));
    } else {
        glass(p, rect, 44.0, 0.7);
    }
    let c = if focused { ink() } else { paper(0.95) };
    p.text(
        rect.x + 48.0,
        rect.y + (rect.h - 32.0 * 1.25) * 0.5,
        label,
        style.color_with(c).width(tw + 4.0).lines(1),
    );
    rect
}

#[allow(clippy::too_many_arguments)]
fn paint_next_card(
    st: &mut Stage,
    p: &mut Painter,
    next: &tv_core::media::MediaItem,
    left: f64,
    focused: bool,
    lay: &Layout,
    accent: Color,
    ceiling: f32,
) -> Rect {
    let w = 640.0_f32.min(lay.col_w() - 80.0);
    let rect = Rect::new(lay.col_right() - w, ceiling - 220.0, w, 220.0);
    p.shadow(rect, 32.0, 50.0, Hue::Shadow.color().alpha(0.5), 0.0, 12.0);
    glass(p, rect, 32.0, 0.8);
    if focused {
        p.ring(rect.inflate(4.0), 36.0, 4.0, accent.alpha(0.9));
    }
    p.text(
        rect.x + 36.0,
        rect.y + 28.0,
        &format!("Next episode in {}", left.ceil() as u32),
        TextStyle::new(28.0, 500, txt(0.7)).width(w - 72.0).lines(1),
    );
    p.text(
        rect.x + 36.0,
        rect.y + 70.0,
        &next.title,
        TextStyle::new(36.0, 700, txt(1.0)).width(w - 72.0).lines(2),
    );
    p.text(
        rect.x + 36.0,
        rect.bottom() - 52.0,
        "Select plays now. Back stays here.",
        TextStyle::new(24.0, 400, txt(0.55))
            .width(w - 72.0)
            .lines(1),
    );
    let _ = st;
    rect
}

pub fn paint_pause_card(
    st: &mut Stage,
    p: &mut Painter,
    s: &Session,
    synopsis: &str,
    episode_line: Option<&str>,
    lay: &Layout,
) {
    let w = (lay.col_w() * 0.55).clamp(640.0, 1000.0);
    let x = lay.col_x();
    let y = 96.0;
    let body = TextStyle::new(30.0, 400, txt(0.82))
        .width(w - 80.0)
        .lines(6);
    let m = st.r.measure_text(synopsis, &body);
    let head = if episode_line.is_some() { 150.0 } else { 100.0 };
    let rect = Rect::new(x, y, w, head + m.height + 48.0);
    p.shadow(rect, 36.0, 60.0, Hue::Shadow.color().alpha(0.5), 0.0, 14.0);
    glass(p, rect, 36.0, 0.72);
    p.text(
        rect.x + 40.0,
        rect.y + 36.0,
        &s.title,
        TextStyle::new(46.0, 700, txt(1.0)).width(w - 80.0).lines(2),
    );
    let mut ty = rect.y + 36.0;
    let title_h =
        st.r.measure_text(
            &s.title,
            &TextStyle::new(46.0, 700, txt(1.0)).width(w - 80.0).lines(2),
        )
        .height;
    ty += title_h + 10.0;
    if let Some(line) = episode_line {
        p.text(
            rect.x + 40.0,
            ty,
            line,
            TextStyle::new(28.0, 500, txt(0.65))
                .width(w - 80.0)
                .lines(1),
        );
        ty += 46.0;
    }
    p.text(rect.x + 40.0, ty + 14.0, synopsis, body);
}
