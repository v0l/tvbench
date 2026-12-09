use anyhow::{Result, anyhow};
use tv_app::app::App;
use tv_app::stage::Stage;

fn missing() -> anyhow::Error {
    anyhow!("the webOS window backend is not built into this binary yet")
}

pub fn run() -> Result<()> {
    Err(missing())
}

pub fn run_bench(_opts: tv_app::bench::options::Options) -> Result<()> {
    Err(missing())
}

pub fn run_bench_headless(opts: tv_app::bench::options::Options) -> Result<()> {
    let size = opts.size.unwrap_or((1920, 1080));
    let mut stage = Stage::new()?;
    let mut app = App::from_config();
    app.set_refresh_hz(opts.refresh_hz.unwrap_or(60.0));
    app.render_scale_override = opts.render_scale;
    let out = opts
        .out_dir
        .clone()
        .unwrap_or_else(tv_app::bench::record::default_dir);
    let run = tv_app::bench::run::run_headless(
        &opts,
        app,
        &mut stage,
        size,
        &out,
        tv_app::bench::sysinfo::Roots::real(),
    )
    .map_err(anyhow::Error::msg)?;
    tv_app::bench::run::print_summary(&run);
    Ok(())
}
