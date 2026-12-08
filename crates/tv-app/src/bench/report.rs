use std::path::Path;

use super::model::{FrameRec, RunFile, load};
use super::summary::{Stats, Summary, text};

pub fn spread(frames: &[FrameRec]) -> Option<(f32, f32)> {
    let mut v: Vec<f32> = frames.iter().map(|f| f.total_ms).collect();
    if v.len() < 2 {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let mean = v.iter().sum::<f32>() / v.len() as f32;
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32;
    Some((mean, var.sqrt()))
}

fn delta(before: f64, after: f64) -> String {
    if before == 0.0 {
        return "n/a".into();
    }
    format!("{:+.1}%", (after - before) / before * 100.0)
}

fn row(label: &str, a: f64, b: f64, unit: &str) -> String {
    format!(
        "{label:<22} {a:>10.2} {b:>10.2} {unit:<4} {:>8}\n",
        delta(a, b)
    )
}

fn compare_stats(a: &Stats, b: &Stats, out: &mut String) {
    out.push_str(&format!("{}\n", a.name));
    out.push_str(&row("  fps", a.fps, b.fps, ""));
    out.push_str(&row("  p50", a.p50_ms as f64, b.p50_ms as f64, "ms"));
    out.push_str(&row("  p95", a.p95_ms as f64, b.p95_ms as f64, "ms"));
    out.push_str(&row("  p99", a.p99_ms as f64, b.p99_ms as f64, "ms"));
    out.push_str(&row("  max", a.max_ms as f64, b.max_ms as f64, "ms"));
    out.push_str(&row(
        "  over budget",
        a.over_budget_pct as f64,
        b.over_budget_pct as f64,
        "%",
    ));
    if let (Some(x), Some(y)) = (a.dropped_pct, b.dropped_pct) {
        out.push_str(&row("  dropped", x as f64, y as f64, "%"));
    }
    if let (Some(x), Some(y)) = (a.decoded_fps, b.decoded_fps) {
        out.push_str(&row("  decoded fps", x as f64, y as f64, ""));
    }
}

pub fn compare(a: &(RunFile, Vec<FrameRec>), b: &(RunFile, Vec<FrameRec>)) -> String {
    let mut out = format!(
        "A  scenario {} at {}x{} {:.0} Hz, {}\nB  scenario {} at {}x{} {:.0} Hz, {}\n\n",
        a.0.meta.scenario,
        a.0.meta.width,
        a.0.meta.height,
        a.0.meta.refresh_hz,
        a.0.meta.adapter,
        b.0.meta.scenario,
        b.0.meta.width,
        b.0.meta.height,
        b.0.meta.refresh_hz,
        b.0.meta.adapter
    );
    if a.0.meta.scenario != b.0.meta.scenario {
        out.push_str("warning: the two runs are different scenarios\n\n");
    }
    out.push_str(&format!(
        "{:<22} {:>10} {:>10} {:<4} {:>8}\n",
        "", "A", "B", "", "change"
    ));
    if let (Some(sa), Some(sb)) = (&a.0.summary, &b.0.summary) {
        compare_stats(&sa.overall, &sb.overall, &mut out);
        for step in &sa.steps {
            if let Some(other) = sb.steps.iter().find(|s| s.name == step.name) {
                compare_stats(step, other, &mut out);
            }
        }
    }
    if let (Some((ma, sa)), Some((mb, sb))) = (spread(&a.1), spread(&b.1)) {
        out.push_str(&format!(
            "\nframe time spread (standard deviation): A {sa:.2} ms around {ma:.2}, B {sb:.2} ms around {mb:.2}\n"
        ));
    }
    if let (Some(sa), Some(sb)) = (&a.0.summary, &b.0.summary) {
        out.push_str(&format!(
            "\nA: {}\nB: {}\n",
            sa.overall.sentence, sb.overall.sentence
        ));
    }
    out
}

pub fn single(run: &RunFile) -> String {
    let mut out = String::new();
    if !run.complete {
        out.push_str(&format!(
            "this run did not finish, {} frames were checkpointed\n\n",
            run.frames_recorded
        ));
    }
    match &run.summary {
        Some(s) => out.push_str(&text(s, &run.meta)),
        None => out.push_str("the file has no frames\n"),
    }
    out.push_str("\ncounters read\n");
    for (name, ok) in &run.sources {
        out.push_str(&format!("  {} {name}\n", if *ok { "yes" } else { "no " }));
    }
    for n in &run.meta.notes {
        out.push_str(&format!("note: {n}\n"));
    }
    if !run.meta.gpu_timestamps.is_empty() {
        out.push_str(&format!("GPU time: {}\n", run.meta.gpu_timestamps));
    }
    if let Some(s) = &run.summary {
        out.push_str("\nhow the numbers are decided\n");
        for line in &s.basis {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out
}

pub fn report(paths: &[&Path]) -> Result<String, String> {
    match paths {
        [one] => Ok(single(&load(one)?.0)),
        [a, b] => Ok(compare(&load(a)?, &load(b)?)),
        _ => Err("report takes one file or two files".into()),
    }
}

pub fn summary_of(path: &Path) -> Option<Summary> {
    load(path).ok()?.0.summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::model::Meta;
    use crate::bench::record::Recorder;

    fn make(dir: &Path, unix: u64, total: f32, hz: f32) -> std::path::PathBuf {
        let meta = Meta {
            scenario: "menus".into(),
            width: 1920,
            height: 1080,
            refresh_hz: hz,
            interval_ms: 1000.0 / hz,
            adapter: "test".into(),
            ..Meta::default()
        };
        let mut r = Recorder::new(dir, meta, unix).unwrap();
        r.begin_step("home_idle", 0.0);
        for i in 0..50 {
            r.frame(FrameRec {
                t: i as f64 * 0.02,
                total_ms: total + (i % 5) as f32,
                build_ms: 1.0,
                encode_ms: 1.0,
                present_ms: 1.0,
                quality: "high".into(),
                ..FrameRec::default()
            });
        }
        let path = r.json_path().to_path_buf();
        r.finish().unwrap();
        path
    }

    #[test]
    fn one_file_prints_the_summary_counters_and_basis() {
        let dir = tempfile::tempdir().unwrap();
        let a = make(dir.path(), 1, 6.0, 120.0);
        let t = report(&[&a]).unwrap();
        assert!(t.contains("scenario menus") && t.contains("p95") && t.contains("counters read"));
        assert!(t.contains("how the numbers are decided"));
    }

    #[test]
    fn two_files_show_each_side_the_change_and_the_spread() {
        let dir = tempfile::tempdir().unwrap();
        let a = make(dir.path(), 1, 6.0, 120.0);
        let b = make(dir.path(), 2, 12.0, 120.0);
        let t = report(&[&a, &b]).unwrap();
        assert!(t.contains("change") && t.contains("spread"));
        assert!(t.contains("+"), "{t}");
        assert!(t.contains("home_idle"));
        assert!(report(&[&a, &b, &a]).is_err());
    }

    #[test]
    fn a_missing_file_is_an_error_not_a_panic() {
        assert!(report(&[Path::new("/no/such/bench.json")]).is_err());
    }
}
