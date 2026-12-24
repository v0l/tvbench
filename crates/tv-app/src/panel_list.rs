use glass_bench_core::geom::Rect;
use glass_bench_core::router::Hits;
use glass_bench_render::Painter;
use glass_bench_widgets::{Align, Id, Query, Responses, Role, Space, Tree};

use crate::app::Env;
use crate::page_head::{HEAD_H, rgb};
use crate::pane::Pane;
use crate::panel::{PanelRow, ROW_H, ROW_PITCH};
use crate::theme::Hue;

const LIST: Id = Id::new("panel-list");
const PAD: f32 = 12.0;
const MAX_W: f32 = 1500.0;

pub struct ListLook<'a> {
    pub title: &'a str,
    pub sub: &'a str,
    pub header_meter: Option<(u8, &'a str)>,
    pub rows: &'a [PanelRow],
    pub selected: usize,
}

impl<'a> ListLook<'a> {
    pub fn of(title: &'a str, sub: &'a str, rows: &'a [PanelRow], selected: usize) -> ListLook<'a> {
        ListLook {
            title,
            sub,
            header_meter: None,
            rows,
            selected,
        }
    }
}

#[derive(Default)]
pub struct PanelList {
    pane: Pane,
    mark: Option<Rect>,
}

fn row_id(n: usize) -> Id {
    LIST.index(n as u32)
}

fn mark_id(n: usize) -> Id {
    LIST.index(n as u32).index(1)
}

fn build_row(t: &mut Tree, n: usize, row: &PanelRow, sel: bool) {
    t.list_row(row_id(n))
        .h(ROW_H)
        .gap(Space::Md)
        .pad_xy(Space::Lg, Space::None);
    t.col().flex(1.0).align(Align::Stretch);
    let faded = row.dim && !sel;
    let title = t.label(&row.title).role(Role::Title).wrap_lines(1);
    if row.bad && !sel {
        title.tint(rgb(Hue::Error.color()));
    } else if faded {
        title.alpha(0.5);
    }
    if !row.detail.is_empty() {
        let d = t.label(&row.detail).role(Role::Hint).dim().wrap_lines(1);
        if row.bad && !sel {
            d.tint(rgb(Hue::Error.color()));
        } else if faded {
            d.alpha(0.6);
        }
    }
    t.end();
    if let Some((w, h)) = row.mark {
        t.custom(mark_id(n), w, h).align(Align::Center);
    }
    if !row.value.is_empty() {
        let v = t
            .label(&row.value)
            .role(Role::Title)
            .max_w(300.0)
            .wrap_lines(1);
        if faded {
            v.alpha(0.5);
        }
    }
    if let Some(m) = row.meter {
        let v = t.meter(f32::from(m) / 100.0).w(56.0).h(36.0);
        if faded {
            v.alpha(0.5);
        }
    }
    t.end();
}

impl PanelList {
    pub fn new() -> PanelList {
        PanelList::default()
    }

    pub fn show(
        &mut self,
        p: &mut Painter,
        hits: &mut Hits,
        env: &Env,
        (title, sub): (&str, &str),
        rows: &[PanelRow],
        selected: usize,
    ) {
        crate::panel::show_backdrop(p, env);
        self.paint(p, hits, env, &ListLook::of(title, sub, rows, selected));
    }

    pub fn step(&mut self, hits: &Hits, dt: f32) {
        hits.step_rows(dt);
        self.pane.step(dt);
    }

    pub fn paint(&mut self, p: &mut Painter, hits: &mut Hits, env: &Env, look: &ListLook) -> usize {
        let lay = env.layout;
        let x = lay.col_x();
        let w = lay.col_w().min(MAX_W);
        let top = 130.0 + lay.vshift();
        let room = lay.h - top - HEAD_H - 70.0;
        let visible = ((room / ROW_PITCH).floor() as usize).clamp(2, 14);
        let shown = look.rows.len().min(visible);
        let list_h = shown.max(1) as f32 * ROW_PITCH + PAD;
        let area = Rect::new(x, top, w, HEAD_H + list_h);
        let anchor = lay.anchor_within(top + HEAD_H + PAD, shown.max(1) as f32 * ROW_PITCH);
        let spec = tv_core::scroll::ScrollSpec::new(look.rows.len() as f32, visible as f32, anchor);
        let target = tv_core::scroll::scroll_target(&spec, look.selected as f32, 1.0).round();
        hits.begin();
        let offset = hits.follow_rows(target, look.rows.len(), shown, env.settings.reduced);
        let first = (offset.round().max(0.0) as usize).min(look.rows.len().saturating_sub(shown));
        let mut build = |t: &mut Tree, _: &Responses, _: &Query| {
            t.col().align(Align::Stretch);
            t.row().h(HEAD_H).align(Align::Start);
            t.col().flex(1.0).align(Align::Start);
            crate::page_head::head(t, look.title, look.sub);
            t.end();
            if let Some((percent, text)) = look.header_meter {
                t.row().gap(Space::Sm).align(Align::Center).max_w(w * 0.55);
                t.meter(f32::from(percent) / 100.0).w(56.0).h(36.0);
                t.label(text).role(Role::Body);
                t.end();
            }
            t.end();
            t.panel().h(list_h).pad(Space::None).align(Align::Stretch);
            t.col()
                .pad_xy(Space::Sm, Space::Sm)
                .gap(Space::None)
                .row_gap(ROW_PITCH - ROW_H);
            if look.rows.is_empty() {
                t.label("Nothing here yet.").role(Role::Hint).dim();
            }
            for (n, row) in look.rows.iter().enumerate().skip(first).take(shown) {
                build_row(t, n, row, n == look.selected);
                t.spacer().h(ROW_PITCH - ROW_H);
            }
            t.end();
            t.end();
            t.end();
        };
        if !look.rows.is_empty() {
            self.pane.ui.set_focus(row_id(look.selected));
        }
        self.pane.layout(area, env.settings.reduced, &mut build);
        let panel = Rect::new(x, top + HEAD_H, w, list_h);
        for n in first..(first + shown).min(look.rows.len()) {
            let r = self.pane.ui.responses.get(row_id(n)).rect;
            if r.w > 0.0 {
                hits.item(Rect::new(x + r.x, top + r.y, r.w, r.h), Some(panel), n, 0);
            }
        }
        self.mark = (first..(first + shown).min(look.rows.len()))
            .filter(|n| look.rows[*n].mark.is_some())
            .map(|n| self.pane.ui.responses.get(mark_id(n)).rect)
            .find(|r| r.w > 0.0)
            .map(|r| Rect::new(x + r.x, top + r.y, r.w, r.h));
        self.pane.draw(p, area);
        shown
    }

    pub fn mark(&self) -> Option<Rect> {
        self.mark
    }
}
