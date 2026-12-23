use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use glass_bench_ui::{QrModules, paint_qr};
use tv_core::about::{self, DONATE_ADDRESS, REPO_URL};

use crate::app::Env;
use crate::panel::{Panel, PanelOutcome, PanelRow, show_backdrop};
use crate::stage::Stage;
use crate::ui;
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
    #[cfg(feature = "os")]
    Ssh,
}

impl Page {
    fn is_text(self) -> bool {
        !matches!(self, Page::Donate | Page::Source)
    }
}

pub struct AboutView {
    pub page: Page,
    qr: Option<QrModules>,
    document: String,
    lines: Vec<String>,
    wrapped_cols: usize,
    top: f32,
    hits: Hits,
    head: crate::page_head::PageHead,
    panes: crate::about_panes::AboutPanes,
}

impl AboutView {
    pub fn new(page: Page) -> AboutView {
        let qr = match page {
            Page::Donate => QrModules::new(&about::donate_uri()),
            Page::Source => QrModules::new(REPO_URL),
            Page::Licences => None,
            #[cfg(feature = "os")]
            Page::Ssh => None,
        };
        AboutView {
            page,
            qr,
            document: match page {
                Page::Licences => about::licence_document(),
                _ => String::new(),
            },
            lines: Vec::new(),
            wrapped_cols: 0,
            top: 0.0,
            hits: ui::hits(),
            head: crate::page_head::PageHead::new(),
            panes: crate::about_panes::AboutPanes::new(),
        }
    }

    pub fn title(&self) -> &'static str {
        match self.page {
            Page::Donate => "Donate with Bitcoin",
            Page::Source => "Source code",
            Page::Licences => "Licences",
            #[cfg(feature = "os")]
            Page::Ssh => "SSH connection",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self.page {
            Page::Donate => "Scan the code with a Bitcoin wallet, or copy the address",
            Page::Source => "Scan the code to open the repository on your phone",
            Page::Licences => "tvbench is free software, here are its terms and the parts it uses",
            #[cfg(feature = "os")]
            Page::Ssh => "How to reach this box over your network",
        }
    }

    pub fn payload(&self) -> String {
        match self.page {
            Page::Donate => about::donate_uri(),
            Page::Source => REPO_URL.to_string(),
            Page::Licences => String::new(),
            #[cfg(feature = "os")]
            Page::Ssh => String::new(),
        }
    }

    #[cfg(feature = "os")]
    pub fn with_ssh(mut self, switch: Option<&tv_core::ssh_switch::SshSwitch>) -> AboutView {
        if let (Page::Ssh, Some(switch)) = (self.page, switch) {
            self.document = crate::ssh_info::SshInfo::load(switch).document();
        }
        self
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
            self.lines = self
                .document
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
                        .into_iter()
                        .map(|range| para[range].to_string())
                        .collect()
                    }
                })
                .collect();
        }
    }
}

impl Panel for AboutView {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        match (self.page, key) {
            (Page::Donate, Key::Select) => PanelOutcome::Copy(DONATE_ADDRESS.to_string()),
            (Page::Source, Key::Select) => PanelOutcome::OpenUrl(REPO_URL.to_string()),
            (page, Key::Down) if page.is_text() => {
                self.top += SCROLL_STEP;
                PanelOutcome::None
            }
            (page, Key::Up) if page.is_text() => {
                self.top = (self.top - SCROLL_STEP).max(0.0);
                PanelOutcome::None
            }
            _ => PanelOutcome::None,
        }
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        self.hits.step_rows(dt);
        self.panes.step(dt);
    }

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        show_backdrop(p, env);
        self.hits.begin();
        let lay = env.layout;
        let at = Rect::new(
            lay.col_x(),
            130.0 + lay.vshift(),
            lay.col_w().min(1500.0),
            0.0,
        );
        self.head.paint(
            p,
            at,
            self.title(),
            self.subtitle(),
            &crate::page_head::Status {
                lines: &[],
                note: None,
            },
        );
        let top = 262.0 + lay.vshift();
        let w = lay.col_w().min(1500.0);
        match self.page {
            page if page.is_text() => {
                let room = (lay.h - top - 120.0).max(LINE_PITCH * 4.0);
                self.wrap_for(st, w - 72.0);
                let area = Rect::new(lay.col_x(), top, w, room);
                let shown = self.panes.licences(
                    p,
                    &mut self.hits,
                    area,
                    &self.lines,
                    self.top,
                    env.settings.reduced,
                );
                let count = self.lines.len();
                self.top = self.top.clamp(0.0, count.saturating_sub(shown) as f32);
            }
            _ => {
                let room = (lay.h - top - 70.0).max(120.0);
                let mut side = 0.0;
                if let Some(qr) = &self.qr {
                    let r = paint_qr(p, qr, (lay.col_x(), top), QR_SIDE.min(room), lay.scale);
                    side = r.w;
                }
                let tx = lay.col_x() + side + GAP;
                let tw = (w - side - GAP).max(200.0);
                let caption = if self.page == Page::Donate {
                    "Bitcoin address"
                } else {
                    "Repository"
                };
                let (shown_text, action) = (self.shown_text(), self.action_label());
                self.panes.code(
                    p,
                    &mut self.hits,
                    Rect::new(tx, top, tw, room),
                    caption,
                    shown_text,
                    action,
                );
            }
        }
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, _row: usize) {}

    fn rows(&self) -> Vec<PanelRow> {
        match self.page {
            page if page.is_text() => self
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
