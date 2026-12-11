use glass_bench_render::{Painter, TextStyle};
use tv_core::geom::{Color, Rect};

use crate::app::Env;
use crate::settings_registry::{self as registry, CategoryId};
use crate::settings_rows::{self, ROW_H};
use crate::stage::Stage;
use crate::ui::{self, INK, paper};

use super::{
    CAT_H, CAT_PITCH, CAT_TOP, COLUMN_BASE, CONTENT_TOP, HELP_GAP, HELP_H, Level, SettingsView,
};

impl SettingsView {
    fn paint_background(&self, p: &mut Painter, lay: &crate::layout::Layout) {
        p.gradient(lay.full, 0.0, INK, Color::hex(0x15202f), 160.0);
        p.radial(
            Rect::new(-300.0, 300.0, 1400.0, 1000.0),
            0.0,
            Color::hex(0x2f6b7a).alpha(0.25),
            Color::hex(0x2f6b7a).alpha(0.0),
        );
        p.radial(
            Rect::new(lay.w - 1100.0, -200.0, 1200.0, 900.0),
            0.0,
            Color::hex(0x2f6b7a).alpha(0.12),
            Color::hex(0x2f6b7a).alpha(0.0),
        );
    }

    fn paint_column(&mut self, p: &mut Painter, env: &Env, px: f32, width: f32) {
        let ids = self.cats_list.clone();
        let room = env.layout.h - HELP_H - 24.0 - 14.0 - CAT_TOP;
        let pitch = CAT_PITCH.min(room / ids.len().max(1) as f32);
        let item_h = (pitch - 8.0).min(CAT_H);
        for (i, id) in ids.iter().enumerate() {
            let cat = registry::category(*id);
            let rect = Rect::new(px, CAT_TOP + i as f32 * pitch, width, item_h);
            let focused = if self.level == Level::Column {
                self.anim.amt(i, 0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let selected = i == self.cat;
            let (f, ring) = ui::hover_split(focused);
            self.hits.item(rect, None, COLUMN_BASE + i, 0);
            ui::glass(p, rect, 28.0, 0.25);
            if selected && self.level == Level::Rows {
                p.fill(rect, 28.0, paper(0.16));
            }
            if f > 0.02 {
                p.glow(rect, 28.0, 30.0, paper(0.25 * f));
            }
            if f > 0.0 {
                p.fill(rect, 28.0, paper(0.10 + 0.86 * f + ui::hover_lift(0.10) * ring));
            }
            crate::glyphs::icon_badge(
                p,
                Rect::new(rect.x + 12.0, rect.y + (item_h - 52.0) * 0.5, 52.0, 52.0),
                cat.icon,
            );
            let text_w = width - 92.0;
            let tight = item_h < 71.0;
            p.text(
                rect.x + 78.0,
                if tight { rect.y + 1.0 } else { rect.y + 4.0 },
                cat.title,
                TextStyle::new(29.0, 700, ui::txt(1.0).mix(INK, f))
                    .width(text_w)
                    .lines(1),
            );
            p.text(
                rect.x + 78.0,
                rect.y + item_h - if tight { 26.5 } else { 31.0 },
                &self.summary_of(*id, env),
                TextStyle::new(21.0, 500, ui::txt(0.62).mix(INK, f))
                    .width(text_w)
                    .lines(1),
            );
        }
    }

    fn paint_rows(&mut self, st: &mut Stage, p: &mut Painter, env: &Env, x: f32, w: f32, visible: Rect) {
        let oy = CONTENT_TOP - self.scroll.offset();
        let lead = self.lead_rows();
        for (i, pref) in self.rows.clone().iter().enumerate() {
            let y = oy + self.span(lead + i).0;
            if y + ROW_H < visible.y || y > visible.bottom() {
                continue;
            }
            let (label, value, _hint) = self.data(*pref, env);
            let panel = Rect::new(x, y, w, ROW_H);
            let focus = if self.level == Level::Rows {
                self.anim.amt(lead + i, 0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            self.hits.item(panel, Some(visible), lead + i, 0);
            let look = settings_rows::RowLook {
                label: &label,
                value: &value,
                focus,
            };
            settings_rows::paint_row(st, p, panel, visible, &look);
        }
    }

    pub fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let e = self.appear.value();
        self.paint_background(p, &lay);
        p.snapshot_backdrop();
        self.hits.begin();
        ui::clock(p, &st.wall, &lay);
        let px = lay.col_x();
        let pw = lay.col_w();
        p.push_alpha(e);
        p.push_translate(0.0, (1.0 - e) * 40.0);

        let col_w = (pw * 0.31).clamp(380.0, 480.0);
        self.paint_column(p, env, px, col_w);

        let pane_x = px + col_w + 36.0;
        let pane_w = pw - col_w - 36.0;
        let cat = registry::category(self.category());
        p.text(
            pane_x,
            CAT_TOP - 4.0,
            cat.title,
            TextStyle::new(46.0, 700, ui::txt(1.0)).width(pane_w).lines(1),
        );

        let bottom = lay.h - HELP_H - HELP_GAP;
        let view_h = (bottom - CONTENT_TOP).max(100.0);
        let (last_top, last_h) = self.span(self.grid.row_count().saturating_sub(1));
        let spec = tv_core::scroll::ScrollSpec::screen(self.content_height(), view_h, lay.anchor)
            .last_row(last_top, last_h);
        self.scroll.set_extent(spec.extent(), view_h);
        if self.reveal_focus {
            self.reveal_focus = false;
            let (top, h) = self.span(self.grid.focus().row);
            let to = tv_core::scroll::scroll_target(&spec, top, h);
            self.glide_to(to, env.settings.reduced);
        }
        let visible = Rect::new(pane_x - 12.0, CONTENT_TOP - 8.0, pane_w + 24.0, view_h + 8.0);
        p.push_clip(visible);
        if self.category() == CategoryId::Sources {
            self.paint_sources(p, env, pane_x, pane_w, visible);
        }
        self.paint_rows(st, p, env, pane_x, pane_w, visible);
        p.pop_clip();

        let strip = Rect::new(px, lay.h - HELP_H - 24.0, pw, HELP_H);
        ui::glass(p, strip, 30.0, 0.35);
        p.text(
            strip.x + 32.0,
            strip.y + 12.0,
            &self.help_text(env),
            TextStyle::new(24.0, 500, ui::txt(0.8))
                .width(strip.w - 64.0)
                .lines(2),
        );
        p.pop_transform();
        p.pop_alpha();
    }
}
