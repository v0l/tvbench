mod window;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = tv_app::bench::options::parse_args(&args, &|k| std::env::var(k).ok())
        .map_err(anyhow::Error::msg)?;
    match options {
        Some(o) if o.headless => window::run_bench_headless(o),
        Some(o) => window::run_bench(o),
        None if tv_app::direct_run::direct_requested() => tv_app::direct_run::run(),
        None => window::run(),
    }
}
