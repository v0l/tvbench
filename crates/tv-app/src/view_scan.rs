use std::sync::Arc;

use glass_bench_render::{Painter, TextAlign, TextStyle};
use tv_core::focus::Key;
use tv_core::geom::{Color, Rect};
use tv_providers::tuner::TunerBackend;
use tv_providers::tuner::book::Kind;
use tv_providers::tuner::connector::{self, ScanView};
use tv_providers::tuner::progress::{self, FoundService, Lock};
use tv_providers::tuner::scan::Collect;

use crate::app::Env;
use crate::layout::Layout;
use crate::panel::{Panel, PanelOutcome, PanelRow, meter, paint_backdrop};
use crate::pointer::Hits;
use crate::stage::Stage;
use crate::ui::{self, INK, paper, txt};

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

pub fn keep_in_view(top: usize, sel: Option<usize>, visible: usize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let newest = len - 1;
    let visible = visible.max(1);
    let Some(s) = sel.map(|s| s.min(newest)) else {
        return newest;
    };
    let mut top = top.min(newest);
    if s > top {
        top = s;
    } else if s + visible <= top {
        top = s + visible - 1;
    }
    top.max((visible - 1).min(newest))
}

#[derive(Clone, Copy, Debug, Default)]
struct ListState {
    sel: Option<usize>,
    top: usize,
}

impl ListState {
    fn step(&mut self, up: bool, len: usize) {
        if len == 0 {
            return;
        }
        let newest = len - 1;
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
        .map(|(i, (khz, label))| match i.checked_sub(first).and_then(|k| board.get(k)) {
            Some(r) => {
                let mut title = progress::tune_label(*khz, r.pol);
                if r.symbol_rate > 0 {
                    title = format!("{title}  {}", r.symbol_rate);
                }
                title = format!("{title}  {}", progress::system_label(r.system, &r.modulation));
                let lock = if r.no_signal { "" } else { "locked, " };
                PanelRow {
                    title,
                    detail: format!("{lock}{label}, {} s", (r.took_ms + 500) / 1000),
                    value: String::new(),
                    dim: r.no_signal,
                    meter: if r.no_signal { None } else { quality_of(label) },
                    bad: false,
                }
            }
            None => PanelRow {
                title: format!("{} MHz", khz / 1000),
                detail: label.clone(),
                value: String::new(),
                dim: label == "no signal",
                meter: quality_of(label),
                bad: false,
            },
        })
        .collect()
}

struct Geo {
    current: Rect,
    left: Rect,
    right: Rect,
    detail_y: f32,
    footer_y: f32,
}

fn geometry(lay: &Layout, detail: bool) -> Geo {
    let dy = lay.vshift();
    let x = lay.col_x();
    let w = lay.col_w();
    let top = 262.0 + dy;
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

fn lock_chip(lock: Lock) -> (&'static str, u32) {
    match lock {
        Lock::Locked => ("locked", 0x3fae6a),
        Lock::Searching => ("searching", 0xd9a441),
        Lock::NoSignal => ("no signal", 0xd0584a),
    }
}

fn paint_lock_icon(p: &mut Painter, cx: f32, cy: f32, color: Color) {
    p.fill(Rect::new(cx - 8.0, cy - 2.0, 16.0, 12.0), 2.0, color);
    p.fill(Rect::new(cx - 5.0, cy - 10.0, 3.0, 9.0), 1.0, color);
    p.fill(Rect::new(cx + 2.0, cy - 10.0, 3.0, 9.0), 1.0, color);
    p.fill(Rect::new(cx - 5.0, cy - 10.0, 10.0, 3.0), 1.0, color);
}

fn tag(p: &mut Painter, rect: Rect, text: &str, color: Color) {
    p.fill(rect, 8.0, color.alpha(0.22));
    p.text(
        rect.x,
        rect.y + (rect.h - 20.0 * 1.25) * 0.5,
        text,
        TextStyle::new(20.0, 700, color)
            .width(rect.w)
            .align(TextAlign::Center)
            .lines(1),
    );
}

impl ScanScreen {
    pub fn new(job: ScanJob) -> ScanScreen {
        let hint = connector::resume_hint(&job.id, &job.plan);
        ScanScreen {
            id: job.id.clone(),
            plan: job.plan.clone(),
            job: Some(job),
            view: ScanView::default(),
            hint,
            tr: ListState::default(),
            sv: ListState::default(),
            side: Side::Transponders,
            detail: None,
            since_refresh: 0.0,
            started: false,
            hits: Hits::default(),
        }
    }

    fn start(&mut self, fresh: bool) {
        if let Some(j) = self.job.take() {
            connector::start_scan(j.id, j.backend, j.plan, j.table, j.timing, fresh);
            self.started = true;
            self.view = connector::scan_view();
        }
    }

    pub fn running(&self) -> bool {
        self.view.running
    }

    pub fn headline(&self) -> String {
        if let Some(e) = &self.view.error {
            return e.clone();
        }
        if !self.started {
            return "Press Select to scan for channels".into();
        }
        if self.view.running {
            format!(
                "Transponder {} of {}, {} services found. Back stops the scan",
                (self.view.done + 1).min(self.view.total.max(1)),
                self.view.total.max(1),
                self.view.found.max(self.view.board.found.len() as u32)
            )
        } else {
            format!(
                "Scan stopped or finished: {} of {} transponders, {} services",
                self.view.done,
                self.view.total,
                self.view.found.max(self.view.board.found.len() as u32)
            )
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
            "{} of {} transponders, {} TV, {} radio, {} encrypted, elapsed {}",
            v.done,
            v.total,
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

    fn paint_current(&self, st: &mut Stage, p: &mut Painter, rect: Rect) {
        let _ = st;
        ui::glass(p, rect, 40.0, 0.25);
        let v = &self.view;
        let chip_w = 210.0;
        let line_w = rect.w - 36.0 - chip_w - 48.0;
        let Some(cur) = v.board.current.as_ref().filter(|_| v.running) else {
            p.text(
                rect.x + 36.0,
                rect.y + 18.0,
                if self.started {
                    "Not tuning"
                } else {
                    "Ready to tune"
                },
                TextStyle::new(34.0, 700, txt(0.8)).width(line_w).lines(1),
            );
            return;
        };
        let mut head = format!(
            "Tuning {}",
            progress::tune_label(cur.freq_khz, cur.pol)
        );
        if cur.symbol_rate > 0 {
            head.push_str(&format!(", {}", cur.symbol_rate));
        }
        head.push_str(&format!(
            ", {}",
            progress::system_label(cur.system, &cur.modulation)
        ));
        p.text(
            rect.x + 36.0,
            rect.y + 18.0,
            &head,
            TextStyle::new(34.0, 700, txt(1.0)).width(line_w).lines(1),
        );
        let (word, rgb) = lock_chip(v.board.lock(v.now_ms));
        let chip = Rect::new(rect.right() - 24.0 - chip_w, rect.y + 16.0, chip_w, 48.0);
        p.fill(chip, 24.0, Color::hex(rgb));
        p.text(
            chip.x,
            chip.y + (chip.h - 26.0 * 1.25) * 0.5,
            word,
            TextStyle::new(26.0, 700, INK)
                .width(chip.w)
                .align(TextAlign::Center)
                .lines(1),
        );
        let (strength, quality) = cur
            .reading
            .map(|r| (r.strength, r.quality))
            .unwrap_or((0, 0));
        let y2 = rect.y + 88.0;
        meter(p, rect.x + 36.0, y2 - 2.0, strength, paper(0.9));
        let level = match cur.reading {
            Some(_) => format!("Signal {strength}%"),
            None => "Signal waiting".to_string(),
        };
        p.text(
            rect.x + 110.0,
            y2,
            &level,
            TextStyle::new(28.0, 500, txt(0.85)).width(230.0).lines(1),
        );
        let snr = match cur.reading {
            Some(_) => format!("Quality {quality}%"),
            None => "Quality waiting".to_string(),
        };
        p.text(
            rect.x + 350.0,
            y2,
            &snr,
            TextStyle::new(28.0, 500, txt(0.85)).width(260.0).lines(1),
        );
        let on = v.now_ms.saturating_sub(cur.started_ms) / 1000;
        p.text(
            rect.x + 630.0,
            y2,
            &format!("On this transponder {on} s"),
            TextStyle::new(24.0, 400, txt(0.6))
                .width((rect.w - 630.0 - 36.0).max(100.0))
                .lines(1),
        );
    }

    fn paint_transponders(&mut self, p: &mut Painter, rect: Rect) {
        ui::glass(p, rect, 40.0, 0.25);
        let rows = rows_of(&self.view);
        let focused = self.side == Side::Transponders;
        p.text(
            rect.x + 28.0,
            rect.y + 12.0,
            &format!("Transponders ({})", rows.len()),
            TextStyle::new(26.0, 700, txt(0.8))
                .width(rect.w - 56.0)
                .lines(1),
        );
        let visible = visible_rows(rect, TR_PITCH);
        let len = rows.len();
        self.tr.top = keep_in_view(self.tr.top, self.tr.sel, visible, len);
        p.push_clip(rect);
        for k in 0..visible.min(len) {
            let age = self.tr.top - k;
            let row = &rows[len - 1 - age];
            let y = rect.y + LIST_HEAD + k as f32 * TR_PITCH;
            let rr = Rect::new(rect.x + 12.0, y, rect.w - 24.0, TR_H);
            self.hits.item(rr, Some(rect), len - 1 - age, 0);
            let sel = self.tr.sel == Some(age);
            if sel {
                p.fill(
                    rr,
                    36.0,
                    if focused { paper(0.96) } else { paper(0.14) },
                );
            }
            let hot = sel && focused;
            let (c, sub) = if hot {
                (INK, INK.alpha(0.7))
            } else if row.dim {
                (txt(0.45), txt(0.35))
            } else {
                (txt(0.92), txt(0.6))
            };
            let meter_w = if row.meter.is_some() { 80.0 } else { 0.0 };
            let tw = rr.w - 56.0 - meter_w;
            p.text(
                rr.x + 28.0,
                y + 3.0,
                &row.title,
                TextStyle::new(28.0, 700, c).width(tw).lines(1),
            );
            p.text(
                rr.x + 28.0,
                y + 43.0,
                &row.detail,
                TextStyle::new(22.0, 400, sub).width(tw).lines(1),
            );
            if let Some(m) = row.meter {
                meter(p, rr.right() - 28.0 - 56.0, y + 12.0, m, c);
            }
        }
        p.pop_clip();
        if len == 0 {
            p.text(
                rect.x + 28.0,
                rect.y + LIST_HEAD + 12.0,
                "Transponders appear as they finish",
                TextStyle::new(24.0, 400, txt(0.5))
                    .width(rect.w - 56.0)
                    .lines(1),
            );
        }
    }

    fn paint_services(&mut self, p: &mut Painter, rect: Rect) {
        ui::glass(p, rect, 40.0, 0.25);
        let focused = self.side == Side::Services;
        let len = self.view.board.found.len();
        p.text(
            rect.x + 28.0,
            rect.y + 12.0,
            &format!("Services found ({len})"),
            TextStyle::new(26.0, 700, txt(0.8))
                .width(rect.w - 56.0)
                .lines(1),
        );
        let visible = visible_rows(rect, SV_PITCH);
        self.sv.top = keep_in_view(self.sv.top, self.sv.sel, visible, len);
        let top = self.sv.top;
        let sel = self.sv.sel;
        let shown: Vec<(usize, FoundService)> = self
            .services_newest_first()
            .skip(len.saturating_sub(1).saturating_sub(top))
            .take(visible)
            .map(|f| (f.number as usize - 1, f.clone()))
            .collect();
        p.push_clip(rect);
        for (k, (age, f)) in shown.iter().enumerate() {
            let y = rect.y + LIST_HEAD + k as f32 * SV_PITCH;
            let rr = Rect::new(rect.x + 12.0, y, rect.w - 24.0, SV_H);
            self.hits.item(rr, Some(rect), SERVICE_ROW_BASE + age, 1);
            let hot = sel == Some(*age);
            if hot {
                p.fill(rr, 26.0, if focused { paper(0.96) } else { paper(0.14) });
            }
            let on = hot && focused;
            let (c, sub) = if on {
                (INK, INK.alpha(0.7))
            } else {
                (txt(0.92), txt(0.55))
            };
            let ty = y + (SV_H - 28.0 * 1.25) * 0.5;
            p.text(
                rr.x + 12.0,
                y + (SV_H - 24.0 * 1.25) * 0.5,
                &f.number.to_string(),
                TextStyle::new(24.0, 500, sub)
                    .width(60.0)
                    .align(TextAlign::Right)
                    .lines(1),
            );
            let slots = 36.0 + 64.0 + 96.0 + 24.0;
            let name_x = rr.x + 88.0;
            p.text(
                name_x,
                ty,
                &f.name,
                TextStyle::new(28.0, 600, c)
                    .width((rr.right() - slots - name_x).max(40.0))
                    .lines(1),
            );
            let kind = Rect::new(rr.right() - 36.0 - 64.0 - 96.0 - 12.0, y + 9.0, 84.0, 34.0);
            tag(
                p,
                kind,
                if f.kind == Kind::Tv { "TV" } else { "Radio" },
                if on { INK } else { paper(0.85) },
            );
            if f.hd {
                tag(
                    p,
                    Rect::new(rr.right() - 36.0 - 64.0, y + 9.0, 52.0, 34.0),
                    "HD",
                    if on { INK } else { Color::hex(0x6fb4e8) },
                );
            }
            if f.encrypted {
                paint_lock_icon(
                    p,
                    rr.right() - 26.0,
                    y + SV_H * 0.5,
                    if on { INK } else { Color::hex(0xd9a441) },
                );
            }
        }
        p.pop_clip();
        if len == 0 {
            p.text(
                rect.x + 28.0,
                rect.y + LIST_HEAD + 12.0,
                "Channels appear as they are found",
                TextStyle::new(24.0, 400, txt(0.5))
                    .width(rect.w - 56.0)
                    .lines(1),
            );
        }
    }
}

impl Panel for ScanScreen {
    fn press(&mut self, key: Key, _env: &Env) -> PanelOutcome {
        match key {
            Key::Back => {
                if self.started {
                    self.view = connector::scan_view();
                }
                if self.view.running {
                    connector::cancel_scan();
                    PanelOutcome::None
                } else {
                    PanelOutcome::Close
                }
            }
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
        }
    }

    fn step(&mut self, dt: f32, _env: &Env) {
        if !self.started {
            return;
        }
        self.since_refresh += dt;
        if connector::scan_rev() != self.view.rev || self.since_refresh >= 1.0 {
            self.view = connector::scan_view();
            self.since_refresh = 0.0;
        }
    }

    fn paint(&mut self, st: &mut Stage, p: &mut Painter, env: &Env) {
        paint_backdrop(p, env);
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
        p.text(
            x,
            130.0 + dy,
            "Scan for channels",
            TextStyle::new(52.0, 700, txt(1.0)).width(w).lines(1),
        );
        p.text(
            x,
            198.0 + dy,
            &sub,
            TextStyle::new(28.0, 400, txt(0.7)).width(w).lines(1),
        );
        if let (true, Some(d)) = (self.started, self.view.error_detail.as_deref()) {
            p.text(
                x,
                232.0 + dy,
                d,
                TextStyle::new(20.0, 400, txt(0.5)).width(w).lines(1),
            );
        }
        let detail = self.detail_text();
        let geo = geometry(&lay, detail.is_some());
        self.paint_current(st, p, geo.current);
        self.paint_transponders(p, geo.left);
        self.paint_services(p, geo.right);
        if let Some(d) = &detail {
            p.text(
                x,
                geo.detail_y,
                d,
                TextStyle::new(24.0, 500, txt(0.85)).width(w).lines(1),
            );
        }
        if self.started {
            p.text(
                x,
                geo.footer_y,
                &self.footer_text(),
                TextStyle::new(26.0, 500, txt(0.8)).width(w).lines(1),
            );
        }
    }

    fn hits(&self) -> &Hits {
        &self.hits
    }

    fn focus_at(&mut self, row: usize) {
        if row >= SERVICE_ROW_BASE {
            self.side = Side::Services;
            self.sv.sel = Some(row - SERVICE_ROW_BASE);
        } else {
            self.side = Side::Transponders;
            let len = self.view.lines.len();
            self.tr.sel = Some(len.saturating_sub(1).saturating_sub(row));
        }
    }

    fn rows(&self) -> Vec<PanelRow> {
        rows_of(&self.view)
    }

    fn selected(&self) -> usize {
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
    fn the_window_keeps_the_focused_row_put_when_rows_are_appended() {
        assert_eq!(keep_in_view(0, None, 5, 0), 0);
        assert_eq!(keep_in_view(0, None, 5, 3), 2);
        assert_eq!(keep_in_view(0, None, 5, 20), 19);
        let top = keep_in_view(19, Some(17), 5, 20);
        assert_eq!(top, 19);
        assert_eq!(keep_in_view(top, Some(17), 5, 25), 19, "appends leave it");
        assert_eq!(keep_in_view(19, Some(10), 5, 20), 14);
        assert_eq!(keep_in_view(14, Some(18), 5, 20), 18);
        assert_eq!(keep_in_view(19, Some(0), 5, 20), 4);
    }
}
