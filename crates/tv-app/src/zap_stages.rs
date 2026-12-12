use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZapStages {
    pub started: Option<Instant>,
    pub resolved: Option<Instant>,
    pub opened: Option<Instant>,
    pub first_frame: Option<Instant>,
    pub restarts: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StageRow {
    pub name: &'static str,
    pub ms: u32,
}

fn ms_between(a: Instant, b: Instant) -> u32 {
    b.saturating_duration_since(a).as_millis().min(60_000) as u32
}

impl ZapStages {
    pub fn begin(at: Instant) -> ZapStages {
        ZapStages {
            started: Some(at),
            ..ZapStages::default()
        }
    }

    pub fn note_resolved(&mut self, at: Instant) {
        self.resolved.get_or_insert(at);
    }

    pub fn note_opened(&mut self, at: Instant) {
        self.opened.get_or_insert(at);
    }

    pub fn note_first_frame(&mut self, at: Instant) {
        self.first_frame.get_or_insert(at);
    }

    pub fn note_restart(&mut self) {
        self.restarts += 1;
    }

    pub fn rows(&self) -> Vec<StageRow> {
        let mut rows = Vec::new();
        let mut last = match self.started {
            Some(t) => t,
            None => return rows,
        };
        let steps = [
            ("Tune and stream lookup", self.resolved),
            ("Decoder open", self.opened),
            ("First picture", self.first_frame),
        ];
        for (name, at) in steps {
            let Some(at) = at else { break };
            rows.push(StageRow {
                name,
                ms: ms_between(last, at),
            });
            last = at;
        }
        rows
    }

    pub fn total(&self) -> Option<Duration> {
        Some(self.first_frame?.saturating_duration_since(self.started?))
    }

    pub fn log_line(&self) -> String {
        let mut parts: Vec<String> = self
            .rows()
            .iter()
            .map(|r| format!("{} {} ms", r.name.to_lowercase(), r.ms))
            .collect();
        if self.restarts > 0 {
            parts.push(format!("{} decoder restarts", self.restarts));
        }
        format!(
            "zap stages: {} (total {} ms)",
            parts.join(", "),
            self.total().map(|d| d.as_millis()).unwrap_or(0)
        )
    }

    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = self
            .rows()
            .iter()
            .map(|r| format!("{} {} ms", r.name.to_lowercase(), r.ms))
            .collect();
        if self.restarts > 0 {
            parts.push(format!("decoder restarted {} times", self.restarts));
        }
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stage_is_the_gap_to_the_one_before() {
        let t0 = Instant::now();
        let mut z = ZapStages::begin(t0);
        z.note_resolved(t0 + Duration::from_millis(400));
        z.note_opened(t0 + Duration::from_millis(1900));
        z.note_first_frame(t0 + Duration::from_millis(2860));
        let ms: Vec<u32> = z.rows().iter().map(|r| r.ms).collect();
        assert_eq!(ms, vec![400, 1500, 960]);
        assert_eq!(z.total(), Some(Duration::from_millis(2860)));
        assert!(z.log_line().contains("decoder open 1500 ms"), "{}", z.log_line());
    }

    #[test]
    fn a_stage_not_reached_yet_is_left_out() {
        let t0 = Instant::now();
        let mut z = ZapStages::begin(t0);
        z.note_resolved(t0 + Duration::from_millis(300));
        assert_eq!(z.rows().len(), 1);
        assert_eq!(z.total(), None);
    }

    #[test]
    fn restarts_show_in_the_summary() {
        let t0 = Instant::now();
        let mut z = ZapStages::begin(t0);
        z.note_resolved(t0);
        z.note_restart();
        assert!(z.summary().contains("restarted 1 times"));
    }
}
