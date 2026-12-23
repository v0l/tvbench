mod paint;

use std::sync::Arc;

use crate::theme::Hue;

use glass_bench_core::focus::Key;
use glass_bench_core::geom::Rect;
use glass_bench_render::Painter;
use tv_providers::tuner::TunerBackend;
use tv_providers::tuner::book::Kind;
use tv_providers::tuner::connector::{self, ScanControl, ScanView};
use tv_providers::tuner::progress::{self, FoundService, Lock, Phase};
use tv_providers::tuner::scan::Collect;

use crate::app::Env;
use crate::layout::Layout;
use crate::panel::{Panel, PanelOutcome, PanelRow, show_backdrop};
use crate::stage::Stage;
use glass_bench_core::router::Hits;

pub struct ScanJob {
    pub id: String,
    pub plan: String,
    pub backend: Arc<dyn TunerBackend>,
    pub table: Vec<tv_providers::tuner::Tune>,
    pub timing: Collect,
}

const SERVICE_ROW_BASE: usize = 1_000_000;
const TR_PITCH: f32 = 84.0;
const TR_H: f32 = 76.0;
const SV_PITCH: f32 = 60.0;
const SV_H: f32 = 52.0;
const LIST_HEAD: f32 = 52.0;
const CURRENT_H: f32 = 150.0;

pub fn window_top(
    scroll: &crate::list_scroll::ListScroll,
    sel: Option<usize>,
    visible: usize,
    len: usize,
) -> usize {
    if len == 0 {
        return 0;
    }
    let newest = len - 1;
    let visible = visible.max(1);
    let span = sel.map(|s| ((newest - s.min(newest)) as f32, 1.0));
    let first = scroll
        .follow_span(span, len as f32, visible as f32, true)
        .round()
        .max(0.0) as usize;
    newest - first.min(newest)
}

#[derive(Clone, Debug, Default)]
struct ListState {
    sel: Option<usize>,
    scroller: crate::list_scroll::ListScroll,
    shown_top: std::cell::Cell<usize>,
    held_top: Option<usize>,
}

impl ListState {
    fn top(&self, visible: usize, len: usize) -> usize {
        let top = match self.held_top {
            Some(t) => t.min(len.saturating_sub(1)),
            None => window_top(&self.scroller, self.sel, visible, len),
        };
        self.shown_top.set(top);
        top
    }

    fn point_at(&mut self, age: usize) {
        self.held_top = Some(self.shown_top.get());
        self.sel = Some(age);
    }

    fn step(&mut self, up: bool, len: usize) {
        if len == 0 {
            return;
        }
        let newest = len - 1;
        self.held_top = None;
        self.sel = Some(match self.sel {
            None => newest,
            Some(s) if up => (s + 1).min(newest),
            Some(s) => s.saturating_sub(1),
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Transponders,
    Services,
}

pub struct ScanScreen {
    job: Option<ScanJob>,
    ctl: Option<Arc<ScanControl>>,
    view: ScanView,
    hint: Option<String>,
    id: String,
    plan: String,
    tr: ListState,
    sv: ListState,
    side: Side,
    detail: Option<String>,
    since_refresh: f32,
    started: bool,
    hits: Hits,
    head: crate::page_head::PageHead,
}

fn quality_of(label: &str) -> Option<u8> {
    let at = label.find("quality ")?;
    label[at + 8..]
        .trim_end_matches('%')
        .split('%')
        .next()?
        .trim()
        .parse()
        .ok()
}

pub fn rows_of(v: &ScanView) -> Vec<PanelRow> {
    let board = &v.board.rows;
    let first = v.lines.len().saturating_sub(board.len());
    v.lines
        .iter()
        .enumerate()
        .rev()
        .map(
            |(i, (khz, label))| match i.checked_sub(first).and_then(|k| board.get(k)) {
                Some(r) => {
                    let mut title = progress::tune_label(*khz, r.pol);
                    if r.symbol_rate > 0 {
                        title = format!("{title}  {}", r.symbol_rate);
                    }
                    title = format!(
                        "{title}  {}",
                        progress::system_label(r.system, &r.modulation)
                    );
                    let lock = if r.no_signal { "" } else { "locked, " };
                    PanelRow {
                        title,
                        detail: format!("{lock}{label}, {} s", (r.took_ms + 500) / 1000),
                        value: String::new(),
                        dim: r.no_signal,
                        meter: if r.no_signal { None } else { quality_of(label) },
                        bad: false,
                        mark: None,
                    }
                }
                None => PanelRow {
                    title: format!("{} MHz", khz / 1000),
                    detail: label.clone(),
                    value: String::new(),
                    dim: label == "no signal",
                    meter: quality_of(label),
                    bad: false,
                    mark: None,
                },
            },
        )
        .collect()
}

struct Geo {
    current: Rect,
    left: Rect,
    right: Rect,
    detail_y: f32,
    footer_y: f32,
}

fn geometry(lay: &Layout, detail: bool, top: f32) -> Geo {
    let x = lay.col_x();
    let w = lay.col_w();
    let current = Rect::new(x, top, w, CURRENT_H);
    let body_top = top + CURRENT_H + 20.0;
    let reserve = if detail { 170.0 } else { 120.0 };
    let bh = (lay.h - reserve - body_top).max(200.0);
    let gap = 24.0;
    let (left, right) = if lay.stacked() {
        let lh = (bh - gap) * 0.42;
        (
            Rect::new(x, body_top, w, lh),
            Rect::new(x, body_top + lh + gap, w, bh - lh - gap),
        )
    } else {
        let lw = (w - gap) * 0.46;
        (
            Rect::new(x, body_top, lw, bh),
            Rect::new(x + lw + gap, body_top, w - lw - gap, bh),
        )
    };
    Geo {
        current,
        left,
        right,
        detail_y: lay.h - 140.0,
        footer_y: lay.h - 90.0,
    }
}

fn visible_rows(rect: Rect, pitch: f32) -> usize {
    (((rect.h - LIST_HEAD - 12.0) / pitch).floor() as usize).max(1)
}

fn lock_chip(lock: Lock) -> (&'static str, Hue) {
    match lock {
        Lock::Locked => ("locked", Hue::Locked),
        Lock::Searching => ("searching", Hue::Warning),
        Lock::NoSignal => ("no signal", Hue::NoSignal),
    }
}

impl ScanScreen {
    pub fn new(job: ScanJob) -> ScanScreen {
        let hint = connector::resume_hint(&job.id, &job.plan);
        let running = connector::control();
        let id = job.id.clone();
        let plan = job.plan.clone();
        let (ctl, job) = if running.running() {
            (Some(running), None)
        } else {
            (None, Some(job))
        };
        let mut s = ScanScreen {
            id,
            plan,
            started: ctl.is_some(),
            job,
            ctl,
            view: ScanView::default(),
            hint,
            tr: ListState::default(),
            sv: ListState::default(),
            side: Side::Transponders,
            detail: None,
            since_refresh: 0.0,
            hits: crate::ui::hits(),
            head: crate::page_head::PageHead::new(),
        };
        s.refresh();
        s
    }

    pub fn showing(view: ScanView, id: &str, plan: &str) -> ScanScreen {
        ScanScreen {
            id: id.to_string(),
            plan: plan.to_string(),
            started: view.phase != Phase::Idle,
            job: None,
            ctl: None,
            view,
            hint: None,
            tr: ListState::default(),
            sv: ListState::default(),
            side: Side::Transponders,
            detail: None,
            since_refresh: 0.0,
            hits: crate::ui::hits(),
            head: crate::page_head::PageHead::new(),
        }
    }

    fn refresh(&mut self) {
        if let Some(c) = &self.ctl {
            self.view = c.view();
        }
    }

    fn start(&mut self, fresh: bool) {
        if let Some(j) = self.job.take() {
            let ctl = connector::start_scan(j.id, j.backend, j.plan, j.table, j.timing, fresh)
                .unwrap_or_else(|running| running);
            self.ctl = Some(ctl);
            self.started = true;
            self.refresh();
        }
    }

    pub fn running(&self) -> bool {
        self.view.running
    }

    pub fn phase(&self) -> Phase {
        self.view.phase
    }

    pub fn headline(&self) -> String {
        if let Some(e) = &self.view.error {
            return e.clone();
        }
        if !self.started {
            return "Press Select to scan for channels".into();
        }
        let found = self.view.found.max(self.view.board.found.len() as u32);
        let total = self.view.total.max(1);
        match self.view.phase {
            Phase::Idle | Phase::Starting => {
                "Getting the tuner and the transponder list ready. Back stops the scan".into()
            }
            Phase::Waiting => "Waiting for the tuner to be free. Back stops the scan".into(),
            Phase::Stopping => format!(
                "Stopping after this transponder, {} so far",
                tv_core::count::counted(found, "service")
            ),
            Phase::Tuning | Phase::Between => format!(
                "Transponder {} of {total}, {} found. Back stops the scan",
                (self.view.done + 1).min(total),
                tv_core::count::counted(found, "service"),
            ),
            Phase::Finished => format!(
                "Scan finished: {} of {}, {}",
                self.view.done,
                tv_core::count::counted(self.view.total, "transponder"),
                tv_core::count::counted(found, "service")
            ),
            Phase::Stopped | Phase::Failed => format!(
                "Scan stopped: {} of {}, {}",
                self.view.done,
                tv_core::count::counted(self.view.total, "transponder"),
                tv_core::count::counted(found, "service")
            ),
        }
    }

    fn services_newest_first(&self) -> impl Iterator<Item = &FoundService> {
        self.view.board.found.iter().rev()
    }

    fn selected_service(&self) -> Option<&FoundService> {
        let s = self.sv.sel?;
        self.view.board.found.get(s)
    }

    fn detail_text(&self) -> Option<String> {
        let key = self.detail.as_ref()?;
        let f = self.view.board.found.iter().find(|f| &f.key == key)?;
        let pids: Vec<String> = f.pids.iter().map(|p| p.to_string()).collect();
        Some(format!(
            "{}  {} MHz, service id {}, pids {}",
            f.name,
            f.freq_khz / 1000,
            f.service_id,
            pids.join(" ")
        ))
    }

    fn footer_text(&self) -> String {
        let v = &self.view;
        let t = v.board.totals(v.now_ms, v.total as usize, v.done as usize);
        let mut s = format!(
            "{} of {}, {} TV, {} radio, {} encrypted, elapsed {}",
            v.done,
            tv_core::count::counted(v.total, "transponder"),
            t.tv,
            t.radio,
            t.encrypted,
            progress::clock(t.elapsed_ms)
        );
        if let (true, Some(eta)) = (v.running, t.eta_ms) {
            s.push_str(&format!(", about {} left", progress::clock(eta)));
        }
        s
    }
}

impl Panel for ScanScreen {
    fn back(&mut self) -> PanelOutcome {
        self.refresh();
        if self.view.running {
            if let Some(c) = &self.ctl {
                c.stop();
            }
            self.refresh();
            PanelOutcome::None
        } else {
            PanelOutcome::Close
        }
    }

    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        match key {
            Key::Select => {
                if !self.started {
                    self.start(false);
                } else if self.side == Side::Services {
                    if self.sv.sel.is_none() {
                        self.sv.step(true, self.view.board.found.len());
                    }
                    let key = self.selected_service().map(|f| f.key.clone());
                    self.detail = if self.detail == key { None } else { key };
                } else if !self.view.running {
                    return PanelOutcome::Close;
                }
                PanelOutcome::None
            }
            Key::Up | Key::Down => {
                let up = key == Key::Up;
                match self.side {
                    Side::Transponders => self.tr.step(up, self.view.lines.len()),
                    Side::Services => self.sv.step(up, self.view.board.found.len()),
                }
                PanelOutcome::None
            }
            Key::Left => {
                self.side = Side::Transponders;
                PanelOutcome::None
            }
            Key::Right => {
                self.side = Side::Services;
                PanelOutcome::None
            }
            _ => PanelOutcome::None,
        }
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        let Some(c) = &self.ctl else {
            return;
        };
        self.since_refresh += dt;
        if c.rev.load(std::sync::atomic::Ordering::SeqCst) != self.view.rev
            || self.since_refresh >= 1.0
        {
            self.refresh();
            self.since_refresh = 0.0;
        }
    }

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        show_backdrop(p, env);
        let lay = env.layout;
        let sub = if !self.started {
            self.hint
                .clone()
                .unwrap_or_else(|| "Tunes through the network and lists what it finds".into())
        } else {
            self.headline()
        };
        let dy = lay.vshift();
        let x = lay.col_x();
        let w = lay.col_w();
        self.hits.begin();
        let note = self.view.error_detail.clone().filter(|_| self.started);
        let head_bottom = self.head.paint(
            p,
            Rect::new(x, 130.0 + dy, w, 0.0),
            "Scan for channels",
            &sub,
            &crate::page_head::Status {
                lines: &[],
                note: note.as_deref(),
            },
        );
        let detail = self.detail_text();
        let geo = geometry(&lay, detail.is_some(), head_bottom);
        self.show_current(st, p, geo.current);
        self.show_transponders(st, p, geo.left);
        self.show_services(st, p, geo.right);
        let sk = crate::ui::skin();
        let line = |size, alpha| glass_bench_ui::ThemedText {
            size,
            weight: 500,
            alpha,
            width: w,
            lines: 1,
            align: glass_bench_render::TextAlign::Left,
        };
        if let Some(d) = &detail {
            glass_bench_ui::themed_text(p, &sk, (x, geo.detail_y), d, line(24.0, 0.85));
        }
        if self.started {
            glass_bench_ui::themed_text(
                p,
                &sk,
                (x, geo.footer_y),
                &self.footer_text(),
                line(26.0, 0.8),
            );
        }
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if row >= SERVICE_ROW_BASE {
            self.side = Side::Services;
            self.sv.point_at(row - SERVICE_ROW_BASE);
        } else {
            self.side = Side::Transponders;
            let len = self.view.lines.len();
            self.tr.point_at(len.saturating_sub(1).saturating_sub(row));
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        rows_of(&self.view)
    }

    fn selected(&self) -> usize {
        if self.side == Side::Services {
            return SERVICE_ROW_BASE + self.sv.sel.unwrap_or(0);
        }
        let len = self.view.lines.len();
        match self.tr.sel {
            Some(age) => len.saturating_sub(1).saturating_sub(age),
            None => 0,
        }
    }
}

impl ScanScreen {
    pub fn plan(&self) -> &str {
        &self.plan
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn focused_side_is_services(&self) -> bool {
        self.side == Side::Services
    }

    pub fn detail_line(&self) -> Option<String> {
        self.detail_text()
    }

    pub fn error_detail(&self) -> Option<&str> {
        self.view.error_detail.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_appended_under_the_pointer_does_not_move_the_list() {
        let mut s = ListState::default();
        assert_eq!(s.top(5, 20), 19);
        s.point_at(17);
        assert_eq!(s.top(5, 21), 19);
        s.step(false, 21);
        assert_eq!(s.top(5, 21), 17);
    }

    #[test]
    fn the_window_holds_the_focused_row_on_the_anchor_line() {
        let s = ListState::default();
        assert_eq!(window_top(&s.scroller, None, 5, 0), 0);
        assert_eq!(window_top(&s.scroller, None, 5, 3), 2);
        assert_eq!(window_top(&s.scroller, None, 5, 20), 19);
        assert_eq!(window_top(&s.scroller, Some(17), 5, 20), 18);
        assert_eq!(
            window_top(&s.scroller, Some(17), 5, 25),
            18,
            "appends keep the focused row where it is"
        );
        assert_eq!(window_top(&s.scroller, Some(10), 5, 25), 11);
        assert_eq!(window_top(&s.scroller, Some(0), 5, 25), 4);
    }
}
