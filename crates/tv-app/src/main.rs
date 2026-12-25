#[cfg(any(feature = "desktop", feature = "ios"))]
mod window;
#[cfg(not(any(feature = "desktop", feature = "ios")))]
#[path = "webos_window.rs"]
mod window;

#[cfg(all(target_os = "linux", feature = "desktop"))]
fn check_layer() -> Result<Option<lumina_video_core::player_builder::PresentedLayer>, String> {
    Ok(None)
}

#[cfg(all(target_os = "linux", feature = "webos", not(feature = "desktop")))]
use window::check_layer;

#[cfg(all(target_os = "linux", feature = "desktop", feature = "os"))]
fn provide_play_modes() {
    tv_app::play_cli::provide_connector_modes(|card| {
        let read = tv_app::kms_scanout::read_connector_modes(card).ok()?;
        Some((read.modes, read.desktop))
    });
}

#[cfg(not(all(target_os = "linux", feature = "desktop", feature = "os")))]
fn provide_play_modes() {}

#[cfg(feature = "os")]
fn run_interactive() -> anyhow::Result<()> {
    tv_app::direct_boot::run_with_fallback(
        tv_app::direct_run::direct_requested(),
        tv_app::direct_boot::window_system_from_env(),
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
    window::provide_platform();
    provide_play_modes();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--version" {
        println!("{}", tv_app::about::banner());
        return Ok(());
    }
    if tv_app::cli::is_help(&args) {
        println!("{}", tv_app::cli::app_usage());
        return Ok(());
    }
    #[cfg(all(target_os = "linux", any(feature = "desktop", feature = "webos")))]
    if tv_app::play_cli::is_play(&args) {
        tv_app::logging::init_console();
        let dir = tv_app::config::config_dir();
        return match tv_app::play_cli::run(&args, &dir, &check_layer) {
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
    if tv_app::remote_cli::is_remote(&args) {
        tv_app::logging::init_console();
        let sandbox =
            std::env::temp_dir().join(format!("tvbench-remote-check-{}", std::process::id()));
        let outcome = tv_app::remote_cli::run(&args, &sandbox);
        let _ = std::fs::remove_dir_all(&sandbox);
        return match outcome {
            Ok((out, ok)) => {
                print!("{out}");
                if !ok {
                    std::process::exit(1);
                }
                Ok(())
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        };
    }
    if tv_app::report_cli::is_report(&args) {
        tv_app::logging::init_console();
        let dir = tv_app::config::config_dir();
        let (registry, _) = tv_app::data::registry_from_config_dir();
        let net = tv_app::report_cli::Internet::real();
        return match tv_app::report_cli::run(
            &args,
            &dir,
            &registry,
            &tv_app::report_cli::device_text,
            &net,
        ) {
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
    if tv_app::source_cli::is_source(&args) {
        tv_app::logging::init_console();
        let (registry, failures) = tv_app::data::registry_from_config_dir();
        for (id, e) in failures {
            eprintln!("{id}: {e}");
        }
        return match tv_app::source_cli::run(&args, &registry) {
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
    if tv_app::share_cli::is_share(&args) {
        tv_app::logging::init_console();
        let dir = tv_app::config::config_dir();
        let terminal = tv_app::share_cli::Terminal::new(
            std::sync::Arc::new(|line| println!("{line}")),
            std::sync::Arc::new(|question| {
                println!("{question} [y/N]");
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer).is_ok()
                    && matches!(answer.trim(), "y" | "yes")
            }),
        );
        return match tv_app::share_cli::run(&args, &dir, terminal) {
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
    #[cfg(feature = "os")]
    if args.first().is_some_and(|a| a == "ssh") {
        tv_app::logging::init_console();
        let words: Vec<&str> = args[1..].iter().map(String::as_str).collect();
        let switch = tv_core::ssh_switch::SshSwitch::installed();
        return match tv_app::ssh_info::run(&switch, &words) {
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
    #[cfg(feature = "os")]
    if tv_app::wifi_cli::is_wifi(&args) {
        tv_app::logging::init_console();
        let net = tv_app::setup_boot::system_network();
        let mut stdin = || std::io::read_to_string(std::io::stdin()).unwrap_or_default();
        return match tv_app::wifi_cli::run(&args, &*net, &mut stdin) {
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
        tv_app::logging::init_console();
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
    let config_dir = tv_app::config::config_dir();
    let config_problem = tv_app::config_access::problem(&config_dir);
    let log_base = match &config_problem {
        Some(_) => tv_app::config_access::fallback_log_config_dir(),
        None => config_dir.clone(),
    };
    tv_app::logging::init_logging(&log_base);
    if let Some(p) = &config_problem {
        log::error!(
            "{} (logging to {})",
            p.message(),
            tv_app::logging::log_path(&log_base).display()
        );
    }
    tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    tv_app::logging::log_startup(&config_dir, &tv_app::images::default_cache_dir());
    let options = match tv_app::cli::check_launch(&args, &|k| std::env::var(k).ok()) {
        Ok(launch) => launch.options,
        Err(message) => {
            eprintln!("{message}");
            log::error!("tvbench refused to start: {message}");
            tv_app::logging::flush();
            std::process::exit(2);
        }
    };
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
    tv_app::logging::flush();
    result
}
