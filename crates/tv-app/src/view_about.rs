use glass_bench_render::{Painter, TextStyle};
use glass_bench_ui::{QrModules, paint_qr};
use tv_core::about::{self, DONATE_ADDRESS, REPO_URL};
use tv_core::focus::Key;
use tv_core::geom::Rect;

use crate::app::Env;
use crate::panel::{Panel, PanelOutcome, PanelRow, ROW_H, paint_backdrop, paint_header};
use crate::stage::Stage;
use crate::ui::{self, txt};
use glass_bench_core::router::Hits;

const QR_SIDE: f32 = 520.0;
const GAP: f32 = 56.0;
const LINE_PITCH: f32 = 34.0;
const LINE_SIZE: f32 = 26.0;
const SCROLL_STEP: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Donate,
    Source,
    Licences,
}

pub struct AboutView {
    pub page: Page,
    qr: Option<QrModules>,
    lines: Vec<String>,
    wrapped_cols: usize,
    top: f32,
    hits: Hits,
}

impl AboutView {
    pub fn new(page: Page) -> AboutView {
        let qr = match page {
            Page::Donate => QrModules::new(&about::donate_uri()),
            Page::Source => QrModules::new(REPO_URL),
            Page::Licences => None,
        };
        AboutView {
            page,
            qr,
            lines: Vec::new(),
            wrapped_cols: 0,
            top: 0.0,
            hits: ui::hits(),
        }
    }

    pub fn title(&self) -> &'static str {
        match self.page {
            Page::Donate => "Donate with Bitcoin",
            Page::Source => "Source code",
            Page::Licences => "Licences",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self.page {
            Page::Donate => "Scan the code with a Bitcoin wallet, or copy the address",
            Page::Source => "Scan the code to open the repository on your phone",
            Page::Licences => "tvbench is free software, here are its terms and the parts it uses",
        }
    }

    pub fn payload(&self) -> String {
        match self.page {
            Page::Donate => about::donate_uri(),
            Page::Source => REPO_URL.to_string(),
            Page::Licences => String::new(),
        }
    }

    pub fn qr(&self) -> Option<&QrModules> {
        self.qr.as_ref()
    }

    fn shown_text(&self) -> &'static str {
        match self.page {
            Page::Donate => DONATE_ADDRESS,
            _ => REPO_URL,
        }
    }

    fn action_label(&self) -> &'static str {
        match self.page {
            Page::Donate => "Copy address",
            _ => "Open link",
        }
    }

    fn wrap_for(&mut self, st: &mut Stage, inner_w: f32) {
        let key = inner_w.to_bits() as usize;
        if self.wrapped_cols != key {
            self.wrapped_cols = key;
            self.lines = about::licence_document()
                .split('\n')
                .flat_map(|para| {
                    if para.trim().is_empty() {
                        vec![String::new()]
                    } else {
                        glass_bench_ui::break_lines(
                            &mut st.r,
                            para,
                            LINE_SIZE,
                            400,
                            inner_w,
                            usize::MAX,
                        )
                    }
                })
                .collect();
        }
    }

    fn paint_code_page(&mut self, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        let top = 262.0 + lay.vshift();
        let room = (lay.h - top - 70.0).max(120.0);
        let mut side = 0.0;
        if let Some(qr) = &self.qr {
            let r = paint_qr(p, qr, (x, top), QR_SIDE.min(room), lay.scale);
            side = r.w;
        }
        let tx = x + side + GAP;
        let tw = (w - side - GAP).max(200.0);
        p.text(
            tx,
            top,
            if self.page == Page::Donate {
                "Bitcoin address"
            } else {
                "Repository"
            },
            TextStyle::new(24.0, 500, txt(0.6)).width(tw).lines(1),
        );
        p.text(
            tx,
            top + 40.0,
            self.shown_text(),
            TextStyle::new(34.0, 600, txt(0.95)).width(tw).lines(3),
        );
        let row = Rect::new(tx, top + 40.0 + 34.0 * 1.25 * 3.0 + 40.0, tw, ROW_H);
        self.hits.item(row, None, 0, 0);
        ui::paint_row(p, row, 1.0);
        let ink = ui::row_ink(1.0);
        p.text(
            row.x + 36.0,
            row.y + (ROW_H - 30.0 * 1.25) * 0.5,
            self.action_label(),
            TextStyle::new(30.0, 700, ink).width(row.w - 72.0).lines(1),
        );
    }

    fn paint_licences(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        let lay = env.layout;
        let x = lay.col_x();
        let w = lay.col_w().min(1500.0);
        let top = 262.0 + lay.vshift();
        let room = (lay.h - top - 120.0).max(LINE_PITCH * 4.0);
        let inner_w = w - 72.0;
        self.wrap_for(st, inner_w);
        let shown = (((room - 24.0) / LINE_PITCH).floor() as usize).max(2);
        let panel = Rect::new(x, top, w, shown as f32 * LINE_PITCH + 24.0);
        ui::glass(p, panel, 40.0, 0.25);
        let count = self.lines.len();
        self.top = self.top.clamp(0.0, count.saturating_sub(shown) as f32);
        let offset = self
            .hits
            .follow_rows(self.top, count, shown, env.settings.reduced);
        let first = (offset.round().max(0.0) as usize).min(count.saturating_sub(shown));
        p.push_clip(panel);
        for (n, line) in self.lines.iter().enumerate().skip(first).take(shown) {
            let y = panel.y + 12.0 + (n - first) as f32 * LINE_PITCH;
            self.hits.item(
                Rect::new(panel.x, y, panel.w, LINE_PITCH),
                Some(panel),
                n,
                0,
            );
            p.text(
                panel.x + 36.0,
                y,
                line,
                TextStyle::new(LINE_SIZE, 400, txt(0.85))
                    .width(inner_w)
                    .lines(1),
            );
        }
        p.pop_clip();
        if let Some((at, len)) = self.hits.row_scroller().thumb(panel.h - 24.0, 48.0) {
            p.fill(
                Rect::new(panel.right() - 14.0, panel.y + 12.0 + at, 6.0, len),
                3.0,
                txt(0.35),
            );
        }
    }
}

impl Panel for AboutView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        match (self.page, key) {
            (Page::Donate, Key::Select) => PanelOutcome::Copy(DONATE_ADDRESS.to_string()),
            (Page::Source, Key::Select) => PanelOutcome::OpenUrl(REPO_URL.to_string()),
            (Page::Licences, Key::Down) => {
                self.top += SCROLL_STEP;
                PanelOutcome::None
            }
            (Page::Licences, Key::Up) => {
                self.top = (self.top - SCROLL_STEP).max(0.0);
                PanelOutcome::None
            }
            _ => PanelOutcome::None,
        }
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        self.hits.step_rows(dt);
    }

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        paint_backdrop(p, env);
        self.hits.begin();
        paint_header(p, env, self.title(), self.subtitle(), None);
        match self.page {
            Page::Licences => self.paint_licences(st, p, env),
            _ => self.paint_code_page(p, env),
        }
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, _row: usize) {}

    fn rows(&self) -> Vec<PanelRow> {
        match self.page {
            Page::Licences => self
                .lines
                .iter()
                .map(|l| PanelRow {
                    title: l.clone(),
                    ..PanelRow::default()
                })
                .collect(),
            _ => vec![PanelRow {
                title: self.action_label().to_string(),
                detail: self.shown_text().to_string(),
                ..PanelRow::default()
            }],
        }
    }

    fn selected(&self) -> usize {
        0
    }
}
