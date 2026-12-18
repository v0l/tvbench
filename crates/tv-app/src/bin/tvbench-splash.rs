use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|a| a == "--help" || a == "-h" || a == "help")
    {
        println!("{}", tv_app::splash::USAGE);
        return ExitCode::SUCCESS;
    }
    tv_app::logging::init_console();
    match tv_app::splash::cli(&args) {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err((code, msg)) => {
            log::error!("tvbench-splash: {msg}");
            eprintln!("{msg}");
            ExitCode::from(code)
        }
    }
}
