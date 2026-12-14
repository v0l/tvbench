use super::*;

fn phase_head(v: &ScanView, started: bool) -> (String, String) {
    let tune = |c: &progress::Current| progress::tune_label(c.freq_khz, c.pol);
    let next = || {
        v.board
            .next
            .map(|(f, p)| format!("Next {}", progress::tune_label(f, p)))
    };
    match v.phase {
        Phase::Idle if started => ("Not tuning".into(), String::new()),
        Phase::Idle => ("Ready to tune".into(), String::new()),
        Phase::Starting => (
            "Starting".into(),
            "Getting the tuner and the transponder list ready".into(),
        ),
        Phase::Waiting => (
            "Waiting for the tuner".into(),
            "A channel is starting on this tuner, the scan carries on after it".into(),
        ),
        Phase::Tuning => (String::new(), String::new()),
        Phase::Between => (
            v.board
                .current
                .as_ref()
                .map(|c| format!("Finished {}", tune(c)))
                .unwrap_or_else(|| "Saving the channel list".into()),
            next().unwrap_or_else(|| "Saving the channel list".into()),
        ),
        Phase::Stopping => (
            "Stopping".into(),
            v.board
                .current
                .as_ref()
                .map(|c| format!("Saving what {} found so far", tune(c)))
                .unwrap_or_else(|| "Saving what was found so far".into()),
        ),
        Phase::Finished => (
            "Finished".into(),
            format!("All {} transponders tuned", v.done),
        ),
        Phase::Stopped => (
            "Stopped".into(),
            "Select or Back closes, scan again to carry on".into(),
        ),
        Phase::Failed => ("Scan failed".into(), v.error.clone().unwrap_or_default()),
    }
}

impl ScanScreen {
    pub(super) fn paint_current(&self, st: &mut Stage, p: &mut Painter, rect: Rect) {
        let _ = st;
        ui::glass(p, rect, 40.0, 0.25);
        let v = &self.view;
        let chip_w = 210.0;
        let line_w = rect.w - 36.0 - chip_w - 48.0;
        let cur = v
            .board
            .current
            .as_ref()
            .filter(|_| v.phase == Phase::Tuning);
        let Some(cur) = cur else {
            let (head, sub) = phase_head(v, self.started);
            p.text(
                rect.x + 36.0,
                rect.y + 18.0,
                &head,
                TextStyle::new(34.0, 700, txt(0.85))
                    .width(rect.w - 72.0)
                    .lines(1),
            );
            if !sub.is_empty() {
                p.text(
                    rect.x + 36.0,
                    rect.y + 88.0,
                    &sub,
                    TextStyle::new(26.0, 500, txt(0.65))
                        .width(rect.w - 72.0)
                        .lines(1),
                );
            }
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
        let (word, hue) = lock_chip(v.board.lock(v.now_ms));
        let chip = Rect::new(rect.right() - 24.0 - chip_w, rect.y + 16.0, chip_w, 48.0);
        p.fill(chip, 24.0, hue.color());
        p.text(
            chip.x,
            chip.y + (chip.h - 26.0 * 1.25) * 0.5,
            word,
            TextStyle::new(26.0, 700, ink())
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
        let narrow = rect.w < 820.0;
        let (on_x, on_y) = if narrow {
            (rect.x + 36.0, rect.y + 116.0)
        } else {
            (rect.x + 630.0, y2)
        };
        p.text(
            on_x,
            on_y,
            &format!("On this transponder {on} s"),
            TextStyle::new(24.0, 400, txt(0.6))
                .width((rect.right() - on_x - 36.0).max(100.0))
                .lines(1),
        );
    }

    pub(super) fn paint_transponders(&mut self, p: &mut Painter, rect: Rect) {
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
        let top = window_top(&self.tr.scroller, self.tr.sel, visible, len);
        p.push_clip(rect);
        for k in 0..visible.min(len) {
            let age = top - k;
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
                (ink(), ink().alpha(0.7))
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

    pub(super) fn paint_services(&mut self, p: &mut Painter, rect: Rect) {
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
        let top = window_top(&self.sv.scroller, self.sv.sel, visible, len);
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
                (ink(), ink().alpha(0.7))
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
                if on { ink() } else { paper(0.85) },
            );
            if f.hd {
                tag(
                    p,
                    Rect::new(rr.right() - 36.0 - 64.0, y + 9.0, 52.0, 34.0),
                    "HD",
                    if on { ink() } else { crate::theme::Hue::HdBadge.color() },
                );
            }
            if f.encrypted {
                paint_lock_icon(
                    p,
                    rr.right() - 26.0,
                    y + SV_H * 0.5,
                    if on { ink() } else { crate::theme::Hue::Warning.color() },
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
