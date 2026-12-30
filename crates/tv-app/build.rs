use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn windows_main_thread_stack_like_unix() {
    const UNIX_MAIN_THREAD_STACK: usize = 8 * 1024 * 1024;
    let var = |name| std::env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    let flag = if var("CARGO_CFG_TARGET_ENV") == "msvc" {
        "/STACK:"
    } else {
        "-Wl,--stack,"
    };
    println!("cargo:rustc-link-arg-bins={flag}{UNIX_MAIN_THREAD_STACK}");
}

fn main() {
    windows_main_thread_stack_like_unix();
    println!("cargo:rerun-if-env-changed=TVBENCH_GIT_SHA");
    let sha = std::env::var("TVBENCH_GIT_SHA")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| git(&["rev-parse", "--short=12", "HEAD"]))
        .unwrap_or_else(|| "unknown".into());
    if let Some(head) = git(&["rev-parse", "--git-path", "HEAD"]) {
        println!("cargo:rerun-if-changed={head}");
    }
    if let Some(name) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--git-path", &name])
    {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rustc-env=TVBENCH_GIT_SHA={sha}");
}
