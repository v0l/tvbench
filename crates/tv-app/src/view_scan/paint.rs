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
            format!(
                "All {} tuned",
                tv_core::count::counted(v.done, "transponder")
            ),
        ),
        Phase::Stopped => (
            "Stopped".into(),
            "Select or Back closes, scan again to carry on".into(),
        ),
        Phase::Failed => ("Scan failed".into(), v.error.clone().unwrap_or_default()),
    }
}

impl ScanScreen {
    pub(super) fn show_current(&self, st: &mut Stage, p: &mut Painter, rect: Rect) {
        let v = &self.view;
        let cur = v
            .board
            .current
            .as_ref()
            .filter(|_| v.phase == Phase::Tuning);
        let Some(cur) = cur else {
            let (head, sub) = phase_head(v, self.started);
            st.scan_cards.current(
                p,
                rect,
                &crate::scan_cards::Current {
                    head: &head,
                    sub: &sub,
                    tuning: None,
                },
            );
            return;
        };
        let mut head = format!("Tuning {}", progress::tune_label(cur.freq_khz, cur.pol));
        if cur.symbol_rate > 0 {
            head.push_str(&format!(", {}", cur.symbol_rate));
        }
        head.push_str(&format!(
            ", {}",
            progress::system_label(cur.system, &cur.modulation)
        ));
        let (word, hue) = lock_chip(v.board.lock(v.now_ms));
        let (strength, quality) = cur
            .reading
            .map(|r| (r.strength, r.quality))
            .unwrap_or((0, 0));
        let signal = match cur.reading {
            Some(_) => format!("Signal {strength}%"),
            None => "Signal waiting".to_string(),
        };
        let snr = match cur.reading {
            Some(_) => format!("Quality {quality}%"),
            None => "Quality waiting".to_string(),
        };
        let on = v.now_ms.saturating_sub(cur.started_ms) / 1000;
        let on = format!("On this transponder {on} s");
        st.scan_cards.current(
            p,
            rect,
            &crate::scan_cards::Current {
                head: &head,
                sub: "",
                tuning: Some(crate::scan_cards::Tuning {
                    chip: crate::scan_cards::Chip {
                        word,
                        fill: hue.color(),
                    },
                    strength,
                    signal: &signal,
                    quality: &snr,
                    on: &on,
                    narrow: rect.w < 820.0,
                }),
            },
        );
    }

    pub(super) fn show_transponders(&mut self, st: &mut Stage, p: &mut Painter, rect: Rect) {
        let all = rows_of(&self.view);
        let len = all.len();
        let visible = visible_rows(rect, TR_PITCH);
        let top = window_top(&self.tr.scroller, self.tr.sel, visible, len);
        let count = visible.min(len);
        let natural: Vec<usize> = (0..count).map(|k| len - 1 - (top - k)).collect();
        let window: Vec<&PanelRow> = natural.iter().map(|&i| &all[i]).collect();
        let selected = self
            .tr
            .sel
            .and_then(|age| natural.iter().position(|&i| i == len - 1 - age));
        let lit = self.side == Side::Transponders;
        let rects = st.scan_cards.transponders(
            p,
            rect,
            &format!("Transponders ({len})"),
            &window,
            &crate::scan_cards::Window {
                first: 0,
                shown: count,
                pitch: TR_PITCH,
                row_h: TR_H,
                selected,
                lit,
            },
            "Transponders appear as they finish",
        );
        for (k, rr) in rects {
            self.hits.item(rr, Some(rect), natural[k], 0);
        }
    }

    pub(super) fn show_services(&mut self, st: &mut Stage, p: &mut Painter, rect: Rect) {
        let len = self.view.board.found.len();
        let visible = visible_rows(rect, SV_PITCH);
        let top = window_top(&self.sv.scroller, self.sv.sel, visible, len);
        let shown: Vec<(usize, FoundService)> = self
            .services_newest_first()
            .skip(len.saturating_sub(1).saturating_sub(top))
            .take(visible)
            .map(|f| (f.number as usize - 1, f.clone()))
            .collect();
        let rows: Vec<crate::scan_cards::ServiceRow> = shown
            .iter()
            .map(|(_, f)| crate::scan_cards::ServiceRow {
                number: f.number,
                name: &f.name,
                radio: f.kind != Kind::Tv,
                hd: f.hd,
                encrypted: f.encrypted,
            })
            .collect();
        let selected = self
            .sv
            .sel
            .and_then(|s| shown.iter().position(|(age, _)| *age == s));
        let lit = self.side == Side::Services;
        let rects = st.scan_cards.services(
            p,
            rect,
            &format!("Services found ({len})"),
            &rows,
            &crate::scan_cards::Window {
                first: 0,
                shown: rows.len(),
                pitch: SV_PITCH,
                row_h: SV_H,
                selected,
                lit,
            },
            "Channels appear as they are found",
        );
        for (k, rr) in rects {
            self.hits
                .item(rr, Some(rect), SERVICE_ROW_BASE + shown[k].0, 1);
        }
    }
}
