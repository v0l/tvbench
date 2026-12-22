use glass_bench_core::geom::{Color, Rect};
use glass_bench_render::Painter;
use glass_bench_widgets::look::glass_stack;
use glass_bench_widgets::{Align, Id, Mark, Query, Responses, Role, Space, SurfaceStyle, Tree};

use crate::page_head::rgb;
use crate::pane::Pane;
use crate::panel::PanelRow;
use crate::ui;

const ROW: Id = Id::new("scan-row");
const HEAD_H: f32 = 52.0;
const PAD: f32 = 28.0;

#[derive(Default)]
pub struct ScanCards {
    current: Pane,
    transponders: Pane,
    services: Pane,
}

pub struct Window {
    pub first: usize,
    pub shown: usize,
    pub pitch: f32,
    pub row_h: f32,
    pub selected: Option<usize>,
    pub lit: bool,
}

pub struct Chip<'a> {
    pub word: &'a str,
    pub fill: Color,
}

pub struct Current<'a> {
    pub head: &'a str,
    pub sub: &'a str,
    pub tuning: Option<Tuning<'a>>,
}

pub struct Tuning<'a> {
    pub chip: Chip<'a>,
    pub strength: u8,
    pub signal: &'a str,
    pub quality: &'a str,
    pub on: &'a str,
    pub narrow: bool,
}

pub struct ServiceRow<'a> {
    pub number: u32,
    pub name: &'a str,
    pub radio: bool,
    pub hd: bool,
    pub encrypted: bool,
}

fn glass() -> SurfaceStyle {
    SurfaceStyle::new(glass_stack(&ui::theme(), 0.25))
}

fn row_h(t: &mut Tree, h: f32, w: f32) {
    t.row().w(w).h(h).align(Align::Center).gap(Space::None);
}

fn heading(t: &mut Tree, text: &str, w: f32) {
    row_h(t, HEAD_H, w);
    t.spacer().flex(0.0).w(PAD);
    t.label(text)
        .role(Role::Title)
        .text_size(26.0)
        .dim()
        .w(w - PAD * 2.0)
        .wrap_lines(1);
    t.end();
}

fn empty_note(t: &mut Tree, text: &str, w: f32) {
    row_h(t, 40.0, w);
    t.spacer().flex(0.0).w(PAD);
    t.label(text)
        .role(Role::Hint)
        .text_size(24.0)
        .dim()
        .w(w - PAD * 2.0)
        .wrap_lines(1);
    t.end();
}

impl ScanCards {
    pub fn step(&mut self, dt: f32) {
        self.current.step(dt);
        self.transponders.step(dt);
        self.services.step(dt);
    }

    pub fn current(&mut self, p: &mut Painter, rect: Rect, c: &Current) {
        let line_w = rect.w - 72.0;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass())
                .w(rect.w)
                .h(rect.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            match &c.tuning {
                None => {
                    t.spacer().flex(0.0).h(18.0);
                    row_h(t, 60.0, rect.w);
                    t.spacer().flex(0.0).w(36.0);
                    t.label(c.head)
                        .role(Role::Title)
                        .dim()
                        .w(line_w)
                        .wrap_lines(1);
                    t.end();
                    if !c.sub.is_empty() {
                        row_h(t, 40.0, rect.w);
                        t.spacer().flex(0.0).w(36.0);
                        t.label(c.sub)
                            .role(Role::Body)
                            .text_size(26.0)
                            .dim()
                            .w(line_w)
                            .wrap_lines(1);
                        t.end();
                    }
                }
                Some(tu) => {
                    let chip_w = 210.0;
                    t.spacer().flex(0.0).h(16.0);
                    row_h(t, 48.0, rect.w);
                    t.spacer().flex(0.0).w(36.0);
                    t.label(c.head)
                        .role(Role::Title)
                        .w(rect.w - 36.0 - chip_w - 48.0)
                        .wrap_lines(1);
                    t.spacer().flex(1.0);
                    t.badge(tu.chip.word)
                        .tint(rgb(tu.chip.fill))
                        .w(chip_w)
                        .h(48.0);
                    t.spacer().flex(0.0).w(24.0);
                    t.end();
                    t.spacer().flex(0.0).h(24.0);
                    row_h(t, 40.0, rect.w);
                    t.spacer().flex(0.0).w(36.0);
                    t.meter(f32::from(tu.strength) / 100.0).w(56.0).h(36.0);
                    t.spacer().flex(0.0).w(18.0);
                    t.label(tu.signal)
                        .role(Role::Body)
                        .text_size(28.0)
                        .w(230.0)
                        .wrap_lines(1);
                    t.label(tu.quality)
                        .role(Role::Body)
                        .text_size(28.0)
                        .w(260.0)
                        .wrap_lines(1);
                    if !tu.narrow {
                        t.label(tu.on)
                            .role(Role::Hint)
                            .text_size(24.0)
                            .dim()
                            .w((rect.w - 36.0 - 56.0 - 18.0 - 230.0 - 260.0 - 36.0).max(100.0))
                            .wrap_lines(1);
                    }
                    t.end();
                    if tu.narrow {
                        row_h(t, 40.0, rect.w);
                        t.spacer().flex(0.0).w(36.0);
                        t.label(tu.on)
                            .role(Role::Hint)
                            .text_size(24.0)
                            .dim()
                            .w(line_w)
                            .wrap_lines(1);
                        t.end();
                    }
                }
            }
            t.end();
        };
        self.current.run(p, rect, false, &mut build);
    }

    pub fn transponders(
        &mut self,
        p: &mut Painter,
        rect: Rect,
        title: &str,
        rows: &[&PanelRow],
        win: &Window,
        empty: &str,
    ) -> Vec<(usize, Rect)> {
        self.pane_rows(
            PaneKind::Transponders,
            p,
            rect,
            title,
            win,
            empty,
            rows.len(),
            |t, i, w, lit| {
                let r = rows[i];
                let tw = w - 56.0 - if r.meter.is_some() { 80.0 } else { 0.0 };
                t.col().w(tw).align(Align::Start).gap(Space::None);
                let title = t
                    .label(&r.title)
                    .role(Role::Title)
                    .text_size(28.0)
                    .w(tw)
                    .wrap_lines(1);
                if r.dim && !lit {
                    title.alpha(0.5);
                }
                let detail = t
                    .label(&r.detail)
                    .role(Role::Hint)
                    .text_size(22.0)
                    .dim()
                    .w(tw)
                    .wrap_lines(1);
                if r.dim && !lit {
                    detail.alpha(0.6);
                }
                t.end();
                if let Some(m) = r.meter {
                    t.spacer().flex(1.0);
                    t.meter(f32::from(m) / 100.0).w(56.0).h(36.0);
                }
            },
        )
    }

    pub fn services(
        &mut self,
        p: &mut Painter,
        rect: Rect,
        title: &str,
        rows: &[ServiceRow],
        win: &Window,
        empty: &str,
    ) -> Vec<(usize, Rect)> {
        self.pane_rows(
            PaneKind::Services,
            p,
            rect,
            title,
            win,
            empty,
            rows.len(),
            |t, i, w, _| {
                let r = &rows[i];
                let name_w = (w - 88.0 - 36.0 - 64.0 - 96.0 - 24.0).max(40.0);
                t.label(&r.number.to_string())
                    .role(Role::Hint)
                    .text_size(24.0)
                    .dim()
                    .w(60.0)
                    .wrap_lines(1);
                t.spacer().flex(0.0).w(16.0);
                t.label(r.name)
                    .role(Role::Title)
                    .text_size(28.0)
                    .w(name_w)
                    .wrap_lines(1);
                t.spacer().flex(1.0);
                t.badge(if r.radio { "Radio" } else { "TV" })
                    .role(Role::Hint)
                    .text_size(20.0)
                    .w(84.0)
                    .h(34.0);
                if r.hd {
                    t.spacer().flex(0.0).w(8.0);
                    t.mark(Mark::Hd);
                }
                if r.encrypted {
                    t.spacer().flex(0.0).w(8.0);
                    t.mark(Mark::Lock);
                }
                t.spacer().flex(0.0).w(12.0);
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn pane_rows(
        &mut self,
        kind: PaneKind,
        p: &mut Painter,
        rect: Rect,
        title: &str,
        win: &Window,
        empty: &str,
        count: usize,
        mut cells: impl FnMut(&mut Tree, usize, f32, bool),
    ) -> Vec<(usize, Rect)> {
        let pane = match kind {
            PaneKind::Transponders => &mut self.transponders,
            PaneKind::Services => &mut self.services,
        };
        pane.ui.set_pointer_override(Some(ui::pointer_mode()));
        if let Some(s) = win.selected {
            pane.ui.set_focus(ROW.index(s as u32));
        }
        let inner = rect.w - 24.0;
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.panel()
                .effects(glass())
                .w(rect.w)
                .h(rect.h)
                .pad_xy(Space::None, Space::None)
                .gap(Space::None)
                .align(Align::Start);
            heading(t, title, rect.w);
            if count == 0 {
                empty_note(t, empty, rect.w);
            }
            for k in 0..win.shown.min(count) {
                let i = win.first + k;
                if i >= count {
                    break;
                }
                row_h(t, win.pitch, rect.w);
                t.spacer().flex(0.0).w(12.0);
                let focused = win.selected == Some(i);
                let r = t
                    .list_row(ROW.index(i as u32))
                    .w(inner)
                    .h(win.row_h)
                    .gap(Space::None)
                    .pad_xy(Space::None, Space::None)
                    .align(Align::Center);
                if !focused {
                    r.passive();
                }
                t.spacer().flex(0.0).w(16.0);
                cells(t, i, inner - 16.0, focused && win.lit);
                t.end();
                t.end();
            }
            t.end();
        };
        pane.run(p, rect, false, &mut build);
        (win.first..(win.first + win.shown).min(count))
            .filter_map(|i| {
                let r = pane.ui.responses.get(ROW.index(i as u32)).rect;
                (r.w > 0.0).then(|| (i, Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h)))
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
enum PaneKind {
    Transponders,
    Services,
}
