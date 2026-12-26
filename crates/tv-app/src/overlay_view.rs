use crate::overlay_cards::CardLine;
use glass_bench_core::geom::{Color, Rect};
use glass_bench_core::motion::{Tween, curve, time};
use glass_bench_render::{Painter, TextStyle};
use glass_bench_ui::{ChipState, chip as chip_part, chip_ink, level_bar};
use glass_bench_widgets::Role;

use crate::layout::Layout;
use crate::overlay::{self, Chip, Focus, Menu, Overlay};
use crate::playback::{Flow, Phase, Session};
use crate::playback_info::PlaybackInfo;
use crate::stage::Stage;
use crate::transport_bar::{show_seek, show_subtitle, show_tabs, show_title};
use crate::ui::{glass, ink};

pub const BAR_PAD: f32 = 28.0;
pub const BAR_VPAD: f32 = 18.0;
pub const CHIP_H: f32 = 56.0;
pub const CHIP_W: f32 = 88.0;
pub const CHIP_GAP: f32 = 10.0;
pub const ROW_PITCH: f32 = CHIP_H + CHIP_GAP;
pub const TITLE_H: f32 = 40.0;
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
    pub knob: Option<Rect>,
    pub menu: Vec<(usize, Rect)>,
    pub menu_rect: Option<Rect>,
    pub skip: Option<Rect>,
    pub card: Option<Rect>,
    pub bar: Option<Rect>,
    pub programme: Option<Rect>,
    pub panel_back: Option<Rect>,
    pub tabs: Vec<(Menu, Rect)>,
    pub list_area: Vec<Rect>,
    pub list_unit: f32,
    pub menu_row: f32,
    pub retry: Option<Rect>,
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
    pub phone: Option<crate::layout::PhoneScreen>,
    pub pause_card: bool,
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

pub fn chip_text(chip: Chip, v: &View) -> String {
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

pub fn icon_for<'a>(chip: Chip, v: &View, speed: &'a str) -> (glass_bench_ui::Icon, &'a str) {
    icon_for_state(
        chip,
        v.session.phase == Phase::Paused,
        v.muted,
        v.aspect,
        speed,
    )
}

pub fn icon_for_state<'a>(
    chip: Chip,
    paused: bool,
    muted: bool,
    aspect: &str,
    speed: &'a str,
) -> (glass_bench_ui::Icon, &'a str) {
    use glass_bench_ui::Icon;
    match chip {
        Chip::PlayPause if paused => (Icon::Play, ""),
        Chip::PlayPause => (Icon::Pause, ""),
        Chip::Previous => (Icon::Previous, ""),
        Chip::Next => (Icon::Next, ""),
        Chip::Back10 => (Icon::SkipBack, "10"),
        Chip::Forward30 => (Icon::SkipForward, "30"),
        Chip::Volume if muted => (Icon::Muted, ""),
        Chip::Volume => (Icon::Volume, ""),
        Chip::Audio => (Icon::Waveform, ""),
        Chip::Subtitles => (Icon::Captions, ""),
        Chip::Quality => (Icon::Quality, "HD"),
        Chip::Speed => (Icon::Speed, speed),
        Chip::Aspect if aspect == "Fit" => (Icon::Fit, ""),
        Chip::Aspect => (Icon::Fill, ""),
        Chip::Info => (Icon::Info, "i"),
    }
}

fn chip_state(focused: bool) -> ChipState {
    if focused {
        ChipState::Focus
    } else {
        ChipState::Rest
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
    if let Some(phone) = v.phone {
        return crate::player_phone::paint(st, p, v, &phone, lay, accent);
    }
    let mut hits = PlayerHits::default();
    let s = v.session;
    let skin = crate::ui::skin();
    let fade = v.fade.clamp(0.0, 1.0);

    let placed = place(st, v, lay);
    let rest = lay.h - 48.0;
    let menu_open = v.menu.is_some();
    let card_h = crate::programme_card::card_height(lay.stacked());
    let card_open = v.programme.is_some() && !menu_open && !s.audio_only;
    let card_lift = if card_open { card_h + 16.0 } else { 0.0 };
    let ceiling = rest - fade * (rest - placed.bar.y + card_lift) - 24.0;
    if let Some(sub) = v.subtitle {
        show_subtitle(st, p, sub, lay, placed.bar.h + 96.0, fade > 0.5);
    }
    if !menu_open {
        if let Some(label) = busy_label(&s.flow) {
            let reduced = st.reduced;
            let centre = (lay.w * 0.5, (lay.h * 0.42).min(ceiling - 84.0) + 42.0);
            st.cards
                .busy_pill(p, centre, lay.w - 240.0, &label, reduced);
        }
        if s.flow == Flow::Stalled {
            let w = (lay.col_w() * 0.5).clamp(560.0, 900.0);
            let rect = Rect::new(
                (lay.w - w) * 0.5,
                (lay.h * 0.34).min(ceiling - 230.0),
                w,
                230.0,
            );
            st.cards.text_card(
                p,
                rect,
                &stall_lines("Select tries again from the same place. Back stops playback."),
                false,
                None,
            );
            hits.retry = Some(rect);
        }
        if let Some(sk) = skip_label(s) {
            let right_top = (lay.col_right(), ceiling - 88.0);
            hits.skip = Some(st.cards.skip_button(
                p,
                right_top,
                lay.col_w() - 100.0,
                &sk,
                v.overlay.skip_focused,
                accent,
            ));
        }
        if let Some(left) = s.countdown
            && let Some(n) = &s.next
        {
            let w = 640.0_f32.min(lay.col_w() - 80.0);
            let rect = Rect::new(lay.col_right() - w, ceiling - 220.0, w, 220.0);
            let head = next_head(left);
            let ring = v.overlay.card_focused.then(|| accent.alpha(0.9));
            hits.card = Some(st.cards.text_card(
                p,
                rect,
                &[
                    CardLine::new(&head, Role::Body, 1),
                    CardLine::new(&n.title, Role::Title, 2),
                    CardLine::new("Select plays now. Back stays here.", Role::Hint, 1),
                ],
                true,
                ring,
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
            placed.chips.get(i).map(|(c, _)| chip_text(*c, v))
        }
        _ => None,
    };
    show_title(
        st,
        p,
        v,
        Rect::new(x, placed.bar.y + BAR_VPAD, inner, TITLE_H),
        caption,
    );
    hits.knob = Some(show_seek(st, p, v, &placed, accent));
    let focus_chip = match v.overlay.focus {
        Focus::Bar(i) if !v.overlay.skip_focused && !v.overlay.card_focused => Some(i),
        _ => None,
    };
    for (i, (chip, rect)) in placed.chips.iter().enumerate() {
        let f = focus_chip == Some(i);
        chip_part(p, &skin, *rect, chip_state(f), accent);
        let c = chip_ink(&skin, chip_state(f));
        let speed = speed_text(v.speed);
        let (which, text) = icon_for(*chip, v, &speed);
        glass_bench_ui::icon(p, *rect, which, text, skin.theme.type_scale.bold, c);
        if *chip == Chip::Volume && f {
            let track = Rect::new(rect.x + 14.0, rect.bottom() - 12.0, rect.w - 28.0, 4.0);
            let level = if v.muted {
                0.0
            } else {
                v.volume as f32 / 100.0
            };
            level_bar(p, &skin, track, level);
        }
    }
    if card_open && let Some(info) = v.programme {
        let rect = Rect::new(
            placed.bar.x,
            placed.bar.y - 16.0 - card_h,
            placed.bar.w,
            card_h,
        );
        st.programme_card.summary(p, rect, info, lay.stacked(), 1.0);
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
            hits.tabs = show_tabs(st, p, v, *menu, &placed, accent);
        }
        let placed = above;
        let mut areas: Vec<Rect> = Vec::new();
        let (rect, rows) = if *menu == Menu::Programme {
            match v.programme {
                Some(info) => {
                    let top = lay.full.y.max(0.0) + 48.0;
                    let rect = crate::programme_card::panel_rect(st, info, placed.bar, top, 1100.0);
                    let panel = st.programme_card.panel(p, rect, info);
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
                    let (rect, rows, cols) = show_stats_menu(
                        st,
                        p,
                        info,
                        v,
                        &placed,
                        lay,
                        accent,
                        crate::ui::look(),
                        crate::info_panel::TV,
                        lay.full.y.max(0.0),
                    );
                    areas = cols;
                    (rect, rows)
                }
                None => (
                    Rect::new(placed.bar.x, placed.bar.y - 24.0, placed.bar.w, 0.0),
                    Vec::new(),
                ),
            }
        } else {
            let (rect, rows, area) =
                show_menu(st, p, *menu, items, v, &placed, &MenuPlace::tv(lay), accent);
            areas = vec![area];
            (rect, rows)
        };
        hits.menu_rect = Some(rect);
        hits.menu = rows;
        hits.list_area = areas;
        hits.list_unit = 1.0;
        hits.menu_row = MENU_ROW_H;
    }
    hits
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

#[allow(clippy::too_many_arguments)]
pub fn show_stats_menu(
    st: &mut Stage,
    p: &mut Painter,
    info: &PlaybackInfo,
    v: &View,
    placed: &Placed,
    lay: &Layout,
    accent: Color,
    look: glass_bench_ui::Look,
    metrics: crate::info_panel::Metrics,
    top: f32,
) -> (Rect, Vec<(usize, Rect)>, Vec<Rect>) {
    let focus = match v.overlay.focus {
        Focus::Menu(_, i) => Some(i),
        _ => None,
    };
    let mut measure = |text: &str, style: &TextStyle| st.r.measure_text(text, style).truncated;
    let shape = crate::info_panel::shape(info, lay, placed, &metrics, top);
    let hits = st.info_panel.show(
        p,
        &crate::info_panel::StatsSpec {
            info,
            focus,
            rect: shape.rect,
            accent,
            scroll: v.info_scroll,
            reduced: v.reduced,
            single: shape.single,
            narrow: shape.narrow,
            look,
            metrics,
        },
        &mut measure,
    );
    (hits.rect, hits.rows, hits.cols)
}

pub struct MenuPlace {
    pub w: f32,
    pub head: f32,
    pub row_h: f32,
    pub top: f32,
    pub look: glass_bench_ui::Look,
    pub full_w: bool,
    pub room_slack: f32,
    pub min_rows: usize,
    pub gap: f32,
}

impl MenuPlace {
    pub fn tv(lay: &Layout) -> MenuPlace {
        MenuPlace {
            w: 760.0_f32.min(lay.col_w() - 80.0),
            head: 96.0,
            row_h: MENU_ROW_H,
            top: lay.full.y.max(0.0),
            look: crate::ui::look(),
            full_w: false,
            room_slack: 80.0,
            min_rows: 3,
            gap: 24.0,
        }
    }

    pub fn phone(inner_w: f32, top: f32) -> MenuPlace {
        MenuPlace {
            w: inner_w,
            head: 64.0,
            row_h: 56.0,
            top,
            look: crate::phone_page::sheet_look(),
            full_w: true,
            room_slack: 16.0,
            min_rows: 1,
            gap: 8.0,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_menu(
    st: &mut Stage,
    p: &mut Painter,
    menu: Menu,
    items: &[MenuItem],
    v: &View,
    placed: &Placed,
    place: &MenuPlace,
    accent: Color,
) -> (Rect, Vec<(usize, Rect)>, Rect) {
    let focus_idx = match v.overlay.focus {
        Focus::Menu(_, i) => i,
        _ => usize::MAX,
    };
    let title = menu_title(menu);
    let MenuPlace {
        w,
        head,
        row_h,
        top,
        look,
        full_w,
        room_slack,
        min_rows,
        gap,
    } = *place;
    let room = (placed.bar.y - room_slack - top).max(row_h * min_rows as f32);
    let rows_fit = (((room - head - 24.0) / row_h).floor() as usize).max(min_rows);
    let total = items.len();
    let follow_first = if total <= rows_fit {
        0
    } else {
        focus_idx
            .min(total)
            .saturating_sub(rows_fit / 2)
            .min(total - rows_fit)
    };
    let first = v
        .menu_scroll
        .resolve(
            follow_first as f32,
            total as f32,
            rows_fit as f32,
            v.reduced,
        )
        .round() as usize;
    let shown = rows_fit.min(total);
    let h = head + shown as f32 * row_h + 24.0;
    let anchor = placed
        .chips
        .iter()
        .find(|(c, _)| menu_chip(menu) == Some(*c))
        .map(|(_, r)| r.x)
        .unwrap_or(placed.bar.x + BAR_PAD);
    let x = if full_w {
        placed.bar.x
    } else {
        anchor
            .min(placed.bar.right() - w - BAR_PAD)
            .max(placed.bar.x + BAR_PAD)
    };
    let rect = Rect::new(x, placed.bar.y - gap - h, w, h);
    let rows_out = st.menu_panel.show(
        p,
        &crate::menu_panel::MenuSpec {
            title,
            items,
            first,
            shown,
            focus: focus_idx,
            rect,
            head,
            row_h,
            reduced: v.reduced,
            accent,
            look,
        },
    );
    let area = Rect::new(rect.x, rect.y + head, rect.w, shown as f32 * row_h);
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
pub const TAB_GAP: f32 = 12.0;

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
    Some(glass_bench_ui::caption_plate(text_w, text_h, x, y, w))
}

pub fn busy_label(flow: &Flow) -> Option<String> {
    match flow {
        Flow::Buffering(pc) => Some(format!("Buffering {pc}%")),
        Flow::Switching => Some("Changing quality".to_string()),
        Flow::Recovering(n) => Some(format!("Reconnecting, attempt {n}")),
        _ => None,
    }
}

pub fn stall_lines(help: &str) -> [CardLine<'_>; 2] {
    [
        CardLine::new("The stream has stalled", Role::Title, 1),
        CardLine::new(help, Role::Body, 2),
    ]
}

pub fn next_head(left: f64) -> String {
    format!("Next episode in {}", left.ceil() as u32)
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
