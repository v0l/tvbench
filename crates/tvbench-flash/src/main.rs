#[cfg(unix)]
mod imp;

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    imp::main()
}

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("tvbench-flash needs Linux or macOS");
    std::process::ExitCode::FAILURE
}
