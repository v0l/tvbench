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
const TEXT_UNDER_CODE: f32 = 420.0;
const NO_REMOTE: &str = "The phone remote is not running on this device";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePairing {
    pub code: String,
    pub url: String,
    pub link: String,
    pub paired: usize,
}

impl RemotePairing {
    pub fn read(link: &crate::app::RemoteLink) -> RemotePairing {
        let code = link.service.code();
        RemotePairing {
            link: tv_remote::protocol::pair_link(&link.url, &code),
            url: link.url.clone(),
            paired: link.service.paired_count(),
            code,
        }
    }

    pub fn shown(&self) -> String {
        format!("Code {}\n{}", self.code, self.url)
    }

    pub fn paired_text(&self) -> String {
        match self.paired {
            0 => "No phone is paired".to_string(),
            1 => "1 phone is paired".to_string(),
            n => format!("{n} phones are paired"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Donate,
    Source,
    Remote,
    Licences,
    #[cfg(feature = "os")]
    Ssh,
}

impl Page {
    fn is_text(self) -> bool {
        !matches!(self, Page::Donate | Page::Source | Page::Remote)
    }
}

pub struct AboutView {
    pub page: Page,
    qr: Option<QrModules>,
    qr_at: Option<Rect>,
    remote: Option<RemotePairing>,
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
            Page::Remote => None,
            Page::Licences => None,
            #[cfg(feature = "os")]
            Page::Ssh => None,
        };
        AboutView {
            page,
            qr,
            qr_at: None,
            remote: None,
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
            Page::Remote => "Phone remote",
            Page::Licences => "Licences",
            #[cfg(feature = "os")]
            Page::Ssh => "SSH connection",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self.page {
            Page::Donate => "Scan the code with a Bitcoin wallet, or copy the address",
            Page::Source => "Scan the code to open the repository on your phone",
            Page::Remote => "Scan the code with your phone, on the same network as this screen",
            Page::Licences => "tvbench is free software, here are its terms and the parts it uses",
            #[cfg(feature = "os")]
            Page::Ssh => "How to reach this box over your network",
        }
    }

    pub fn payload(&self) -> String {
        match self.page {
            Page::Donate => about::donate_uri(),
            Page::Source => REPO_URL.to_string(),
            Page::Remote => self
                .remote
                .as_ref()
                .map(|r| r.link.clone())
                .unwrap_or_default(),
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

    pub fn with_remote(mut self, link: Option<&crate::app::RemoteLink>) -> AboutView {
        if self.page == Page::Remote {
            self.follow_remote(link);
        }
        self
    }

    fn follow_remote(&mut self, link: Option<&crate::app::RemoteLink>) {
        let now = link.map(RemotePairing::read);
        if self.remote != now {
            self.qr = now.as_ref().and_then(|r| QrModules::new(&r.link));
            self.remote = now;
        }
    }

    fn shown_text(&self) -> String {
        match self.page {
            Page::Donate => DONATE_ADDRESS.to_string(),
            Page::Remote => match &self.remote {
                Some(r) => r.shown(),
                None => NO_REMOTE.to_string(),
            },
            _ => REPO_URL.to_string(),
        }
    }

    fn action_label(&self) -> &'static str {
        match self.page {
            Page::Donate => "Copy address",
            Page::Remote => "Forget paired phones",
            _ => "Open link",
        }
    }

    fn caption(&self) -> String {
        match self.page {
            Page::Donate => "Bitcoin address".to_string(),
            Page::Remote => match &self.remote {
                Some(r) => format!(
                    "Plain HTTP on your local network, so trust your LAN. Or open the address and type the code. {}",
                    r.paired_text()
                ),
                None => "Not available".to_string(),
            },
            _ => "Repository".to_string(),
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
    fn press(&mut self, key: Key, env: &Env) -> PanelOutcome {
        match (self.page, key) {
            (Page::Donate, Key::Select) => PanelOutcome::Copy(DONATE_ADDRESS.to_string()),
            (Page::Source, Key::Select) => PanelOutcome::OpenUrl(REPO_URL.to_string()),
            (Page::Remote, Key::Select) => {
                if let Some(link) = &env.remote {
                    link.service.forget_all();
                    log::info!("phone remote: paired phones forgotten");
                }
                PanelOutcome::None
            }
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

    fn step(&mut self, dt: f32, env: &Env) {
        if self.page == Page::Remote {
            self.follow_remote(env.remote.as_ref());
        }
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
                let stacked = lay.stacked();
                let code_side = if stacked {
                    w.min(room - TEXT_UNDER_CODE)
                } else {
                    QR_SIDE.min(room)
                };
                let mut side = 0.0;
                self.qr_at = None;
                if let Some(qr) = &self.qr {
                    let r = paint_qr(p, qr, (lay.col_x(), top), code_side, lay.scale);
                    side = r.w;
                    self.qr_at = Some(r);
                }
                let text_at = if stacked {
                    let under = top + side + GAP * 0.5;
                    Rect::new(lay.col_x(), under, w, (lay.h - under - 70.0).max(120.0))
                } else {
                    let tx = lay.col_x() + side + GAP;
                    Rect::new(tx, top, (w - side - GAP).max(200.0), room)
                };
                let caption = self.caption();
                let (shown_text, action) = (self.shown_text(), self.action_label());
                self.panes
                    .code(p, &mut self.hits, text_at, &caption, &shown_text, action);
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
                detail: self.shown_text(),
                value: self.payload(),
                ..PanelRow::default()
            }],
        }
    }

    fn selected(&self) -> usize {
        0
    }

    fn scan_code_rect(&self) -> Option<Rect> {
        self.qr_at
    }
}
