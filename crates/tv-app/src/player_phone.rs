use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::{Painter, TextStyle};
use glass_bench_ui::{ChipState, chip as chip_part, chip_ink, level_bar};

use crate::layout::{Layout, PhoneScreen};
use crate::overlay::{Chip, Focus, Menu};
use crate::overlay_view::{
    MenuPlace, Placed, PlayerHits, View, busy_label, chip_text, icon_for, next_head, skip_label,
    speed_text, stall_lines,
};
use crate::phone_page::{PAD, TOUCH};
use crate::playback::{Flow, Phase};
use crate::stage::Stage;
use crate::transport_bar::{SeekStyle, TabStyle, show_seek_style, show_subtitle, show_tabs_style};
use crate::ui::{self, glass, ink};

const BAR_VPAD: f32 = 12.0;
const TITLE_H: f32 = 26.0;
const TITLE_SIZE: f32 = 18.0;
const TIME_SIZE: f32 = 15.0;
const TIME_W: f32 = 56.0;
const TIME_GAP: f32 = 8.0;
const SEEK_ROW_H: f32 = TOUCH;
const SEEK_H: f32 = 6.0;
const CHIP_GAP: f32 = 8.0;
const BAR_GAP: f32 = 10.0;

pub const PHONE_SEEK: SeekStyle = SeekStyle {
    time_size: TIME_SIZE,
    time_w: TIME_W,
    time_gap: TIME_GAP,
};

const PHONE_TABS: TabStyle = TabStyle {
    h: 48.0,
    size: 14.0,
    pad: 28.0,
    gap: 8.0,
    side: 0.0,
    below: 8.0,
};

fn seek_skin() -> glass_bench_ui::Skin {
    let mut skin = ui::skin();
    let t = &mut skin.theme.transport;
    t.mark_w = 2.0;
    t.mark_lift = 2.0;
    t.mark_radius = 1.0;
    t.mark_alpha = 0.55;
    skin
}

#[derive(Clone, Debug)]
pub struct PhoneGeom {
    pub bar: Rect,
    pub title: Rect,
    pub seek_row: Rect,
    pub seek: Rect,
    pub chips: Vec<(Chip, Rect)>,
    pub cols: usize,
}

fn inner(phone: &PhoneScreen) -> (f32, f32) {
    let x = phone.safe[0] + PAD;
    let w = (phone.width - phone.safe[0] - phone.safe[2] - PAD * 2.0).max(TOUCH);
    (x, w)
}

pub fn place(v: &View, phone: &PhoneScreen) -> PhoneGeom {
    let (x, w) = inner(phone);
    let n = v.chips.len().max(1);
    let cols = (((w + CHIP_GAP) / (TOUCH + CHIP_GAP)).floor().max(1.0) as usize).min(n);
    let rows = n.div_ceil(cols).max(1) as f32;
    let chip_w = ((w - CHIP_GAP * (cols as f32 - 1.0)) / cols as f32).max(TOUCH);
    let chips_h = rows * TOUCH + (rows - 1.0) * CHIP_GAP;
    let bar_h = BAR_VPAD * 2.0 + TITLE_H + BAR_GAP + SEEK_ROW_H + BAR_GAP + chips_h;
    let bottom = phone.height - phone.safe[3] - PAD;
    let bar = Rect::new(x, bottom - bar_h, w, bar_h);
    let title = Rect::new(x + 0.0, bar.y + BAR_VPAD, w, TITLE_H);
    let seek_row_y = title.bottom() + BAR_GAP;
    let seek_row = Rect::new(x, seek_row_y, w, SEEK_ROW_H);
    let side = TIME_W + TIME_GAP;
    let seek = Rect::new(
        seek_row.x + side,
        seek_row.y + (SEEK_ROW_H - SEEK_H) * 0.5,
        (seek_row.w - side * 2.0).max(40.0),
        SEEK_H,
    );
    let chips_y = seek_row.bottom() + BAR_GAP;
    let mut chips = Vec::new();
    for (i, c) in v.chips.iter().enumerate() {
        let row = i / cols;
        let col = i % cols;
        chips.push((
            *c,
            Rect::new(
                x + col as f32 * (chip_w + CHIP_GAP),
                chips_y + row as f32 * (TOUCH + CHIP_GAP),
                chip_w,
                TOUCH,
            ),
        ));
    }
    PhoneGeom {
        bar,
        title,
        seek_row,
        seek,
        chips,
        cols,
    }
}

fn dp_layout(phone: &PhoneScreen, lay: &Layout) -> Layout {
    Layout {
        w: phone.width,
        h: phone.height,
        scale: lay.scale,
        overscan: 0.0,
        full: Rect::new(0.0, 0.0, phone.width, phone.height),
    }
}

fn to_design(r: Rect, k: f32) -> Rect {
    Rect::new(r.x * k, r.y * k, r.w * k, r.h * k)
}

pub fn paint(
    st: &mut Stage,
    p: &mut Painter,
    v: &View,
    phone: &PhoneScreen,
    lay: &Layout,
    accent: Color,
) -> PlayerHits {
    let mut hits = PlayerHits::default();
    let s = v.session;
    let k = phone.density / lay.scale;
    let fade = v.fade.clamp(0.0, 1.0);
    let geom = place(v, phone);
    let l = dp_layout(phone, lay);
    let rest = phone.height - phone.safe[3] - PAD;
    let menu_open = v.menu.is_some();
    let card_h = crate::programme_card::card_height(true);
    let card_open = v.programme.is_some() && !menu_open && !s.audio_only;
    let card_lift = if card_open { card_h + 16.0 } else { 0.0 };
    let ceiling = rest - fade * (rest - geom.bar.y + card_lift) - 24.0;
    p.push_scale_about(0.0, 0.0, k);
    if let Some(sub) = v.subtitle {
        show_subtitle(st, p, sub, &l, geom.bar.h + 96.0, fade > 0.5);
    }
    if !menu_open {
        if let Some(label) = busy_label(&s.flow) {
            let reduced = st.reduced;
            let centre = (
                phone.width * 0.5,
                (phone.height * 0.42).min(ceiling - 84.0) + 42.0,
            );
            st.cards.busy_pill_look(
                p,
                crate::phone_page::sheet_look(),
                centre,
                phone.width - 2.0 * PAD,
                &label,
                reduced,
            );
        }
        if s.flow == Flow::Stalled {
            let (x, w) = inner(phone);
            let top = phone.safe[1] + PAD;
            let h = 160.0_f32.min((ceiling - top).max(96.0));
            let y = (phone.height * 0.3).min(ceiling - h).max(top);
            let rect = st.cards.text_card_look(
                p,
                crate::phone_page::sheet_look(),
                Rect::new(x, y, w, h),
                &stall_lines("Tap here to try again. Swipe back to stop."),
                false,
                None,
            );
            hits.retry = Some(to_design(rect, k));
        }
        if let Some(sk) = skip_label(s) {
            let right_top = (
                phone.width - phone.safe[2] - PAD,
                (ceiling - 88.0).max(phone.safe[1]),
            );
            hits.skip = Some(to_design(
                st.cards.skip_button_look(
                    p,
                    crate::phone_page::sheet_look(),
                    right_top,
                    phone.width - 2.0 * PAD,
                    &sk,
                    v.overlay.skip_focused,
                    accent,
                ),
                k,
            ));
        }
        if let Some(left) = s.countdown
            && let Some(n) = &s.next
        {
            let (x, w) = inner(phone);
            let h = 220.0_f32.min((ceiling - 32.0).max(120.0));
            let rect = Rect::new(x, ceiling - h, w, h);
            let head = next_head(left);
            let ring = v.overlay.card_focused.then(|| accent.alpha(0.9));
            hits.card = Some(to_design(
                st.cards.text_card_look(
                    p,
                    crate::phone_page::sheet_look(),
                    rect,
                    &[
                        crate::overlay_cards::CardLine::new(
                            &head,
                            glass_bench_widgets::Role::Body,
                            1,
                        ),
                        crate::overlay_cards::CardLine::new(
                            &n.title,
                            glass_bench_widgets::Role::Title,
                            2,
                        ),
                        crate::overlay_cards::CardLine::new(
                            "Tap to play now. Swipe back to stay here.",
                            glass_bench_widgets::Role::Hint,
                            1,
                        ),
                    ],
                    true,
                    ring,
                ),
                k,
            ));
        }
    }
    let sheet = sheet_menu(v, phone, &geom);
    if fade > 0.01 && !sheet {
        p.push_alpha(fade);
        let dim = Rect::new(
            0.0,
            geom.bar.y - 140.0,
            phone.width,
            geom.bar.bottom() - geom.bar.y + 140.0 + phone.safe[3],
        );
        p.gradient(dim, 0.0, ink().alpha(0.0), ink().alpha(0.82), 180.0);
        glass(p, geom.bar, 24.0, 0.58);
        let skin = ui::skin();
        let caption = match v.overlay.focus {
            Focus::Bar(i) if !v.overlay.skip_focused && !v.overlay.card_focused => {
                geom.chips.get(i).map(|(c, _)| chip_text(*c, v))
            }
            _ => None,
        };
        show_title_phone(st, p, v, geom.title, caption.as_deref());
        let seek_placed = Placed {
            chips: geom.chips.clone(),
            bar: geom.bar,
            seek: geom.seek,
        };
        let knob = show_seek_style(st, p, v, &seek_placed, accent, PHONE_SEEK, &seek_skin());
        hits.knob = Some(to_design(knob, k));
        let focus_chip = match v.overlay.focus {
            Focus::Bar(i) if !v.overlay.skip_focused && !v.overlay.card_focused => Some(i),
            _ => None,
        };
        for (i, (chip, rect)) in geom.chips.iter().enumerate() {
            let state = if focus_chip == Some(i) {
                ChipState::Focus
            } else {
                ChipState::Rest
            };
            chip_part(p, &skin, *rect, state, accent);
            let c = chip_ink(&skin, state);
            let speed = speed_text(v.speed);
            let (which, text) = icon_for(*chip, v, &speed);
            glass_bench_ui::icon(p, *rect, which, text, skin.theme.type_scale.bold, c);
            if *chip == Chip::Volume && focus_chip == Some(i) {
                let track = Rect::new(rect.x + 12.0, rect.bottom() - 10.0, rect.w - 24.0, 4.0);
                let level = if v.muted {
                    0.0
                } else {
                    v.volume as f32 / 100.0
                };
                level_bar(p, &skin, track, level);
            }
        }
        if card_open && let Some(info) = v.programme {
            let rect = Rect::new(geom.bar.x, geom.bar.y - 16.0 - card_h, geom.bar.w, card_h);
            st.programme_card.summary(p, rect, info, true, 1.0);
            hits.programme = Some(to_design(rect, k));
        }
        hits.bar = Some(to_design(geom.bar, k));
        let track = Rect::new(geom.seek.x, geom.seek_row.y, geom.seek.w, geom.seek_row.h);
        hits.seek = Some(to_design(track, k));
        hits.chips = geom
            .chips
            .iter()
            .map(|(c, r)| (*c, to_design(*r, k)))
            .collect();
        p.pop_alpha();
    }
    if s.phase == Phase::Paused
        && v.pause_card
        && fade <= 0.01
        && let Some(text) = v.synopsis
    {
        let (x, w) = inner(phone);
        let mut lines = vec![crate::overlay_cards::CardLine::new(
            &s.title,
            glass_bench_widgets::Role::Title,
            2,
        )];
        if let Some(line) = v.episode_line {
            lines.push(crate::overlay_cards::CardLine::new(
                line,
                glass_bench_widgets::Role::Body,
                1,
            ));
        }
        lines.push(crate::overlay_cards::CardLine::new(
            text,
            glass_bench_widgets::Role::Body,
            6,
        ));
        st.cards.fitted_card_look(
            p,
            crate::phone_page::sheet_look(),
            (x, phone.safe[1] + PAD),
            w,
            &lines,
        );
    }
    if let Some((menu, items)) = &v.menu {
        let tabbed = v.info_tabs.len() > 1 && v.info_tabs.contains(menu);
        let tab_space = if tabbed {
            PHONE_TABS.h + PHONE_TABS.gap
        } else {
            0.0
        };
        let sheet_top = phone.safe[1] + PAD;
        let sheet_bottom = phone.height - phone.safe[3] - PAD;
        let (anchor, top, tabs) = if !sheet {
            let tp = Placed {
                chips: geom.chips.clone(),
                bar: geom.bar,
                seek: geom.seek,
            };
            let anchor = if tabbed {
                geom.bar.y - tab_space
            } else {
                geom.bar.y
            };
            (anchor, sheet_top, tabbed.then_some(tp))
        } else {
            let tp = Placed {
                chips: geom.chips.clone(),
                bar: Rect::new(
                    geom.bar.x,
                    sheet_top + 24.0 + PHONE_TABS.h,
                    geom.bar.w,
                    geom.bar.h,
                ),
                seek: geom.seek,
            };
            (
                sheet_bottom + crate::info_panel::PHONE.gap,
                sheet_top + tab_space,
                tabbed.then_some(tp),
            )
        };
        let menu_placed = Placed {
            chips: geom.chips.clone(),
            bar: Rect::new(geom.bar.x, anchor, geom.bar.w, geom.bar.h),
            seek: geom.seek,
        };
        let mp = MenuPlace::phone(geom.bar.w, top);
        let mut areas: Vec<Rect> = Vec::new();
        let (rect, rows) = if *menu == Menu::Programme {
            match v.programme {
                Some(info) => {
                    let rect = crate::programme_card::panel_rect(
                        st,
                        info,
                        menu_placed.bar,
                        top,
                        geom.bar.w,
                    );
                    let panel = st.programme_card.panel(p, rect, info);
                    hits.panel_back = Some(to_design(panel.back, k));
                    (panel.rect, Vec::new())
                }
                None => (
                    Rect::new(
                        menu_placed.bar.x,
                        menu_placed.bar.y - 24.0,
                        menu_placed.bar.w,
                        0.0,
                    ),
                    Vec::new(),
                ),
            }
        } else if *menu == Menu::Stats {
            match v.stats {
                Some(info) => {
                    let (rect, rows, cols) = crate::overlay_view::show_stats_menu(
                        st,
                        p,
                        info,
                        v,
                        &menu_placed,
                        &l,
                        accent,
                        crate::phone_page::sheet_look(),
                        crate::info_panel::PHONE,
                        top,
                    );
                    areas = cols;
                    (rect, rows)
                }
                None => (
                    Rect::new(
                        menu_placed.bar.x,
                        menu_placed.bar.y - 24.0,
                        menu_placed.bar.w,
                        0.0,
                    ),
                    Vec::new(),
                ),
            }
        } else {
            let (rect, rows, area) =
                crate::overlay_view::show_menu(st, p, *menu, items, v, &menu_placed, &mp, accent);
            areas = vec![area];
            (rect, rows)
        };
        if let Some(tp) = &tabs {
            let tab_hits = show_tabs_style(st, p, v, *menu, tp, accent, PHONE_TABS);
            hits.tabs = tab_hits
                .into_iter()
                .map(|(m, r)| (m, to_design(r, k)))
                .collect();
        }
        hits.menu_rect = Some(to_design(rect, k));
        hits.menu = rows
            .into_iter()
            .map(|(i, r)| (i, to_design(r, k)))
            .collect();
        hits.list_area = areas.into_iter().map(|r| to_design(r, k)).collect();
        hits.list_unit = k;
        hits.menu_row = mp.row_h * k;
    }
    p.pop_transform();
    hits
}

fn sheet_menu(v: &View, phone: &PhoneScreen, geom: &PhoneGeom) -> bool {
    let Some((menu, _)) = &v.menu else {
        return false;
    };
    let tabbed = v.info_tabs.len() > 1 && v.info_tabs.contains(menu);
    let tab_space = if tabbed {
        PHONE_TABS.h + PHONE_TABS.gap
    } else {
        0.0
    };
    let sheet_top = phone.safe[1] + PAD;
    let above = geom.bar.y - crate::info_panel::PHONE.gap * 2.0 - sheet_top - tab_space;
    above < crate::info_panel::PHONE.min_h
}

fn show_title_phone(st: &mut Stage, p: &mut Painter, v: &View, rect: Rect, caption: Option<&str>) {
    let skin = ui::skin();
    let weight = skin.theme.type_scale.bold;
    let side = caption
        .map(str::to_string)
        .or_else(|| v.end_clock.map(|e| format!("Ends {e}")));
    let side_style = TextStyle::new(TIME_SIZE, skin.theme.type_scale.regular, skin.txt(0.8));
    let side_w = match side.as_deref() {
        Some(s) => st.r.measure_text(s, &side_style).width.min(rect.w * 0.45),
        None => 0.0,
    };
    let title_w = (rect.w - side_w - if side.is_some() { TIME_GAP } else { 0.0 }).max(40.0);
    let style = TextStyle::new(TITLE_SIZE, weight, skin.txt(1.0))
        .width(title_w)
        .lines(1);
    let lh = TITLE_SIZE * skin.theme.type_scale.line_height;
    let y = rect.y + (rect.h - lh) * 0.5;
    p.text(rect.x, y, &v.session.title, style);
    if let Some(side) = side {
        let x = rect.x + rect.w - side_w;
        p.text(x, y, &side, side_style.width(side_w).lines(1));
    }
}
