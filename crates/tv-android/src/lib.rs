#![cfg(target_os = "android")]
#![allow(unsafe_code)]

mod clipboard;
mod play;
#[path = "../../tv-app/src/window.rs"]
#[allow(dead_code)]
mod window;

use android_activity::AndroidApp;
use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;

const CACHE_VAR: &str = "TVBENCH_CACHE";

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let Some(files) = app.internal_data_path() else {
        eprintln!("tvbench: android gave no files directory");
        return;
    };
    let config_dir = files.join("config");
    unsafe {
        std::env::set_var(tv_store::paths::CONFIG_DIR_VAR, &config_dir);
        std::env::set_var(CACHE_VAR, files.join("cache").join("images"));
        std::env::set_var("HOME", &files);
    }
    tv_app::logging::init_logging(&config_dir);
    tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    tv_app::logging::log_startup(&config_dir, &tv_app::images::default_cache_dir());
    tv_app::clipboard::provide_system(clipboard::ACCESS);
    tv_app::provide_sandbox();
    let result = EventLoop::builder()
        .with_android_app(app)
        .build()
        .map_err(anyhow::Error::from)
        .and_then(window::run_on);
    match &result {
        Ok(()) => log::info!("tvbench stopped"),
        Err(e) => log::error!("tvbench stopped: {e:#}"),
    }
    tv_app::logging::flush();
}
