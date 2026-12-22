use std::path::{Path, PathBuf};

use super::model::{self, RunFile};

pub const RATE_PROBLEM_PREFIX: &str = "dropped ";

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub cut: String,
    pub decoder: String,
    pub hardware: bool,
    pub src_fps: f32,
    pub decoded_fps: f32,
    pub dropped_pct: f32,
    pub decoded_frames: u64,
    pub dropped_frames: u64,
    pub problems: Vec<String>,
}

impl Row {
    pub fn passed(&self) -> bool {
        self.problems.is_empty()
    }

    pub fn verdict(&self) -> String {
        if self.passed() {
            "pass".into()
        } else {
            format!("FAIL {}", self.problems.join("; "))
        }
    }
}

pub fn judge(run: &RunFile) -> Row {
    let cut = run
        .meta
        .item
        .as_deref()
        .and_then(|i| Path::new(i).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .or_else(|| run.meta.item.clone())
        .unwrap_or_else(|| "unknown".into());
    let mut row = Row {
        cut,
        decoder: "unknown".into(),
        hardware: false,
        src_fps: 0.0,
        decoded_fps: 0.0,
        dropped_pct: 0.0,
        decoded_frames: 0,
        dropped_frames: 0,
        problems: Vec::new(),
    };
    if let Some(e) = &run.meta.player_error {
        row.problems.push(format!("player_error {e}"));
    }
    if let Some(s) = &run.meta.player_stalled {
        row.problems
            .push(format!("player_stalled after {:.0} s", s.waited_secs));
    }
    let overall = run.summary.as_ref().map(|s| &s.overall);
    if let Some(o) = overall {
        row.decoder = o.decoder.clone().unwrap_or_else(|| "unknown".into());
        row.hardware = o.hardware.unwrap_or(false);
        row.src_fps = o.src_fps.unwrap_or(0.0);
        row.decoded_fps = o.decoded_fps.unwrap_or(0.0);
        row.dropped_pct = o.dropped_pct.unwrap_or(0.0);
        row.decoded_frames = o.decoded_frames.unwrap_or(0);
        row.dropped_frames = o.dropped_frames.unwrap_or(0);
    }
    if !run.complete && row.problems.is_empty() {
        row.problems.push("the run did not finish".into());
    }
    if row.problems.is_empty() {
        if row.decoded_fps <= 0.0 {
            row.problems.push("no frame decoded".into());
        }
        if row.decoder == "unknown" {
            row.problems.push("decoder not recorded".into());
        }
        if row.dropped_frames > 0 {
            row.problems.push(format!(
                "dropped {} frames of {} seen, decoded {:.1} fps against a source of {:.1}",
                row.dropped_frames,
                row.decoded_frames + row.dropped_frames,
                row.decoded_fps,
                row.src_fps
            ));
        }
    }
    row
}

pub fn judge_file(json: &Path) -> Result<Row, String> {
    let (run, _) = model::load(json)?;
    Ok(judge(&run))
}

pub fn table(rows: &[Row]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{:<28} {:<16} {:<8} {:>7} {:>8} {:>8} {:>8} {:>8}  {}\n",
        "cut",
        "decoder",
        "hardware",
        "src fps",
        "dec fps",
        "dropped",
        "decoded",
        "dropped",
        "verdict"
    ));
    for r in rows {
        out.push_str(&format!(
            "{:<28} {:<16} {:<8} {:>7.1} {:>8.1} {:>7.1}% {:>8} {:>8}  {}\n",
            r.cut,
            r.decoder,
            if r.hardware { "yes" } else { "no" },
            r.src_fps,
            r.decoded_fps,
            r.dropped_pct,
            r.decoded_frames,
            r.dropped_frames,
            r.verdict()
        ));
    }
    out
}

pub fn run_dirs(dirs: &[PathBuf]) -> Vec<Result<Row, String>> {
    dirs.iter()
        .map(|d| {
            let json = if d.is_file() {
                Some(d.clone())
            } else {
                super::record::last_run(d)
            };
            match json {
                Some(j) => judge_file(&j),
                None => Err(format!("{}: no bench json", d.display())),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::model::{Meta, PlayerStall};
    use crate::bench::summary::{Stats, Summary};

    fn run(decoder: &str, src: f32, dec: f32, dropped_frames: u64) -> RunFile {
        RunFile {
            meta: Meta {
                item: Some("/x/clip_a.mkv".into()),
                ..Meta::default()
            },
            complete: true,
            summary: Some(Summary {
                overall: Stats {
                    decoder: Some(decoder.into()),
                    hardware: Some(false),
                    src_fps: Some(src),
                    decoded_fps: Some(dec),
                    dropped_frames: Some(dropped_frames),
                    decoded_frames: Some(100),
                    ..Stats::default()
                },
                ..Summary::default()
            }),
            ..RunFile::default()
        }
    }

    #[test]
    fn a_clip_that_dropped_no_frame_passes() {
        let r = judge(&run("avdec_h264", 24.0, 23.8, 0));
        assert!(r.passed(), "{}", r.verdict());
        assert_eq!(r.cut, "clip_a.mkv");
    }

    #[test]
    fn a_clip_that_drops_frames_fails_with_both_rates() {
        let r = judge(&run("v4l2slh265dec", 24.0, 7.8, 67));
        assert!(!r.passed());
        assert!(r.verdict().contains("67 frames of 167"));
        assert!(!r.passed());
        assert!(r.verdict().contains("7.8"));
        assert!(r.verdict().contains("24.0"));
    }

    #[test]
    fn a_player_error_fails_with_its_text() {
        let mut f = run("unknown", 0.0, 0.0, 0);
        f.meta.player_error = Some("not-negotiated".into());
        let r = judge(&f);
        assert!(r.verdict().contains("not-negotiated"));
    }

    #[test]
    fn a_stall_and_a_missing_decoder_fail() {
        let mut f = run("unknown", 0.0, 0.0, 0);
        f.meta.player_stalled = Some(PlayerStall {
            waited_secs: 20.0,
            ..PlayerStall::default()
        });
        assert!(judge(&f).verdict().contains("player_stalled"));
        let g = run("unknown", 24.0, 24.0, 0);
        assert!(judge(&g).verdict().contains("decoder not recorded"));
    }

    #[test]
    fn the_table_has_one_line_per_cut_and_a_header() {
        let rows = vec![judge(&run("avdec_h264", 24.0, 24.0, 0))];
        let t = table(&rows);
        assert_eq!(t.lines().count(), 2);
        assert!(t.contains("pass"));
    }
}
