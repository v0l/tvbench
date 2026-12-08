use std::path::Path;

use super::{record, summary};

#[derive(Clone, Debug, PartialEq)]
pub struct LastRun {
    pub headline: String,
    pub path: String,
}

impl LastRun {
    pub fn load() -> Option<LastRun> {
        LastRun::load_from(&record::default_dir())
    }

    pub fn load_from(dir: &Path) -> Option<LastRun> {
        let path = record::last_run(dir)?;
        let run = super::model::load(&path).ok()?.0;
        let s = run.summary?;
        let mut headline = format!("{}: {}", run.meta.scenario, summary::headline(&s.overall));
        if !run.complete {
            headline.push_str(" (unfinished)");
        }
        Some(LastRun {
            headline,
            path: path.display().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::model::{FrameRec, Meta};
    use crate::bench::record::Recorder;

    #[test]
    fn the_headline_and_path_of_the_newest_run_are_found() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(LastRun::load_from(dir.path()), None);
        let mut r = Recorder::new(
            dir.path(),
            Meta {
                scenario: "menus".into(),
                interval_ms: 8.33,
                ..Meta::default()
            },
            42,
        )
        .unwrap();
        r.begin_step("a", 0.0);
        for i in 0..20 {
            r.frame(FrameRec {
                t: i as f64 * 0.01,
                total_ms: 4.0,
                ..FrameRec::default()
            });
        }
        r.finish().unwrap();
        let last = LastRun::load_from(dir.path()).unwrap();
        assert!(last.headline.starts_with("menus: "), "{}", last.headline);
        assert!(last.path.ends_with("bench-42.json"));
    }
}
