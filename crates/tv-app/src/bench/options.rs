use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub scenario: String,
    pub out_dir: Option<PathBuf>,
    pub scenario_dir: Option<PathBuf>,
    pub item: Option<String>,
    pub play_secs: Option<f32>,
    pub fixed_dt: Option<f32>,
    pub refresh_hz: Option<f32>,
    pub quality: Option<glass_bench_render::Quality>,
    pub size: Option<(u32, u32)>,
    pub headless: bool,
    pub passes: bool,
    pub render_scale: Option<f32>,
}

fn parse_size(v: &str) -> Option<(u32, u32)> {
    let (w, h) = v.split_once('x')?;
    Some((
        w.parse().ok().filter(|w| *w > 0)?,
        h.parse().ok().filter(|h| *h > 0)?,
    ))
}

fn parse_quality(v: &str) -> Option<glass_bench_render::Quality> {
    match v {
        "low" => Some(glass_bench_render::Quality::Low),
        "medium" => Some(glass_bench_render::Quality::Medium),
        "high" => Some(glass_bench_render::Quality::High),
        _ => None,
    }
}

pub const DEFAULT_SCENARIO: &str = "menus";

pub fn parse_args(
    args: &[String],
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<Options>, String> {
    let mut on = env("TVBENCH_BENCH").is_some_and(|v| !v.is_empty() && v != "0");
    let mut o = Options {
        scenario: env("TVBENCH_BENCH_SCENARIO").unwrap_or_else(|| DEFAULT_SCENARIO.into()),
        out_dir: env("TVBENCH_BENCH_DIR").map(PathBuf::from),
        scenario_dir: env("TVBENCH_BENCH_SCENARIOS").map(PathBuf::from),
        item: env("TVBENCH_BENCH_ITEM"),
        ..Options::default()
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match a.as_str() {
            "--bench" => on = true,
            "--bench-out" => o.out_dir = Some(PathBuf::from(value("--bench-out")?)),
            "--bench-scenario" => o.scenario = value("--bench-scenario")?,
            "--bench-scenarios" => {
                o.scenario_dir = Some(PathBuf::from(value("--bench-scenarios")?))
            }
            "--bench-headless" => o.headless = true,
            "--bench-passes" => o.passes = true,
            "--bench-scale" => {
                let v = value("--bench-scale")?;
                o.render_scale = Some(
                    v.parse::<f32>()
                        .ok()
                        .filter(|s| (0.25..=1.0).contains(s))
                        .ok_or_else(|| format!("--bench-scale needs 0.25 to 1, got {v}"))?,
                );
            }
            "--bench-hz" => {
                let v = value("--bench-hz")?;
                o.refresh_hz = Some(
                    v.parse::<f32>()
                        .ok()
                        .filter(|h| *h >= 1.0)
                        .ok_or_else(|| format!("--bench-hz needs a number, got {v}"))?,
                );
            }
            "--bench-size" => {
                let v = value("--bench-size")?;
                o.size =
                    Some(parse_size(&v).ok_or_else(|| format!("--bench-size needs WxH, got {v}"))?);
            }
            "--bench-quality" => {
                let v = value("--bench-quality")?;
                o.quality = Some(parse_quality(&v).ok_or_else(|| {
                    format!("--bench-quality needs low, medium or high, got {v}")
                })?);
            }
            "--bench-item" => o.item = Some(value("--bench-item")?),
            "--bench-secs" => {
                let v = value("--bench-secs")?;
                o.play_secs = Some(
                    v.parse::<f32>()
                        .ok()
                        .filter(|s| *s > 0.0)
                        .ok_or_else(|| format!("--bench-secs needs a positive number, got {v}"))?,
                );
            }
            other if other.starts_with("--bench") => {
                return Err(format!("unknown option {other}"));
            }
            _ => {}
        }
    }
    Ok(on.then_some(o))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_bench_never_starts_unless_asked() {
        assert_eq!(parse_args(&[], &no_env), Ok(None));
        assert_eq!(parse_args(&args(&["--other"]), &no_env), Ok(None));
        assert_eq!(
            parse_args(&[], &|k| (k == "TVBENCH_BENCH").then(|| "0".to_string())),
            Ok(None)
        );
    }

    #[test]
    fn flags_and_the_kiosk_env_both_turn_it_on() {
        let o = parse_args(
            &args(&[
                "--bench",
                "--bench-out",
                "/x",
                "--bench-scenario",
                "player",
                "--bench-item",
                "jf:1",
                "--bench-secs",
                "7",
            ]),
            &no_env,
        )
        .unwrap()
        .unwrap();
        assert_eq!(o.scenario, "player");
        assert_eq!(o.out_dir, Some(PathBuf::from("/x")));
        assert_eq!(o.item.as_deref(), Some("jf:1"));
        assert_eq!(o.play_secs, Some(7.0));
        let env = |k: &str| match k {
            "TVBENCH_BENCH" => Some("1".to_string()),
            "TVBENCH_BENCH_SCENARIO" => Some("both".to_string()),
            _ => None,
        };
        let o = parse_args(&[], &env).unwrap().unwrap();
        assert_eq!(o.scenario, "both");
        let o = parse_args(&args(&["--bench"]), &no_env).unwrap().unwrap();
        assert_eq!(o.scenario, DEFAULT_SCENARIO);
    }

    #[test]
    fn bad_values_are_refused() {
        assert!(parse_args(&args(&["--bench", "--bench-secs", "0"]), &no_env).is_err());
        assert!(parse_args(&args(&["--bench", "--bench-out"]), &no_env).is_err());
        assert!(parse_args(&args(&["--bench-wat"]), &no_env).is_err());
    }
}
