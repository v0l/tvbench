#[cfg(any(feature = "desktop", feature = "ios"))]
mod window;
#[cfg(not(any(feature = "desktop", feature = "ios")))]
#[path = "webos_window.rs"]
mod window;

#[cfg(feature = "os")]
fn run_interactive() -> anyhow::Result<()> {
    tv_app::direct_boot::run_with_fallback(
        tv_app::direct_run::direct_requested(),
        tv_app::direct_run::run,
        window::run,
        tv_app::diag::diag_dir().as_deref(),
    )
}

#[cfg(not(feature = "os"))]
fn run_interactive() -> anyhow::Result<()> {
    window::run()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("tvbench {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if tv_app::cli::is_help(&args) {
        println!("{}", tv_app::cli::app_usage());
        return Ok(());
    }
    #[cfg(all(target_os = "linux", any(feature = "desktop", feature = "webos")))]
    if tv_app::play_cli::is_play(&args) {
        tv_app::app_log::init_console();
        let dir = tv_app::config::config_dir();
        lumina_video_core::audio_buffer::set_history_path(Some(dir.join("audio-buffer-history.tsv")));
        return match tv_app::play_cli::run(&args, &dir) {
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
    if tv_app::cli::is_command(&args) {
        tv_app::app_log::init_console();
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
    tv_app::webos_update::point_config_dir_at_data_dir();
    lumina_video_core::audio_buffer::set_history_path(Some(
        tv_app::config::config_dir().join("audio-buffer-history.tsv"),
    ));
    let config_dir = tv_app::config::config_dir();
    tv_app::app_log::init(&config_dir);
    tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    tv_app::app_log::log_startup(&config_dir, &tv_app::images::default_cache_dir());
    let options = tv_app::bench::options::parse_args(&args, &|k| std::env::var(k).ok())
        .map_err(anyhow::Error::msg)?;
    if let Some(message) = tv_app::cli::unknown_arguments(&args, options.is_some()) {
        eprintln!("{message}");
        std::process::exit(2);
    }
    if options.as_ref().is_some_and(|o| o.passes) {
        glass_bench_render::request_gpu_timestamps(true);
    }
    let result = match options {
        Some(o) if o.headless => tv_app::bench::run::headless_bench(o).map_err(anyhow::Error::msg),
        #[cfg(feature = "os")]
        Some(o) if tv_app::direct_run::direct_requested() => tv_app::direct_run::run_bench(o),
        Some(o) => window::run_bench(o),
        None => run_interactive(),
    };
    match &result {
        Ok(()) => log::info!("tvbench stopped"),
        Err(e) => log::error!("tvbench stopped: {e:#}"),
    }
    tv_app::app_log::flush();
    result
}
