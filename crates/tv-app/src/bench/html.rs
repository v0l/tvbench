use super::model::{FrameRec, RunFile};

const W: f64 = 1100.0;
const H: f64 = 200.0;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

struct Chart {
    title: String,
    body: String,
    legend: String,
}

fn polyline(points: &[(f64, f64)], t_max: f64, y_max: f64, colour: &str) -> String {
    if points.is_empty() || t_max <= 0.0 || y_max <= 0.0 {
        return String::new();
    }
    let pts: Vec<String> = points
        .iter()
        .map(|(t, y)| format!("{:.1},{:.1}", t / t_max * W, H - (y / y_max).min(1.0) * H))
        .collect();
    format!(
        "<polyline fill=\"none\" stroke=\"{colour}\" stroke-width=\"1\" points=\"{}\"/>",
        pts.join(" ")
    )
}

fn decimate(points: Vec<(f64, f64)>, max: usize) -> Vec<(f64, f64)> {
    if points.len() <= max {
        return points;
    }
    let bucket = points.len().div_ceil(max);
    points
        .chunks(bucket)
        .filter_map(|c| c.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)))
        .collect()
}

fn markers_svg(run: &RunFile, t_max: f64) -> String {
    let mut out = String::new();
    for (k, m) in run.markers.iter().enumerate() {
        let x = m.t / t_max * W;
        out.push_str(&format!(
            "<line class=\"marker\" x1=\"{x:.1}\" y1=\"0\" x2=\"{x:.1}\" y2=\"{H}\" stroke=\"#888\" stroke-dasharray=\"3 3\"/><text class=\"marker-label\" x=\"{:.1}\" y=\"{}\" font-size=\"10\" fill=\"#555\">{}</text>",
            x + 2.0,
            10 + (k % 3) * 11,
            esc(&m.name)
        ));
    }
    out
}

fn frame_chart(run: &RunFile, frames: &[FrameRec], t_max: f64) -> Chart {
    let interval = run.meta.interval_ms as f64;
    let y_max = (interval * 4.0).max(
        frames
            .iter()
            .map(|f| f.total_ms as f64)
            .fold(0.0, f64::max)
            .min(interval * 12.0),
    );
    let pts = decimate(
        frames.iter().map(|f| (f.t, f.total_ms as f64)).collect(),
        2200,
    );
    let budget_y = H - (interval / y_max) * H;
    let mut body = polyline(&pts, t_max, y_max, "#1f77b4");
    body.push_str(&format!(
        "<line class=\"budget\" x1=\"0\" y1=\"{budget_y:.1}\" x2=\"{W}\" y2=\"{budget_y:.1}\" stroke=\"#d62728\"/>"
    ));
    Chart {
        title: "Frame time".into(),
        body,
        legend: format!(
            "blue: frame time, 0 to {y_max:.0} ms. red: the {interval:.2} ms refresh interval"
        ),
    }
}

fn cpu_chart(run: &RunFile, t_max: f64) -> Chart {
    let colours = [
        "#1f77b4", "#ff7f0e", "#2ca02c", "#9467bd", "#8c564b", "#e377c2", "#7f7f7f", "#17becf",
    ];
    let cores = run
        .samples
        .iter()
        .map(|s| s.cpu_pct.len())
        .max()
        .unwrap_or(0);
    let mut body = String::new();
    let mut legend = Vec::new();
    for c in 0..cores {
        let pts: Vec<(f64, f64)> = run
            .samples
            .iter()
            .filter_map(|s| s.cpu_pct.get(c).map(|v| (s.t, *v as f64)))
            .collect();
        let colour = colours[c % colours.len()];
        body.push_str(&polyline(&pts, t_max, 100.0, colour));
        legend.push(format!("<tspan fill=\"{colour}\">cpu{c}</tspan>"));
    }
    Chart {
        title: "CPU per core, percent".into(),
        body,
        legend: if cores == 0 {
            "no CPU counters in this file".into()
        } else {
            legend.join(" ")
        },
    }
}

fn temp_chart(run: &RunFile, t_max: f64) -> Chart {
    let pts: Vec<(f64, f64)> = run
        .samples
        .iter()
        .filter_map(|s| s.temp_c.map(|v| (s.t, v as f64)))
        .collect();
    let y_max = pts.iter().map(|p| p.1).fold(100.0, f64::max);
    let mut body = polyline(&pts, t_max, y_max, "#d62728");
    for s in run.samples.iter().filter(|s| s.is_throttled()) {
        let x = s.t / t_max * W;
        body.push_str(&format!(
            "<rect class=\"throttle\" x=\"{x:.1}\" y=\"0\" width=\"4\" height=\"{H}\" fill=\"#ff7f0e\" opacity=\"0.4\"/>"
        ));
    }
    Chart {
        title: "SoC temperature".into(),
        body,
        legend: if pts.is_empty() {
            "no temperature in this file".into()
        } else {
            format!("red: degrees C, 0 to {y_max:.0}. orange bars: throttling or undervoltage")
        },
    }
}

fn clock_chart(run: &RunFile, t_max: f64) -> Chart {
    let mut body = String::new();
    let mut legend = Vec::new();
    let colours = ["#1f77b4", "#2ca02c", "#9467bd"];
    let names: Vec<String> = run
        .samples
        .iter()
        .flat_map(|s| s.freq_khz.iter().map(|f| f.0.clone()))
        .fold(Vec::new(), |mut a, n| {
            if !a.contains(&n) {
                a.push(n);
            }
            a
        });
    let y_max = run
        .samples
        .iter()
        .flat_map(|s| s.freq_khz.iter().map(|f| f.1 as f64))
        .fold(1.0, f64::max);
    for (k, n) in names.iter().take(8).enumerate() {
        let pts: Vec<(f64, f64)> = run
            .samples
            .iter()
            .filter_map(|s| {
                s.freq_khz
                    .iter()
                    .find(|f| &f.0 == n)
                    .map(|f| (s.t, f.1 as f64))
            })
            .collect();
        let colour = colours[k % colours.len()];
        body.push_str(&polyline(&pts, t_max, y_max, colour));
        legend.push(format!("<tspan fill=\"{colour}\">{}</tspan>", esc(n)));
    }
    Chart {
        title: "CPU clock".into(),
        body,
        legend: if names.is_empty() {
            "no cpufreq in this file".into()
        } else {
            format!("{} up to {:.0} MHz", legend.join(" "), y_max / 1000.0)
        },
    }
}

fn svg(chart: &Chart, run: &RunFile, t_max: f64) -> String {
    format!(
        "<h2>{}</h2><svg class=\"chart\" viewBox=\"0 0 {W} {}\" width=\"100%\"><rect width=\"{W}\" height=\"{H}\" fill=\"#fafafa\" stroke=\"#ccc\"/>{}{}<text x=\"4\" y=\"{}\" font-size=\"11\">{}</text></svg>",
        esc(&chart.title),
        H + 18.0,
        chart.body,
        markers_svg(run, t_max),
        H + 14.0,
        chart.legend
    )
}

pub fn page(run: &RunFile, frames: &[FrameRec]) -> String {
    let t_max = frames
        .last()
        .map(|f| f.t)
        .unwrap_or(0.0)
        .max(run.samples.last().map(|s| s.t).unwrap_or(0.0))
        .max(0.001);
    let m = &run.meta;
    let mut out = String::from("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">");
    out.push_str(&format!(
        "<title>tvbench benchmark {}</title>",
        esc(&m.scenario)
    ));
    out.push_str("<style>body{font-family:sans-serif;margin:1.5em;max-width:1150px}pre{background:#f4f4f4;padding:.8em;overflow:auto}h2{margin-bottom:.2em}</style></head><body>");
    out.push_str(&format!("<h1>Benchmark {}</h1>", esc(&m.scenario)));
    out.push_str(&format!(
        "<p>{}x{} at {:.2} Hz ({}), adapter {} ({}){}{}</p>",
        m.width,
        m.height,
        m.refresh_hz,
        esc(&m.refresh_source),
        esc(&m.adapter),
        esc(&m.backend),
        if m.software_renderer {
            ", software Vulkan, not the Pi"
        } else {
            ""
        },
        if run.complete {
            ""
        } else {
            ", this run did not finish"
        }
    ));
    if let Some(s) = &run.summary {
        out.push_str(&format!(
            "<pre class=\"summary\">{}</pre>",
            esc(&super::summary::text(s, m))
        ));
    }
    for chart in [
        frame_chart(run, frames, t_max),
        cpu_chart(run, t_max),
        temp_chart(run, t_max),
        clock_chart(run, t_max),
    ] {
        out.push_str(&svg(&chart, run, t_max));
    }
    if let Some(s) = run
        .summary
        .as_ref()
        .filter(|s| !s.overall.pass_ms.is_empty())
    {
        out.push_str("<h2>GPU time per pass</h2><table class=\"passes\"><tr><th>pass</th><th>mean ms per frame</th><th>share</th></tr>");
        let total: f32 = s
            .overall
            .pass_ms
            .iter()
            .filter(|p| !p.0.starts_with("mpx_") && !p.0.starts_with("quads_"))
            .map(|p| p.1)
            .sum();
        for (n, ms) in s
            .overall
            .pass_ms
            .iter()
            .filter(|p| !p.0.starts_with("mpx_") && !p.0.starts_with("quads_"))
            .map(|p| (&p.0, &p.1))
        {
            out.push_str(&format!(
                "<tr><td>{}</td><td>{ms:.3}</td><td>{:.1}%</td></tr>",
                esc(n),
                if total > 0.0 { ms * 100.0 / total } else { 0.0 }
            ));
        }
        out.push_str(&format!(
            "<tr><td>all passes</td><td>{total:.3}</td><td></td></tr></table>"
        ));
    }
    out.push_str("<h2>Scenario steps</h2><ol class=\"steps\">");
    for mk in &run.markers {
        out.push_str(&format!(
            "<li>{} at {:.1} s, frame {}</li>",
            esc(&mk.name),
            mk.t,
            mk.frame
        ));
    }
    out.push_str("</ol></body></html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::model::Meta;
    use crate::bench::record::Recorder;
    use crate::bench::sysinfo::Sample;

    #[test]
    fn the_page_has_the_charts_markers_and_no_script_or_network() {
        let dir = tempfile::tempdir().unwrap();
        let meta = Meta {
            scenario: "menus <&>".into(),
            interval_ms: 8.33,
            refresh_hz: 120.0,
            width: 3840,
            height: 1080,
            ..Meta::default()
        };
        let mut r = Recorder::new(dir.path(), meta, 7).unwrap();
        r.begin_step("home_idle", 0.0);
        for i in 0..100 {
            r.frame(FrameRec {
                t: i as f64 * 0.01,
                total_ms: 5.0 + (i % 7) as f32,
                ..FrameRec::default()
            });
        }
        r.begin_step("details", 0.5);
        for i in 100..200 {
            r.frame(FrameRec {
                t: i as f64 * 0.01,
                total_ms: 9.0,
                ..FrameRec::default()
            });
        }
        for s in 0..3 {
            r.sample(Sample {
                t: s as f64,
                cpu_pct: vec![10.0, 90.0],
                temp_c: Some(55.0 + s as f32),
                freq_khz: vec![("policy0".into(), 2_400_000)],
                throttled: (s == 2).then_some(1),
                ..Sample::default()
            });
        }
        let json = r.json_path().to_path_buf();
        r.finish().unwrap();
        let (run, frames) = crate::bench::model::load(&json).unwrap();
        let html = page(&run, &frames);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert_eq!(html.matches("<svg").count(), 4);
        assert!(
            html.contains("Frame time")
                && html.contains("CPU per core")
                && html.contains("SoC temperature")
                && html.contains("CPU clock")
        );
        assert!(html.contains("class=\"budget\""));
        assert_eq!(html.matches("class=\"marker\"").count(), 2 * 4);
        assert!(html.contains("home_idle") && html.contains("details"));
        assert!(html.contains("class=\"throttle\""));
        assert!(html.contains("menus &lt;&amp;&gt;"));
        assert!(
            !html.contains("<script") && !html.contains("http://") && !html.contains("https://")
        );
    }

    #[test]
    fn a_file_with_no_samples_still_renders() {
        let run = RunFile::default();
        let html = page(&run, &[]);
        assert!(html.contains("no CPU counters") && html.contains("no temperature"));
    }
}
