#[cfg(any(feature = "desktop", feature = "ios"))]
mod window;
#[cfg(not(any(feature = "desktop", feature = "ios")))]
#[path = "webos_window.rs"]
mod window;

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    if let Ok(filter) = std::env::var("TVBENCH_TRACE") {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr)
            .init();
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if tv_app::cli::is_command(&args) {
        let dir = tv_app::config::config_dir();
        let mut stdin = || {
            let mut s = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut s);
            s
        };
        return match tv_app::cli::run(&args, &dir, &mut stdin) {
            Ok(out) => {
                print!("{out}");
                Ok(())
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        };
    }
    let options = tv_app::bench::options::parse_args(&args, &|k| std::env::var(k).ok())
        .map_err(anyhow::Error::msg)?;
    if options.as_ref().is_some_and(|o| o.passes) {
        glass_bench_render::request_gpu_timestamps(true);
    }
    match options {
        Some(o) if o.headless => window::run_bench_headless(o),
        Some(o) if tv_app::direct_run::direct_requested() => tv_app::direct_run::run_bench(o),
        Some(o) => window::run_bench(o),
        None => tv_app::direct_boot::run_with_fallback(
            tv_app::direct_run::direct_requested(),
            tv_app::direct_run::run,
            window::run,
            tv_app::diag::diag_dir().as_deref(),
        ),
    }
}
