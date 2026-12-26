use std::path::Path;
use std::sync::Once;

use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::jstring;

static START: Once = Once::new();

fn start(env: &mut JNIEnv, context: &JObject, config_dir: &Path) -> Result<(), String> {
    let vm = env.get_java_vm().map_err(|e| e.to_string())?;
    let context = env.new_global_ref(context).map_err(|e| e.to_string())?;
    START.call_once(|| {
        unsafe {
            std::env::set_var(tv_store::paths::CONFIG_DIR_VAR, config_dir);
            ndk_context::initialize_android_context(
                vm.get_java_vm_pointer().cast(),
                context.as_raw().cast(),
            );
        }
        std::mem::forget(context);
        tv_app::logging::init_with_spec(&config_dir.join("play"), "info");
        tv_app::provide_sandbox();
        tv_app::diag::install_panic_hook(tv_app::diag::diag_dir());
    });
    Ok(())
}

fn run(
    env: &mut JNIEnv,
    context: &JObject,
    files: &JString,
    args: &JString,
) -> Result<String, String> {
    let files: String = env.get_string(files).map_err(|e| e.to_string())?.into();
    let args: String = env.get_string(args).map_err(|e| e.to_string())?.into();
    let args: Vec<String> = std::iter::once("play")
        .chain(args.split_whitespace())
        .map(str::to_string)
        .collect();
    let config_dir = Path::new(&files).join("config");
    start(env, context, &config_dir)?;
    log::info!("play {}", tv_core::redact::redact(&args.join(" ")));
    tv_app::play_cli::run(&args, &config_dir, &|| Ok(None))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_v0l_tvbench_PlayProvider_play(
    mut env: JNIEnv,
    _this: JObject,
    context: JObject,
    files: JString,
    args: JString,
) -> jstring {
    let text = run(&mut env, &context, &files, &args).unwrap_or_else(|e| {
        log::error!("play failed: {e}");
        format!("error: {e}\n")
    });
    tv_app::logging::flush();
    env.new_string(text)
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}
